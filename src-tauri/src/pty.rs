//! Pseudo terminals via ConPTY (portable-pty). Output goes as raw bytes over a
//! Tauri channel, process exit as the `pty-exit` event.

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

/// Which shell a terminal gets. Order of preference (chosen in the UI):
/// WSL2 with bash, otherwise Git Bash, otherwise PowerShell. Rust looks up the program paths itself.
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
    /// Start folder; in WSL also as a Windows path (converted with wslpath)
    cwd: Option<String>,
    cols: u16,
    rows: u16,
    shell: Shell,
    /// The account's CLAUDE_CONFIG_DIR: a Linux path in WSL, otherwise a Windows path.
    /// None = default (~/.claude)
    config_dir: Option<String>,
}

#[derive(Clone, Serialize)]
struct ExitPayload {
    id: u32,
    code: Option<u32>,
}

/// WSL: change to the requested folder (Windows paths via wslpath) and start bash as a login shell.
/// If the folder no longer exists, the shell stays in the home folder instead of exiting right away.
const WSL_START: &str = r#"d="$1"
case "$d" in
  [A-Za-z]:*|\\\\*) d="$(wslpath -u "$d" 2>/dev/null)" ;;
esac
[ -n "$d" ] && cd "$d" 2>/dev/null
# Ubuntu's /etc/bash.bashrc prints a sudo notice under exactly these conditions;
# WSLMUX_HUSH makes the first prompt clear it (see PROMPT_COMMAND)
if [ ! -e "$HOME/.sudo_as_admin_successful" ] && [ ! -e "$HOME/.hushlogin" ] && [ -x /usr/bin/sudo ]; then
  case " $(groups 2>/dev/null) " in *" admin "*|*" sudo "*) export WSLMUX_HUSH=1 ;; esac
fi
# Remember the workspace's account: rc files often export CLAUDE_CONFIG_DIR themselves,
# so PROMPT_COMMAND sets it back after they ran
[ -n "$CLAUDE_CONFIG_DIR" ] && export WSLMUX_ACCOUNT="$CLAUDE_CONFIG_DIR"
exec bash -l"#;

/// bash (WSL, Git Bash): reports the folder via OSC 7 after every prompt and keeps the
/// workspace's account (WSLMUX_ACCOUNT) in CLAUDE_CONFIG_DIR, even if ~/.bashrc overwrote it.
/// Before the first prompt of a WSL shell that printed Ubuntu's sudo notice (WSLMUX_HUSH), it clears
/// the screen once. The UI already filters the notice out; clearing also removes it from ConPTY's
/// buffer, so a repaint after a resize cannot bring it back.
const PROMPT_COMMAND: &str = r#"[ -n "$WSLMUX_ACCOUNT" ] && export CLAUDE_CONFIG_DIR="$WSLMUX_ACCOUNT"; [ -n "$WSLMUX_HUSH" ] && { unset WSLMUX_HUSH; printf '\033[H\033[2J\033[3J'; }; printf '\033]7;file://%s%s\033\\' "${HOSTNAME:-localhost}" "$PWD""#;

/// PowerShell: reports the folder via OSC 9;9 after every prompt (like Windows Terminal)
const PWSH_INIT: &str = r#"
$global:__wslmuxPrompt = $function:prompt
function global:prompt {
  $loc = $executionContext.SessionState.Path.CurrentLocation
  if ($loc.Provider.Name -eq 'FileSystem') {
    [Console]::Write("$([char]27)]9;9;`"$($loc.ProviderPath)`"$([char]27)\")
  }
  & $global:__wslmuxPrompt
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

/// WSL path on a Windows drive (/mnt/c/…) as a Windows path (C:\…)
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

/// Windows start folder: the folder if it exists, otherwise the user folder.
/// This way saved WSL workspaces under /mnt/<drive> open in their folder even without WSL.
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
                return Err(format!("Invalid WSL distro: {distro}"));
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
                "wslmux",
                cwd.unwrap_or("~"),
            ]);
            // WSL passes these variables through to Linux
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
            let bash = shells::git_bash().ok_or("Git Bash not found")?;
            let mut cmd = CommandBuilder::new(bash);
            cmd.args(["--login", "-i"]);
            // Otherwise Git Bash's /etc/profile changes to the home folder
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
    cmd.env("TERM_PROGRAM", "wslmux");
    cmd.env("PROMPT_COMMAND", PROMPT_COMMAND);
    // Never pass through a value wslmux inherited: only the account's value counts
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
        .map_err(|e| format!("Could not open PTY: {e}"))?;

    let mut child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|e| format!("Could not start {shell_name}: {e}"))?;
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

    // ConPTY sends no EOF on process exit while the master is alive:
    // so wait for the child, then drop the session (and with it the master).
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
    let s = sessions.get_mut(&id).ok_or("Session ended")?;
    s.writer
        .write_all(data.as_bytes())
        .and_then(|_| s.writer.flush())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pty_resize(state: State<'_, PtyState>, id: u32, cols: u16, rows: u16) -> Result<(), String> {
    let sessions = state.sessions.lock().unwrap();
    let s = sessions.get(&id).ok_or("Session ended")?;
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

/// On UI start: end the shells of an earlier session (e.g. after a reload),
/// so nothing keeps running unseen. Only the main UI may do this.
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
