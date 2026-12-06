//! Pseudo-Terminals über ConPTY (portable-pty). Ausgabe läuft als Rohbytes
//! über einen Tauri-Channel, das Prozessende als Event `pty-exit`.

use base64::Engine;
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, State};

use crate::shells;

struct Session {
    writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
}

#[derive(Default)]
pub struct PtyState {
    sessions: Arc<Mutex<HashMap<u32, Session>>>,
    next_id: AtomicU32,
}

/// Welche Shell ein Terminal bekommt. Reihenfolge der Wahl (in der Oberfläche):
/// WSL2 mit bash, sonst Git Bash, sonst PowerShell. Programmpfade sucht Rust selbst.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Shell {
    Wsl { distro: String },
    Gitbash,
    Powershell,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpawnArgs {
    /// Startverzeichnis; in WSL auch als Windows-Pfad (wird per wslpath umgerechnet)
    cwd: Option<String>,
    cols: u16,
    rows: u16,
    shell: Shell,
    /// CLAUDE_CONFIG_DIR des Accounts: in WSL ein Linux-Pfad, sonst ein Windows-Pfad.
    /// None = Standard (~/.claude)
    config_dir: Option<String>,
}

#[derive(Clone, Serialize)]
struct ExitPayload {
    id: u32,
    code: Option<u32>,
}

/// WSL: ins gewünschte Verzeichnis wechseln (Windows-Pfade per wslpath) und bash als Login-Shell starten.
/// Gibt es das Verzeichnis nicht mehr, bleibt die Shell im Home, statt sofort zu beenden.
const WSL_START: &str = r#"d="$1"
case "$d" in
  [A-Za-z]:*|\\\\*) d="$(wslpath -u "$d" 2>/dev/null)" ;;
esac
[ -n "$d" ] && cd "$d" 2>/dev/null
exec bash -l"#;

/// bash (WSL, Git Bash): meldet nach jedem Prompt das Verzeichnis per OSC 7
const PROMPT_COMMAND: &str = r#"printf '\033]7;file://%s%s\033\\' "${HOSTNAME:-localhost}" "$PWD""#;

/// PowerShell: meldet nach jedem Prompt das Verzeichnis per OSC 9;9 (wie Windows Terminal)
const PWSH_INIT: &str = r#"
$global:__wmuxPrompt = $function:prompt
function global:prompt {
  $loc = $executionContext.SessionState.Path.CurrentLocation
  if ($loc.Provider.Name -eq 'FileSystem') {
    [Console]::Write("$([char]27)]9;9;`"$($loc.ProviderPath)`"$([char]27)\")
  }
  & $global:__wmuxPrompt
}
"#;

fn valid_distro(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn encode_ps(script: &str) -> String {
    let utf16: Vec<u8> = script
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    base64::engine::general_purpose::STANDARD.encode(utf16)
}

/// WSL-Pfad auf einem Windows-Laufwerk (/mnt/c/…) als Windows-Pfad (C:\…)
fn from_drvfs(path: &str) -> Option<PathBuf> {
    let rest = path.strip_prefix("/mnt/")?;
    let mut chars = rest.chars();
    let drive = chars.next().filter(char::is_ascii_alphabetic)?;
    let tail = chars.as_str();
    if !tail.is_empty() && !tail.starts_with('/') {
        return None;
    }
    Some(PathBuf::from(format!(
        "{}:\\{}",
        drive.to_ascii_uppercase(),
        tail.trim_start_matches('/').replace('/', "\\")
    )))
}

/// Windows-Startverzeichnis: vorhandener Ordner, sonst das Benutzerverzeichnis.
/// Gespeicherte Workspaces aus WSL unter /mnt/<Laufwerk> starten so auch ohne WSL in ihrem Ordner.
fn windows_cwd(cwd: Option<&str>) -> Option<PathBuf> {
    cwd.map(|c| from_drvfs(c).unwrap_or_else(|| PathBuf::from(c)))
        .filter(|p| p.is_dir())
        .or_else(dirs::home_dir)
}

fn build_command(args: &SpawnArgs) -> Result<CommandBuilder, String> {
    let cwd = args.cwd.as_deref().filter(|c| !c.trim().is_empty());
    let mut cmd = match &args.shell {
        Shell::Wsl { distro } => {
            if !valid_distro(distro) {
                return Err(format!("Ungültige WSL-Distribution: {distro}"));
            }
            let mut cmd = CommandBuilder::new("wsl.exe");
            cmd.args([
                "-d",
                distro,
                "--cd",
                "~",
                "--exec",
                "sh",
                "-c",
                WSL_START,
                "wmux",
                cwd.unwrap_or("~"),
            ]);
            // Diese Variablen reicht WSL nach Linux durch
            let mut wslenv = vec!["TERM", "COLORTERM", "TERM_PROGRAM", "PROMPT_COMMAND"];
            if args
                .config_dir
                .as_deref()
                .is_some_and(|d| d.starts_with('/'))
            {
                wslenv.push("CLAUDE_CONFIG_DIR");
            }
            let existing = std::env::var("WSLENV").unwrap_or_default();
            let joined = wslenv.join(":");
            cmd.env(
                "WSLENV",
                if existing.is_empty() {
                    joined
                } else {
                    format!("{existing}:{joined}")
                },
            );
            cmd
        }
        Shell::Gitbash => {
            let bash = shells::git_bash().ok_or("Git Bash wurde nicht gefunden")?;
            let mut cmd = CommandBuilder::new(bash);
            cmd.args(["--login", "-i"]);
            // Sonst wechselt /etc/profile von Git Bash ins Home
            cmd.env("CHERE_INVOKING", "1");
            if let Some(dir) = windows_cwd(cwd) {
                cmd.cwd(dir);
            }
            cmd
        }
        Shell::Powershell => {
            let mut cmd = CommandBuilder::new(shells::powershell());
            cmd.args([
                "-NoLogo",
                "-NoExit",
                "-EncodedCommand",
                &encode_ps(PWSH_INIT),
            ]);
            if let Some(dir) = windows_cwd(cwd) {
                cmd.cwd(dir);
            }
            cmd
        }
    };

    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERM_PROGRAM", "wmux");
    cmd.env("PROMPT_COMMAND", PROMPT_COMMAND);
    // Ein von wmux geerbter Wert soll nie durchrutschen: nur der des Accounts zählt
    let account_dir = match (&args.shell, args.config_dir.as_deref()) {
        (Shell::Wsl { .. }, Some(dir)) if dir.starts_with('/') => Some(dir),
        (Shell::Gitbash | Shell::Powershell, Some(dir)) if PathBuf::from(dir).is_dir() => Some(dir),
        _ => None,
    };
    match account_dir {
        Some(dir) => cmd.env("CLAUDE_CONFIG_DIR", dir),
        None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
    }
    Ok(cmd)
}

#[tauri::command]
pub fn pty_spawn(
    app: AppHandle,
    state: State<'_, PtyState>,
    args: SpawnArgs,
    on_data: Channel<InvokeResponseBody>,
) -> Result<u32, String> {
    let cmd = build_command(&args)?;
    let shell_name = match &args.shell {
        Shell::Wsl { .. } => "WSL",
        Shell::Gitbash => "Git Bash",
        Shell::Powershell => "PowerShell",
    };
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: args.rows.max(2),
            cols: args.cols.max(10),
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| format!("PTY konnte nicht geöffnet werden: {e}"))?;

    let mut child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|e| format!("{shell_name} konnte nicht gestartet werden: {e}"))?;
    drop(pair.slave);

    let killer = child.clone_killer();
    let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    let writer = pair.master.take_writer().map_err(|e| e.to_string())?;

    let id = state.next_id.fetch_add(1, Ordering::Relaxed) + 1;
    state.sessions.lock().unwrap().insert(
        id,
        Session {
            writer,
            master: pair.master,
            killer,
        },
    );

    std::thread::spawn(move || {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if on_data
                        .send(InvokeResponseBody::Raw(buf[..n].to_vec()))
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
    });

    // ConPTY liefert beim Prozessende kein EOF, solange der Master lebt:
    // deshalb auf das Kind warten und dann die Sitzung (und damit den Master) freigeben.
    let sessions = state.sessions.clone();
    std::thread::spawn(move || {
        let code = child.wait().ok().map(|s| s.exit_code());
        sessions.lock().unwrap().remove(&id);
        let _ = app.emit("pty-exit", ExitPayload { id, code });
    });

    Ok(id)
}

#[tauri::command]
pub fn pty_write(state: State<'_, PtyState>, id: u32, data: String) -> Result<(), String> {
    let mut sessions = state.sessions.lock().unwrap();
    let s = sessions.get_mut(&id).ok_or("Sitzung beendet")?;
    s.writer
        .write_all(data.as_bytes())
        .and_then(|_| s.writer.flush())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pty_resize(state: State<'_, PtyState>, id: u32, cols: u16, rows: u16) -> Result<(), String> {
    let sessions = state.sessions.lock().unwrap();
    let s = sessions.get(&id).ok_or("Sitzung beendet")?;
    s.master
        .resize(PtySize {
            rows: rows.max(2),
            cols: cols.max(10),
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pty_kill(state: State<'_, PtyState>, id: u32) {
    if let Some(s) = state.sessions.lock().unwrap().get_mut(&id) {
        let _ = s.killer.kill();
    }
}

/// Beim Start der Oberfläche: Shells einer früheren Sitzung (z. B. nach Neuladen) beenden,
/// damit dort nichts unsichtbar weiterläuft. Nur die Hauptoberfläche darf das.
#[tauri::command]
pub fn pty_kill_all(state: State<'_, PtyState>, webview: tauri::Webview) {
    if webview.label() != "main" {
        return;
    }
    for s in state.sessions.lock().unwrap().values_mut() {
        let _ = s.killer.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drvfs_paths_become_windows_paths() {
        assert_eq!(
            from_drvfs("/mnt/c/Users/max/proj"),
            Some(PathBuf::from(r"C:\Users\max\proj"))
        );
        assert_eq!(from_drvfs("/mnt/d"), Some(PathBuf::from(r"D:\")));
        assert_eq!(from_drvfs("/mnt/wsl/x"), None);
        assert_eq!(from_drvfs("/home/max"), None);
    }
}
