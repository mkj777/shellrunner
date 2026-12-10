//! Agents talking to each other and handing work over between accounts, for every shell
//! (PowerShell, Git Bash, cmd, WSL).
//!
//! Claude Code runs shellrunner's helper as hook and MCP server (agent_cli.rs); they meet on the bus
//! (bus.rs). shellrunner sets everything up on start (install.rs) and watches the bus's events: messages
//! reach Claude only through its hooks, the UI shows them in the receiving pane until then. shellrunner
//! types into a pane only for a takeover: it ends the pane's Claude with /exit and starts the next
//! one in the same pane, either
//! `claude --resume <session>` on another Claude account (the whole context stays) or `codex`
//! with a pointer to the transcript. Which account takes over is decided in the UI (agents.ts).

use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::bus::{self, Bus};
use crate::pty::{Family, PtyState};

#[derive(Default)]
pub struct AgentState {
    started: AtomicBool,
    /// Panes with a takeover in progress: a second one would type into the first one's Claude
    taking_over: Mutex<HashSet<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WslHomeArg {
    distro: String,
    unc_home: String,
    home: String,
}

/// Sets up the accounts and watches the bus; later calls (a reload of the UI) keep it running
#[tauri::command]
pub fn agents_start(
    app: AppHandle,
    state: State<'_, AgentState>,
    webview: tauri::Webview,
    wsl: Option<WslHomeArg>,
) -> Result<(), String> {
    if webview.label() != "main" {
        return Err("Not allowed".into());
    }
    if state.started.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let wsl = wsl.map(|w| crate::install::WslHome {
        distro: w.distro,
        unc_home: w.unc_home.into(),
        home: w.home,
    });
    // Dev builds only install when there is no helper yet: they would replace the installed
    // app's helper with a debug build on every start otherwise
    if !cfg!(debug_assertions) || !crate::install::helper_path().is_file() {
        std::thread::spawn(move || {
            for line in crate::install::install(wsl) {
                eprintln!("shellrunner agents: {line}");
            }
        });
    }
    std::thread::spawn(move || watch(app));
    Ok(())
}

fn watch(app: AppHandle) {
    let bus = Bus::new(bus::own_bus());
    // Pane files and inboxes of panes that are gone (Windows panes get a new id on every start)
    bus.clean(Duration::from_secs(3 * 86_400));
    // Events from while shellrunner was not running are too old to act on
    if let Ok(entries) = std::fs::read_dir(bus.dir.join("events")) {
        for e in entries.flatten() {
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|m| m.elapsed().ok())
                .is_none_or(|age| age > Duration::from_secs(120));
            if old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let mut tick: u32 = 0;
    loop {
        if tick.is_multiple_of(5) {
            bus.scan_codex();
        }
        tick = tick.wrapping_add(1);
        for (_, ev) in bus.take_events() {
            if let Some("limit" | "handover" | "message" | "delivered") = ev["type"].as_str() {
                let _ = app.emit("agent-event", ev);
            }
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

/// A pane's state on the bus: the UI asks right before it types into the pane
#[tauri::command]
pub fn agents_pane(pane: String) -> Option<bus::PaneState> {
    if !bus::valid_id(&pane) {
        return None;
    }
    Bus::new(bus::own_bus()).pane(&pane)
}

/// The UI tells agents where each pane sits (workspace and tab names)
#[tauri::command]
pub fn agents_names(
    webview: tauri::Webview,
    names: std::collections::HashMap<String, bus::PaneName>,
) -> Result<(), String> {
    if webview.label() != "main" {
        return Err("Not allowed".into());
    }
    let names = names
        .into_iter()
        .filter(|(pane, _)| bus::valid_id(pane))
        .collect();
    Bus::new(bus::own_bus())
        .set_names(&names)
        .map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    /// claude or codex
    kind: String,
    name: String,
    /// Windows path of the account folder
    config_dir: Option<String>,
    /// The same in WSL (null: the Linux default ~/.claude)
    linux_config_dir: Option<String>,
    is_default: bool,
    /// limit or handover
    reason: String,
}

/// Continues a pane's session on another account, in the same pane
#[tauri::command]
pub fn agents_takeover(
    app: AppHandle,
    webview: tauri::Webview,
    pane: String,
    target: Target,
) -> Result<(), String> {
    if webview.label() != "main" || !bus::valid_id(&pane) {
        return Err("Not allowed".into());
    }
    if !app
        .state::<AgentState>()
        .taking_over
        .lock()
        .unwrap()
        .insert(pane.clone())
    {
        return Err("A handover for this pane is already running".into());
    }
    std::thread::spawn(move || {
        let result = takeover(&app, &pane, &target);
        app.state::<AgentState>()
            .taking_over
            .lock()
            .unwrap()
            .remove(&pane);
        let _ = app.emit(
            "agent-event",
            json!({
                "type": "takeover",
                "pane": pane,
                "account": target.name,
                "ok": result.is_ok(),
                "error": result.err(),
            }),
        );
    });
    Ok(())
}

fn takeover(app: &AppHandle, pane: &str, target: &Target) -> Result<(), String> {
    let bus = Bus::new(bus::own_bus());
    let mut st = bus
        .pane(pane)
        .ok_or("shellrunner does not know this pane")?;
    let session = st
        .session_id
        .clone()
        .filter(|s| bus::valid_session_id(s))
        .ok_or("shellrunner does not know this session")?;
    // A requested handover waits until the turn is over. A turn the user interrupted (Esc) runs no
    // Stop hook: its transcript then ends with the interruption.
    let until = Instant::now() + Duration::from_secs(15 * 60);
    while st.status == "working" && Instant::now() < until {
        if st.transcript.as_deref().is_some_and(interrupted) {
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
        st = bus.pane(pane).unwrap_or(st);
    }
    let pty = app.state::<PtyState>();
    let (family, wsl) = pty.pane_info(pane).ok_or("The pane is closed")?;

    let reason = if target.reason == "handover" {
        "the previous agent handed it over"
    } else {
        "the previous account reached its usage limit"
    };
    let note = st
        .note
        .as_deref()
        .map(|n| format!(" Its note: {n}"))
        .unwrap_or_default();
    let (var, dir, argv) = if target.kind == "codex" {
        if wsl {
            return Err("Codex runs on Windows; this pane is a WSL terminal".into());
        }
        let transcript = st.transcript.clone().unwrap_or_default();
        let last = st
            .last_prompt
            .as_deref()
            .map(|p| format!(" Its last request was: {p}"))
            .unwrap_or_default();
        let prompt = format!(
            "[shellrunner] You take over a task from a Claude Code agent ({reason}). Its conversation \
             is in the JSONL transcript {transcript}; read the end of it to see where it \
             stopped.{last}{note} Continue the task in this folder."
        );
        // The default account (~/.codex) runs without CODEX_HOME
        let dir = target
            .config_dir
            .clone()
            .filter(|d| !d.trim_end_matches(['/', '\\']).ends_with(".codex"));
        ("CODEX_HOME", dir, vec!["codex".to_string(), prompt])
    } else {
        let dir = if wsl {
            target.linux_config_dir.clone()
        } else if target.is_default {
            None
        } else {
            target.config_dir.clone()
        };
        let prompt = format!(
            "[shellrunner] This session continues on {}: {reason}.{note} Pick up the task where it stopped.",
            target.name
        );
        (
            "CLAUDE_CONFIG_DIR",
            dir,
            vec!["claude".into(), "--resume".into(), session, prompt],
        )
    };

    // End this Claude; its SessionEnd hook marks the pane as ended. The Stop hook runs before
    // Claude takes input again, so give it a moment; if /exit got lost, clear the input (Ctrl+C
    // empties a non-empty input) and try again.
    if st.status != "ended" {
        std::thread::sleep(Duration::from_millis(1500));
        let ended = || bus.pane(pane).is_some_and(|p| p.status == "ended");
        let mut done = false;
        for attempt in 0..3 {
            if attempt > 0 && !ended() {
                pty.write_pane(pane, "\x03")?;
                std::thread::sleep(Duration::from_millis(500));
            }
            if ended() {
                done = true;
                break;
            }
            pty.write_pane(pane, "/exit")?;
            std::thread::sleep(Duration::from_millis(400));
            pty.write_pane(pane, "\r")?;
            let until = Instant::now() + Duration::from_secs(6);
            while Instant::now() < until {
                std::thread::sleep(Duration::from_millis(300));
                if ended() {
                    done = true;
                    break;
                }
            }
            if done {
                break;
            }
        }
        if !done {
            return Err("Claude did not exit".into());
        }
        // Let the shell print its prompt
        std::thread::sleep(Duration::from_millis(1000));
    }
    let mut st = bus.pane(pane).unwrap_or(st);
    st.note = None;
    let _ = bus.save_pane(&st);
    let line = command_line(family, st.cwd.as_deref(), var, dir.as_deref(), &argv);
    pty.write_pane(pane, &line)?;
    std::thread::sleep(Duration::from_millis(100));
    pty.write_pane(pane, "\r")
}

/// The transcript's last entry is the user interrupting the turn (Esc), so no Stop hook comes
fn interrupted(transcript: &str) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(transcript) else {
        return false;
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(8192)));
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    text.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .is_some_and(|l| l.contains("[Request interrupted by user"))
}

/// One line for the pane's shell: change to `cwd`, set (or clear) `var` for this program, run it
pub fn command_line(
    family: Family,
    cwd: Option<&str>,
    var: &str,
    value: Option<&str>,
    argv: &[String],
) -> String {
    // The line is typed into the shell: a line break would run it early, other control characters
    // act as keys (Tab completes, Ctrl+C or Ctrl+U drop what was typed, Esc starts a sequence)
    let flat = |s: &str| -> String {
        s.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect()
    };
    match family {
        Family::Sh => {
            let q = |s: &str| format!("'{}'", flat(s).replace('\'', r"'\''"));
            let mut out = String::new();
            if let Some(c) = cwd {
                out.push_str(&format!("cd {} && ", q(c)));
            }
            match value {
                Some(v) => out.push_str(&format!("{var}={} ", q(v))),
                None => out.push_str(&format!("env -u {var} ")),
            }
            out.push_str(&argv.iter().map(|a| q(a)).collect::<Vec<_>>().join(" "));
            out
        }
        Family::Pwsh => {
            // Typographic quotes count as quotes in PowerShell; double quotes get lost on the
            // way to native programs in Windows PowerShell 5
            let q = |s: &str| {
                format!(
                    "'{}'",
                    flat(s)
                        .replace(['\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}', '"'], "'")
                        .replace('\'', "''")
                )
            };
            let mut out = String::new();
            if let Some(c) = cwd {
                // Stop: without the folder the session cannot be resumed (bash and cmd use &&)
                out.push_str(&format!(
                    "Set-Location -LiteralPath {} -ErrorAction Stop; ",
                    q(c)
                ));
            }
            match value {
                Some(v) => out.push_str(&format!("$env:{var} = {}; ", q(v))),
                None => out.push_str(&format!("Remove-Item Env:{var} -ErrorAction Ignore; ")),
            }
            let (program, args) = argv
                .split_first()
                .map_or(("", &[][..]), |(p, a)| (p.as_str(), a));
            out.push_str(program);
            for a in args {
                out.push(' ');
                out.push_str(&q(a));
            }
            out
        }
        Family::Cmd => {
            let q = |s: &str| format!("\"{}\"", flat(s).replace('"', "'").replace('%', " percent"));
            let mut out = String::new();
            if let Some(c) = cwd {
                out.push_str(&format!("cd /d {} && ", q(c)));
            }
            out.push_str(&format!(
                "set \"{var}={}\" && ",
                value
                    .map(|v| flat(v).replace(['"', '%'], ""))
                    .unwrap_or_default()
            ));
            let (program, args) = argv
                .split_first()
                .map_or(("", &[][..]), |(p, a)| (p.as_str(), a));
            out.push_str(program);
            for a in args {
                out.push(' ');
                out.push_str(&q(a));
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv() -> Vec<String> {
        vec![
            "claude".into(),
            "--resume".into(),
            "abc-123".into(),
            "it's \"done\"\nnext".into(),
        ]
    }

    #[test]
    fn bash_line() {
        assert_eq!(
            command_line(
                Family::Sh,
                Some("/home/m/p q"),
                "CLAUDE_CONFIG_DIR",
                Some("/home/m/.claude2"),
                &argv()
            ),
            r#"cd '/home/m/p q' && CLAUDE_CONFIG_DIR='/home/m/.claude2' 'claude' '--resume' 'abc-123' 'it'\''s "done" next'"#
        );
        assert!(
            command_line(Family::Sh, None, "CLAUDE_CONFIG_DIR", None, &argv())
                .starts_with("env -u CLAUDE_CONFIG_DIR 'claude'")
        );
    }

    #[test]
    fn powershell_line() {
        assert_eq!(
            command_line(
                Family::Pwsh,
                Some(r"C:\p"),
                "CLAUDE_CONFIG_DIR",
                Some(r"C:\Users\m\.claude2"),
                &argv()
            ),
            r"Set-Location -LiteralPath 'C:\p' -ErrorAction Stop; $env:CLAUDE_CONFIG_DIR = 'C:\Users\m\.claude2'; claude '--resume' 'abc-123' 'it''s ''done'' next'"
        );
        assert!(
            command_line(Family::Pwsh, None, "CODEX_HOME", None, &argv())
                .starts_with("Remove-Item Env:CODEX_HOME -ErrorAction Ignore; claude")
        );
    }

    #[test]
    fn cmd_line() {
        assert_eq!(
            command_line(
                Family::Cmd,
                Some(r"C:\p"),
                "CLAUDE_CONFIG_DIR",
                None,
                &argv()
            ),
            r#"cd /d "C:\p" && set "CLAUDE_CONFIG_DIR=" && claude "--resume" "abc-123" "it's 'done' next""#
        );
    }

    #[test]
    fn control_characters_are_never_typed() {
        let argv = vec![
            "claude".to_string(),
            "a\tb\u{3}c\u{15}d\u{1b}[e".to_string(),
        ];
        for family in [Family::Sh, Family::Pwsh, Family::Cmd] {
            let line = command_line(family, Some("/x\ty"), "V", Some("v\u{3}"), &argv);
            assert!(!line.chars().any(char::is_control), "{family:?}: {line:?}");
        }
    }
}
