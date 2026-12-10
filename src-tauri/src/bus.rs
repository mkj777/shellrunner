//! The agent bus: plain files that shellrunner and its helper (`shellrunner-agent.exe`, run by Claude Code as
//! hook and MCP server) share. It lives in `%LOCALAPPDATA%\shellrunner-agents\bus` (dev builds: `bus-dev`);
//! shellrunner passes the folder to every terminal as SHELLRUNNER_BUS, the pane's id as SHELLRUNNER_PANE.
//!
//! - `panes/<pane>.json`: what runs in a pane (session, folder, account, status, last prompt)
//! - `inbox/<pane>/`: one file per message to that pane
//! - `events/`: what shellrunner acts on or shows (limit, handover, message, delivered)
//! - `live.json`: the panes shellrunner has open right now
//! - `names.json`: workspace and tab of every pane, as the user sees them in shellrunner
//! - `pids.json`: process id of every pane's shell, so a helper whose environment lost
//!   SHELLRUNNER_PANE (Codex passes MCP servers only a few variables) still finds its pane

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// %LOCALAPPDATA%\shellrunner-agents: helper, bus and Codex jobs. Not %LOCALAPPDATA%\shellrunner, the
/// app's install folder, which the installer and uninstaller own.
pub fn app_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("shellrunner-agents")
}

/// The bus of this build: dev builds get their own, so they never mix with the installed app
pub fn own_bus() -> PathBuf {
    app_dir().join(if cfg!(debug_assertions) {
        "bus-dev"
    } else {
        "bus"
    })
}

pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Pane ids and tmux session names: letters, digits, - and _
pub fn valid_id(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// Claude Code session ids (UUIDs)
pub fn valid_session_id(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct PaneState {
    pub pane: String,
    pub session_id: Option<String>,
    pub cwd: Option<String>,
    pub transcript: Option<String>,
    /// CLAUDE_CONFIG_DIR as the pane's Claude sees it; None = the default account
    pub account: Option<String>,
    /// WSL distro, if the agent runs in WSL (paths are Linux paths then)
    pub distro: Option<String>,
    /// None: Claude Code; "codex": Codex, which registers through the MCP server (no hooks)
    pub kind: Option<String>,
    /// working, idle, limit or ended
    pub status: String,
    pub last_prompt: Option<String>,
    /// For the session that takes over (hand_over)
    pub note: Option<String>,
    pub at: f64,
}

/// Where a pane sits in shellrunner
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct PaneName {
    pub workspace: String,
    pub tab: String,
    /// The terminal's folder as shellrunner knows it
    pub cwd: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Message {
    pub from: String,
    pub from_account: String,
    pub from_folder: String,
    pub text: String,
    pub at: f64,
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

/// Writes atomically (temp file, then rename), so readers never see half a file
pub fn write_json<T: Serialize>(path: &Path, data: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", unique()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(data)?)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Sortable, unique within this machine: time, process, counter
pub fn unique() -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        "{nanos:020}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    )
}

pub struct Bus {
    pub dir: PathBuf,
}

impl Bus {
    pub fn new(dir: PathBuf) -> Self {
        Bus { dir }
    }

    pub fn pane_path(&self, pane: &str) -> PathBuf {
        self.dir.join("panes").join(format!("{pane}.json"))
    }

    pub fn pane(&self, pane: &str) -> Option<PaneState> {
        read_json(&self.pane_path(pane))
    }

    pub fn save_pane(&self, st: &PaneState) -> std::io::Result<()> {
        write_json(&self.pane_path(&st.pane), st)
    }

    /// Panes shellrunner has open (live.json); empty when shellrunner never wrote it
    pub fn live(&self) -> Vec<String> {
        read_json(&self.dir.join("live.json")).unwrap_or_default()
    }

    pub fn set_live(&self, panes: &[String]) -> std::io::Result<()> {
        write_json(&self.dir.join("live.json"), &panes)
    }

    pub fn set_pids(&self, pids: &std::collections::HashMap<String, u32>) -> std::io::Result<()> {
        write_json(&self.dir.join("pids.json"), pids)
    }

    /// The pane whose shell is one of these processes (this process's ancestors). A process
    /// below another agent's helper (a Codex job started by codex_start) belongs to no pane.
    pub fn pane_of(&self, ancestors: &[(u32, String)]) -> Option<String> {
        let pids: std::collections::HashMap<String, u32> = read_json(&self.dir.join("pids.json"))?;
        let live = self.live();
        // The nearest ancestor wins (a shell started inside another pane's shell)
        for (a, name) in ancestors {
            if name.eq_ignore_ascii_case("shellrunner-agent.exe") {
                return None;
            }
            if let Some((pane, _)) = pids
                .iter()
                .find(|(pane, pid)| *pid == a && live.contains(pane))
            {
                return Some(pane.clone());
            }
        }
        None
    }

    /// Whether this process runs under a Claude that itself runs under another Claude in the
    /// pane (`claude -p` from the Bash tool): its hooks must not touch the pane's agent. None if
    /// that cannot be told (WSL, where the hook's parents are not Windows processes).
    pub fn nested_claude(&self, pane: &str, ancestors: &[(u32, String)]) -> Option<bool> {
        let pids: std::collections::HashMap<String, u32> = read_json(&self.dir.join("pids.json"))?;
        let shell = *pids.get(pane)?;
        let upto = ancestors.iter().position(|(p, _)| *p == shell)?;
        let claudes = ancestors[..upto]
            .iter()
            .filter(|(_, n)| is_claude_exe(n))
            .count();
        Some(claudes >= 2)
    }

    /// Codex has no hooks and starts its MCP server only when it needs it, so shellrunner looks for
    /// codex.exe below each pane's shell: a pane with Codex is a Codex agent (unless its Claude
    /// is alive), one whose Codex ended is marked ended
    pub fn scan_codex(&self) {
        let Some(pids) =
            read_json::<std::collections::HashMap<String, u32>>(&self.dir.join("pids.json"))
        else {
            return;
        };
        let live = self.live();
        let procs = processes();
        let names = self.names();
        for (pane, shell) in pids {
            if !live.contains(&pane) {
                continue;
            }
            let codex = runs_below(&procs, shell, "codex.exe");
            let st = self.pane(&pane);
            let alive = st.as_ref().is_some_and(|p| p.status != "ended");
            let is_codex = st
                .as_ref()
                .is_some_and(|p| p.kind.as_deref() == Some("codex"));
            if codex && !alive {
                let _ = self.save_pane(&PaneState {
                    pane: pane.clone(),
                    kind: Some("codex".into()),
                    status: "idle".into(),
                    cwd: names
                        .get(&pane)
                        .map(|n| n.cwd.clone())
                        .filter(|c| !c.is_empty()),
                    at: now(),
                    ..Default::default()
                });
            } else if !codex && alive && is_codex {
                if let Some(mut st) = st {
                    st.status = "ended".into();
                    let _ = self.save_pane(&st);
                }
            }
        }
    }

    /// Workspace and tab per pane (names.json, written by the UI)
    pub fn names(&self) -> std::collections::HashMap<String, PaneName> {
        read_json(&self.dir.join("names.json")).unwrap_or_default()
    }

    pub fn set_names(
        &self,
        names: &std::collections::HashMap<String, PaneName>,
    ) -> std::io::Result<()> {
        write_json(&self.dir.join("names.json"), names)
    }

    /// Agents in open panes whose Claude did not exit
    pub fn agents(&self) -> Vec<PaneState> {
        let live = self.live();
        let Ok(entries) = std::fs::read_dir(self.dir.join("panes")) else {
            return Vec::new();
        };
        let mut out: Vec<PaneState> = entries
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| read_json::<PaneState>(&e.path()))
            .filter(|p| p.status != "ended" && live.contains(&p.pane))
            .collect();
        out.sort_by(|a, b| a.pane.cmp(&b.pane));
        out
    }

    /// Delivers a message. Claude: into the pane's inbox, which its hooks hand over (next prompt,
    /// end of a turn); the `message` event lets shellrunner show it and wake an idle Claude. Codex has
    /// no hooks: shellrunner types the whole message into its pane instead.
    pub fn send(&self, to: &str, msg: &Message) -> std::io::Result<()> {
        let target = self.pane(to).unwrap_or_default();
        let codex = target.kind.as_deref() == Some("codex");
        if !codex {
            write_json(
                &self
                    .dir
                    .join("inbox")
                    .join(to)
                    .join(format!("{}.json", unique())),
                msg,
            )?;
        }
        let from_name = self.names().get(&msg.from).map(|n| n.workspace.clone());
        let _ = self.event(&serde_json::json!({
            "type": "message",
            "pane": to,
            "from": msg.from,
            "fromName": from_name,
            "fromAccount": msg.from_account,
            "text": msg.text,
            "kind": if codex { "codex" } else { "claude" },
            "status": target.status,
            // When the receiver's status last changed (idle since, for an idle Claude)
            "at": target.at,
        }));
        Ok(())
    }

    /// Unread messages of a pane, oldest first; they count as read afterwards
    pub fn take_messages(&self, pane: &str) -> Vec<Message> {
        let dir = self.dir.join("inbox").join(pane);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        paths.sort();
        let msgs: Vec<Message> = paths
            .into_iter()
            .filter_map(|p| {
                let m = read_json(&p);
                // Only what is gone counts as read, or it would come again on the next call
                std::fs::remove_file(&p).ok()?;
                m
            })
            .collect();
        if !msgs.is_empty() {
            // shellrunner takes the messages out of the pane again
            let _ = self.event(&serde_json::json!({"type": "delivered", "pane": pane}));
        }
        msgs
    }

    /// Removes what belongs to panes that are gone: pane files and inboxes not touched for
    /// `max_age` whose pane is not open
    pub fn clean(&self, max_age: std::time::Duration) {
        let live = self.live();
        let old = |p: &Path| {
            std::fs::metadata(p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|m| m.elapsed().ok())
                .is_some_and(|age| age > max_age)
        };
        for sub in ["panes", "inbox"] {
            let Ok(entries) = std::fs::read_dir(self.dir.join(sub)) else {
                continue;
            };
            for e in entries.flatten() {
                let p = e.path();
                let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                if live.iter().any(|l| l == name) || !old(&p) {
                    continue;
                }
                // An inbox with a message nobody read yet stays until it is old itself
                let fresh_inside = p.is_dir()
                    && std::fs::read_dir(&p)
                        .map(|it| it.flatten().any(|f| !old(&f.path())))
                        .unwrap_or(false);
                if fresh_inside {
                    continue;
                }
                let _ = if p.is_dir() {
                    std::fs::remove_dir_all(&p)
                } else {
                    std::fs::remove_file(&p)
                };
            }
        }
    }

    pub fn event(&self, ev: &Value) -> std::io::Result<()> {
        write_json(
            &self.dir.join("events").join(format!("{}.json", unique())),
            ev,
        )
    }

    /// Takes all pending events, oldest first
    pub fn take_events(&self) -> Vec<(PathBuf, Value)> {
        let Ok(entries) = std::fs::read_dir(self.dir.join("events")) else {
            return Vec::new();
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        paths.sort();
        paths
            .into_iter()
            .filter_map(|p| {
                let v = read_json(&p);
                // An event that could not be removed would be acted on every 400 ms
                std::fs::remove_file(&p).ok()?;
                v.map(|v| (p, v))
            })
            .collect()
    }
}

/// All processes: (pid, parent pid, exe name). Windows only; elsewhere empty.
#[cfg(windows)]
pub fn processes() -> Vec<(u32, u32, String)> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    let mut out = Vec::new();
    // SAFETY: a process snapshot, read with a correctly sized PROCESSENTRY32W and closed after
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut e) != 0 {
            loop {
                let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
                let name = String::from_utf16_lossy(&e.szExeFile[..len]);
                out.push((e.th32ProcessID, e.th32ParentProcessID, name));
                if Process32NextW(snap, &mut e) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    out
}

#[cfg(not(windows))]
pub fn processes() -> Vec<(u32, u32, String)> {
    Vec::new()
}

/// This process's ancestors with their exe names, nearest first
pub fn ancestors() -> Vec<(u32, String)> {
    let procs: std::collections::HashMap<u32, (u32, String)> = processes()
        .into_iter()
        .map(|(p, pp, name)| (p, (pp, name)))
        .collect();
    let mut out: Vec<(u32, String)> = Vec::new();
    let mut pid = std::process::id();
    while let Some((p, _)) = procs.get(&pid) {
        let p = *p;
        if p == 0 || out.iter().any(|(a, _)| *a == p) || out.len() >= 32 {
            break;
        }
        out.push((p, procs.get(&p).map(|(_, n)| n.clone()).unwrap_or_default()));
        pid = p;
    }
    out
}

/// Processes that are Claude Code (native or through node)
fn is_claude_exe(name: &str) -> bool {
    name.eq_ignore_ascii_case("claude.exe") || name.eq_ignore_ascii_case("node.exe")
}

/// Whether a process named `exe` runs below `root` (any depth)
pub fn runs_below(procs: &[(u32, u32, String)], root: u32, exe: &str) -> bool {
    let mut stack = vec![root];
    let mut seen = 0;
    while let Some(pid) = stack.pop() {
        for (child, parent, name) in procs {
            if *parent == pid && *child != pid {
                if name.eq_ignore_ascii_case(exe) {
                    return true;
                }
                stack.push(*child);
            }
        }
        seen += 1;
        if seen > 512 {
            break;
        }
    }
    false
}

pub fn format_messages(msgs: &[Message]) -> String {
    let mut out = String::from(
        "Messages from other agents in shellrunner (reply with the shellrunner send_message tool):",
    );
    for m in msgs {
        out.push_str(&format!(
            "\n- from {} ({}, {}): {}",
            m.from, m.from_account, m.from_folder, m.text
        ));
    }
    out
}

/// Display name from a config folder, the same as shellrunner's defaults:
/// .claude → Claude 1, .claude2 → Claude 2, .claude-work → Claude work, .codex → Codex
pub fn account_name(dir: Option<&str>) -> String {
    let base = dir
        .unwrap_or(".claude")
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(".claude");
    if let Some(rest) = base.strip_prefix(".codex") {
        let rest = rest.trim_start_matches(['-', '_']);
        return if rest.is_empty() {
            "Codex".into()
        } else {
            format!("Codex {rest}")
        };
    }
    let rest = base
        .strip_prefix(".claude")
        .unwrap_or(base)
        .trim_start_matches(['-', '_']);
    if rest.is_empty() {
        "Claude 1".into()
    } else {
        format!("Claude {rest}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_folder() {
        assert_eq!(account_name(None), "Claude 1");
        assert_eq!(account_name(Some(r"C:\Users\max\.claude2")), "Claude 2");
        assert_eq!(account_name(Some("/home/max/.claude-work/")), "Claude work");
        assert_eq!(account_name(Some(r"C:\Users\max\.codex")), "Codex");
        assert_eq!(account_name(Some(r"C:\Users\max\.codex-art")), "Codex art");
    }

    #[test]
    fn ids_are_checked() {
        assert!(valid_id("p-lx3k2a_9"));
        assert!(!valid_id("a b"));
        assert!(!valid_id("../x"));
        assert!(valid_session_id("1f0c2a9e-1111-4222-8333-444455556666"));
        assert!(!valid_session_id("x; rm"));
    }

    #[test]
    fn messages_round_trip() {
        let dir = std::env::temp_dir().join(format!("shellrunner-bus-test-{}", unique()));
        let bus = Bus::new(dir.clone());
        let m = Message {
            from: "a".into(),
            from_account: "Claude 1".into(),
            from_folder: "~".into(),
            text: "hi".into(),
            at: now(),
        };
        bus.send("b", &m).unwrap();
        bus.send(
            "b",
            &Message {
                text: "second".into(),
                ..m
            },
        )
        .unwrap();
        let got = bus.take_messages("b");
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].text, "hi");
        assert!(bus.take_messages("b").is_empty());
        // Two messages and one delivery for shellrunner to show and clear
        let kinds: Vec<String> = bus
            .take_events()
            .into_iter()
            .map(|(_, v)| v["type"].as_str().unwrap_or("").to_string())
            .collect();
        assert_eq!(kinds, ["message", "message", "delivered"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn clean_keeps_live_and_recent_panes() {
        let dir = std::env::temp_dir().join(format!("shellrunner-clean-test-{}", unique()));
        let bus = Bus::new(dir.clone());
        for p in ["live", "recent", "gone"] {
            bus.save_pane(&PaneState {
                pane: p.into(),
                ..Default::default()
            })
            .unwrap();
        }
        bus.set_live(&["live".to_string()]).unwrap();
        bus.clean(std::time::Duration::from_secs(3600));
        assert!(bus.pane("recent").is_some());
        bus.clean(std::time::Duration::ZERO);
        assert!(bus.pane("live").is_some());
        assert!(bus.pane("recent").is_none());
        assert!(bus.pane("gone").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod ancestry_tests {
    use super::*;

    fn bus_with(pids: &[(&str, u32)]) -> (Bus, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("shellrunner-pids-test-{}", unique()));
        let bus = Bus::new(dir.clone());
        let map: std::collections::HashMap<String, u32> =
            pids.iter().map(|(p, pid)| (p.to_string(), *pid)).collect();
        bus.set_pids(&map).unwrap();
        let live: Vec<String> = pids.iter().map(|(p, _)| p.to_string()).collect();
        bus.set_live(&live).unwrap();
        (bus, dir)
    }

    fn chain(names: &[(u32, &str)]) -> Vec<(u32, String)> {
        names.iter().map(|(p, n)| (*p, n.to_string())).collect()
    }

    #[test]
    fn this_process_has_ancestors() {
        assert!(!ancestors().is_empty(), "the test runner has a parent");
    }

    #[test]
    fn a_pane_is_found_through_its_shell() {
        let (bus, dir) = bus_with(&[("p-mine", 20), ("p-other", 1)]);
        let up = chain(&[(10, "codex.exe"), (20, "pwsh.exe"), (30, "shellrunner.exe")]);
        assert_eq!(bus.pane_of(&up).as_deref(), Some("p-mine"));
        // A pane that is no longer open does not count
        bus.set_live(&["p-other".to_string()]).unwrap();
        assert_eq!(bus.pane_of(&up), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_codex_job_belongs_to_no_pane() {
        let (bus, dir) = bus_with(&[("p-mine", 20)]);
        let up = chain(&[
            (5, "codex.exe"),
            (6, "shellrunner-agent.exe"),
            (10, "claude.exe"),
            (20, "pwsh.exe"),
        ]);
        assert_eq!(bus.pane_of(&up), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_claude_inside_claude_is_nested() {
        let (bus, dir) = bus_with(&[("p-mine", 20)]);
        let top = chain(&[(9, "bash.exe"), (10, "claude.exe"), (20, "pwsh.exe")]);
        assert_eq!(bus.nested_claude("p-mine", &top), Some(false));
        let nested = chain(&[
            (7, "bash.exe"),
            (8, "claude.exe"),
            (9, "bash.exe"),
            (10, "claude.exe"),
            (20, "pwsh.exe"),
        ]);
        assert_eq!(bus.nested_claude("p-mine", &nested), Some(true));
        // Shell not among the parents (WSL): unknown
        assert_eq!(bus.nested_claude("p-mine", &chain(&[(1, "init")])), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
