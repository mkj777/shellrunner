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
    tmux: Option<(String, String)>,
    pane: Option<String>,
    pid: Option<u32>,
    family: Family,
    wsl: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    Sh,
    Pwsh,
    Cmd,
}

pub(crate) const TMUX_SOCKET: &str = if cfg!(debug_assertions) {
    "shellrunner-dev"
} else {
    "shellrunner"
};

const TMUX_CONF: &str = "set -g prefix None
set -g prefix2 None
unbind -a
set -g status off
set -g mouse off
set -g escape-time 0
set -g history-limit 20000
set -g set-titles on
set -g set-titles-string '#{?#{==:#{pane_title},#{host}},,#{pane_title}}'
set -g allow-passthrough on
set -g bell-action any
set -g visual-bell off
set -g monitor-bell on
set -g focus-events on
set -g set-clipboard on
set -g default-terminal tmux-256color
set -as terminal-features ',xterm-256color:RGB:usstyle:strikethrough:overline:hyperlinks:sync'
set -g terminal-overrides ',*:smcup@:rmcup@'
set -g update-environment ''
set -g window-size latest
set -g aggressive-resize on
set-environment -gu CLAUDE_CONFIG_DIR
set-environment -gu SHELLRUNNER_ACCOUNT
set-environment -gu SHELLRUNNER_HUSH
set-environment -gu SHELLRUNNER_PANE
set-environment -g CLAUDE_CODE_TMUX_TRUECOLOR 1";

fn valid_session(name: &str) -> bool {
    crate::bus::valid_id(name)
}

#[derive(Default)]
pub struct PtyState {
    sessions: Arc<Mutex<HashMap<u32, Session>>>,
    next_id: AtomicU32,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Shell {
    Wsl { distro: String },
    Gitbash,
    Pwsh,
    Powershell,
    Cmd,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpawnArgs {
    cwd: Option<String>,
    cols: u16,
    rows: u16,
    shell: Shell,
    config_dir: Option<String>,
    session: Option<String>,
    pane: Option<String>,
}

#[derive(Clone, Serialize)]
struct ExitPayload {
    id: u32,
    code: Option<u32>,
}

const WSL_START: &str = r#"d="$1"
case "$d" in
  [A-Za-z]:*|\\\\*) d="$(wslpath -u "$d" 2>/dev/null)" ;;
esac
[ -n "$d" ] && cd "$d" 2>/dev/null
if [ ! -e "$HOME/.sudo_as_admin_successful" ] && [ ! -e "$HOME/.hushlogin" ] && [ -x /usr/bin/sudo ]; then
  case " $(groups 2>/dev/null) " in *" admin "*|*" sudo "*) export SHELLRUNNER_HUSH=1 ;; esac
fi
[ -n "$CLAUDE_CONFIG_DIR" ] && export SHELLRUNNER_ACCOUNT="$CLAUDE_CONFIG_DIR"
s="$2"
if [ -n "$s" ] && command -v tmux >/dev/null 2>&1; then
  c="$HOME/.config/shellrunner/tmux.conf"
  mkdir -p "${c%/*}" && printf '%s\n' "$SHELLRUNNER_TMUX_CONF" > "$c"
  t() { tmux -L "$SHELLRUNNER_SOCKET" -f "$c" "$@"; }
  if t has-session -t "=$s" 2>/dev/null; then
    t source-file "$c" 2>/dev/null
    for v in SHELLRUNNER_PANE SHELLRUNNER_BUS; do
      eval "x=\${$v-}"; [ -n "$x" ] && t set-environment -t "=$s" "$v" "$x"
    done
    t capture-pane -p -e -J -S -20000 -E -1 -t "=$s:" 2>/dev/null
    n=$(stty size 2>/dev/null | cut -d' ' -f1); i=0
    while [ "$i" -lt "${n:-0}" ]; do echo; i=$((i+1)); done
  fi
  set -- new-session -A -s "$s" -c "$PWD"
  for v in PROMPT_COMMAND TERM_PROGRAM COLORTERM SHELLRUNNER_ACCOUNT SHELLRUNNER_HUSH CLAUDE_CONFIG_DIR SHELLRUNNER_PANE SHELLRUNNER_BUS WSLENV; do
    eval "x=\${$v-}"; [ -n "$x" ] && set -- "$@" -e "$v=$x"
  done
  exec tmux -L "$SHELLRUNNER_SOCKET" -f "$c" "$@" bash -l
fi
exec bash -l"#;

const PROMPT_COMMAND: &str = r#"[ -n "$TMUX" ] && eval "$(tmux show-environment -s SHELLRUNNER_PANE 2>/dev/null; tmux show-environment -s SHELLRUNNER_BUS 2>/dev/null)"; PS1='\[\e]0;\u@\h: \w\a\]\[\e[0m\]\u@\h \w\$ \[\e[38;2;160;160;166m\]'; PS0='\e[0m'; export LS_COLORS='rs=0:di=0:ln=0:mh=0:pi=0:so=0:do=0:bd=0:cd=0:or=0:mi=0:su=0:sg=0:ca=0:tw=0:ow=0:st=0:ex=0'; [ -n "$SHELLRUNNER_ACCOUNT" ] && export CLAUDE_CONFIG_DIR="$SHELLRUNNER_ACCOUNT"; [ -n "$SHELLRUNNER_HUSH" ] && { unset SHELLRUNNER_HUSH; printf '\033[H\033[2J\033[3J'; }; if [ -n "$TMUX" ]; then printf '\033Ptmux;\033\033]7;file://%s%s\007\033\\' "${HOSTNAME:-localhost}" "$PWD"; else printf '\033]7;file://%s%s\033\\' "${HOSTNAME:-localhost}" "$PWD"; fi"#;

const PWSH_INIT: &str = r#"
$global:__shellrunnerPrompt = $function:prompt
function global:prompt {
  $loc = $executionContext.SessionState.Path.CurrentLocation
  if ($loc.Provider.Name -eq 'FileSystem') {
    [Console]::Write("$([char]27)]9;9;`"$($loc.ProviderPath)`"$([char]27)\")
  }
  & $global:__shellrunnerPrompt
}
"#;

pub(crate) fn valid_distro(name: &str) -> bool {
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

pub(crate) fn from_drvfs(path: &str) -> Option<PathBuf> {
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

/// A path reported by an agent, as a path Windows can read.
pub(crate) fn windows_path(path: &str, distro: Option<&str>) -> PathBuf {
    if let Some(p) = from_drvfs(path) {
        return p;
    }
    match distro.filter(|d| valid_distro(d)) {
        Some(d) if path.starts_with('/') => {
            PathBuf::from(format!(r"\\wsl.localhost\{d}{}", path.replace('/', "\\")))
        }
        _ => PathBuf::from(path),
    }
}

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
                "shellrunner",
                cwd.unwrap_or("~"),
                args.session
                    .as_deref()
                    .filter(|s| valid_session(s))
                    .unwrap_or(""),
            ]);
            cmd.env("SHELLRUNNER_SOCKET", TMUX_SOCKET);
            cmd.env("SHELLRUNNER_TMUX_CONF", TMUX_CONF);
            let wslenv = [
                "TERM",
                "COLORTERM",
                "TERM_PROGRAM",
                "PROMPT_COMMAND",
                "SHELLRUNNER_SOCKET",
                "SHELLRUNNER_TMUX_CONF",
                "SHELLRUNNER_PANE",
                "SHELLRUNNER_BUS",
                "WSL_DISTRO_NAME",
                "CLAUDE_CONFIG_DIR",
            ];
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
            cmd.env("CHERE_INVOKING", "1");
            if let Some(dir) = windows_cwd(cwd) {
                cmd.cwd(dir);
            }
            cmd
        }
        Shell::Cmd => {
            let mut cmd = CommandBuilder::new(shells::cmd());
            cmd.env("PROMPT", "$e]9;9;$P$e\\$P$G");
            if let Some(dir) = windows_cwd(cwd).filter(|d| !d.to_string_lossy().starts_with("\\\\"))
            {
                cmd.cwd(dir);
            } else if let Some(home) = dirs::home_dir() {
                cmd.cwd(home);
            }
            cmd
        }
        Shell::Pwsh | Shell::Powershell => {
            let exe = match args.shell {
                Shell::Pwsh => shells::pwsh().ok_or("PowerShell 7 not found")?,
                _ => PathBuf::from("powershell.exe"),
            };
            let mut cmd = CommandBuilder::new(exe);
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
    cmd.env("TERM_PROGRAM", "shellrunner");
    cmd.env("PROMPT_COMMAND", PROMPT_COMMAND);
    let account_dir = match (&args.shell, args.config_dir.as_deref()) {
        (Shell::Wsl { .. }, Some(dir)) if dir.starts_with('/') => Some(dir),
        (Shell::Gitbash | Shell::Pwsh | Shell::Powershell | Shell::Cmd, Some(dir))
            if PathBuf::from(dir).is_dir() =>
        {
            Some(dir)
        }
        _ => None,
    };
    match account_dir {
        Some(dir) => cmd.env("CLAUDE_CONFIG_DIR", dir),
        None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
    }
    match args.pane.as_deref().filter(|p| valid_session(p)) {
        Some(pane) => {
            cmd.env("SHELLRUNNER_PANE", pane);
            cmd.env("SHELLRUNNER_BUS", crate::bus::own_bus());
        }
        None => {
            cmd.env_remove("SHELLRUNNER_PANE");
            cmd.env_remove("SHELLRUNNER_BUS");
        }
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
        Shell::Pwsh => "PowerShell 7",
        Shell::Powershell => "PowerShell",
        Shell::Cmd => "cmd",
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
    let pid = child.process_id();
    let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    let writer = pair.master.take_writer().map_err(|e| e.to_string())?;

    let tmux = match (&args.shell, &args.session) {
        (Shell::Wsl { distro }, Some(s)) if valid_session(s) => Some((distro.clone(), s.clone())),
        _ => None,
    };
    let family = match &args.shell {
        Shell::Wsl { .. } | Shell::Gitbash => Family::Sh,
        Shell::Pwsh | Shell::Powershell => Family::Pwsh,
        Shell::Cmd => Family::Cmd,
    };
    let id = state.next_id.fetch_add(1, Ordering::Relaxed) + 1;
    {
        let mut sessions = state.sessions.lock().unwrap();
        sessions.insert(
            id,
            Session {
                writer,
                master: pair.master,
                killer,
                tmux,
                pane: args.pane.clone().filter(|p| valid_session(p)),
                pid,
                family,
                wsl: matches!(args.shell, Shell::Wsl { .. }),
            },
        );
        sync_live(&sessions);
    }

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

    let sessions = state.sessions.clone();
    std::thread::spawn(move || {
        let code = child.wait().ok().map(|s| s.exit_code());
        {
            let mut sessions = sessions.lock().unwrap();
            sessions.remove(&id);
            sync_live(&sessions);
        }
        let _ = app.emit("pty-exit", ExitPayload { id, code });
    });

    Ok(id)
}

fn sync_live(sessions: &HashMap<u32, Session>) {
    let bus = crate::bus::Bus::new(crate::bus::own_bus());
    let panes: Vec<String> = sessions.values().filter_map(|s| s.pane.clone()).collect();
    let pids: HashMap<String, u32> = sessions
        .values()
        .filter_map(|s| Some((s.pane.clone()?, s.pid?)))
        .collect();
    let _ = bus.set_pids(&pids);
    let _ = bus.set_live(&panes);
}

impl PtyState {
    pub fn pane_info(&self, pane: &str) -> Option<(Family, bool)> {
        self.sessions
            .lock()
            .unwrap()
            .values()
            .find(|s| s.pane.as_deref() == Some(pane))
            .map(|s| (s.family, s.wsl))
    }

    pub fn write_pane(&self, pane: &str, data: &str) -> Result<(), String> {
        let mut sessions = self.sessions.lock().unwrap();
        let s = sessions
            .values_mut()
            .find(|s| s.pane.as_deref() == Some(pane))
            .ok_or("The pane is closed")?;
        s.writer
            .write_all(data.as_bytes())
            .and_then(|_| s.writer.flush())
            .map_err(|e| e.to_string())
    }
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
pub async fn pty_kill(state: State<'_, PtyState>, id: u32) -> Result<(), String> {
    let tmux = state
        .sessions
        .lock()
        .unwrap()
        .get(&id)
        .and_then(|s| s.tmux.clone());
    if let Some((distro, name)) = tmux {
        kill_tmux(&distro, &name);
    }
    if let Some(s) = state.sessions.lock().unwrap().get_mut(&id) {
        let _ = s.killer.kill();
    }
    Ok(())
}

fn kill_tmux(distro: &str, name: &str) {
    if valid_distro(distro) && valid_session(name) {
        let target = format!("={name}");
        let _ = crate::wsl::wsl(&[
            "-d",
            distro,
            "--exec",
            "tmux",
            "-L",
            TMUX_SOCKET,
            "kill-session",
            "-t",
            &target,
        ]);
    }
}

#[derive(Serialize)]
pub struct TmuxSession {
    name: String,
    path: String,
}

#[derive(Serialize)]
pub struct TmuxState {
    available: bool,
    sessions: Vec<TmuxSession>,
}

#[tauri::command]
pub async fn tmux_sessions(distro: String) -> TmuxState {
    let none = TmuxState {
        available: false,
        sessions: Vec::new(),
    };
    if !valid_distro(&distro) {
        return none;
    }
    let script = format!(
        "command -v tmux >/dev/null 2>&1 || exit 3; tmux -L {TMUX_SOCKET} ls -F '#{{session_name}}\t#{{pane_current_path}}' 2>/dev/null; exit 0"
    );
    let Ok(out) = crate::wsl::wsl(&["-d", &distro, "--exec", "sh", "-c", &script]) else {
        return none;
    };
    if out.status.code() != Some(0) {
        return none;
    }
    let sessions = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let (name, path) = l.split_once('\t')?;
            valid_session(name).then(|| TmuxSession {
                name: name.to_string(),
                path: path.to_string(),
            })
        })
        .collect();
    TmuxState {
        available: true,
        sessions,
    }
}

#[tauri::command]
pub async fn tmux_kill(distro: String, names: Vec<String>) {
    for n in names {
        kill_tmux(&distro, &n);
    }
}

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

    #[test]
    fn agent_paths_become_readable() {
        assert_eq!(
            windows_path("/mnt/c/x/y.jsonl", Some("Ubuntu")),
            PathBuf::from(r"C:\x\y.jsonl")
        );
        assert_eq!(
            windows_path("/home/m/.claude/p.jsonl", Some("Ubuntu")),
            PathBuf::from(r"\\wsl.localhost\Ubuntu\home\m\.claude\p.jsonl")
        );
        assert_eq!(windows_path(r"C:\a", None), PathBuf::from(r"C:\a"));
    }

    #[test]
    fn session_names_are_safe() {
        assert!(valid_session("p-lx3k2a_9"));
        assert!(!valid_session(""));
        assert!(!valid_session("a;rm -rf"));
        assert!(!valid_session("a b"));
    }
}
