//! Pseudo-Terminals über ConPTY (portable-pty). Ausgabe läuft als Rohbytes
//! über einen Tauri-Channel, das Prozessende als Event `pty-exit`.

use base64::Engine;
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, State};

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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpawnArgs {
    cwd: Option<String>,
    cols: u16,
    rows: u16,
    /// CLAUDE_CONFIG_DIR für diesen Account; None = Standard (~/.claude)
    config_dir: Option<String>,
    shell: Option<String>,
}

#[derive(Clone, Serialize)]
struct ExitPayload {
    id: u32,
    code: Option<u32>,
}

/// Meldet nach jedem Prompt das aktuelle Verzeichnis per OSC 9;9 (wie Windows Terminal),
/// damit die Seitenleiste den Pfad des Workspaces kennt.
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

fn find_on_path(exe: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(exe))
        .find(|p| p.is_file())
}

fn default_shell() -> String {
    if let Some(p) = find_on_path("pwsh.exe") {
        return p.to_string_lossy().into_owned();
    }
    "powershell.exe".into()
}

fn is_powershell(shell: &str) -> bool {
    let name = Path::new(shell)
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    name == "pwsh.exe" || name == "pwsh" || name == "powershell.exe" || name == "powershell"
}

fn encode_ps(script: &str) -> String {
    let utf16: Vec<u8> = script
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    base64::engine::general_purpose::STANDARD.encode(utf16)
}

#[tauri::command]
pub fn pty_spawn(
    app: AppHandle,
    state: State<'_, PtyState>,
    args: SpawnArgs,
    on_data: Channel<InvokeResponseBody>,
) -> Result<u32, String> {
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: args.rows.max(2),
            cols: args.cols.max(10),
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| format!("PTY konnte nicht geöffnet werden: {e}"))?;

    let shell = args
        .shell
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(default_shell);
    let mut cmd = CommandBuilder::new(&shell);
    if is_powershell(&shell) {
        cmd.args([
            "-NoLogo",
            "-NoExit",
            "-EncodedCommand",
            &encode_ps(PWSH_INIT),
        ]);
    }

    let cwd = args
        .cwd
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or_else(dirs::home_dir);
    if let Some(cwd) = cwd {
        cmd.cwd(cwd);
    }

    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERM_PROGRAM", "wmux");
    match args.config_dir {
        Some(dir) => cmd.env("CLAUDE_CONFIG_DIR", dir),
        None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
    }

    let mut child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|e| format!("Shell „{shell}“ konnte nicht gestartet werden: {e}"))?;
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
