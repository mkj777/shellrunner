use serde_json::Value;
use std::path::{Path, PathBuf};

use super::starts::STARTING;
use super::title::Sign;
use super::Core;
use crate::bus::{self, PaneState};
use crate::input::CODEX_ENTER_AFTER;
use crate::model::Agent;
use crate::term::{command_line, quote};

const DRAFT_WAIT: f64 = 30.0 * 60.0;
const TURN_WAIT: f64 = 15.0 * 60.0;

pub enum Phase {
    Draft {
        until: f64,
    },
    Turn {
        until: f64,
    },
    Exit {
        attempt: u8,
        step: u8,
        at: f64,
    },
    Launch {
        at: f64,
    },
    Confirm {
        since: f64,
        seen: bool,
        asked: Option<f64>,
        at: f64,
    },
}

pub struct Handover {
    pub(super) from: String,
    pub(super) to: String,
    pub(super) limit: bool,
    /// Resumes the session without a prompt: another agent or the user moved it.
    pub(super) quiet: bool,
    /// Claude shows a question only the user can answer.
    asks: bool,
    /// The shell showed its prompt again after the new Claude was started.
    returned: bool,
    phase: Phase,
}

impl Handover {
    /// Notes that the shell is back at its prompt: a Claude started by the handover has ended.
    pub(super) fn shell_returned(&mut self) {
        if matches!(self.phase, Phase::Confirm { .. }) {
            self.returned = true;
        }
    }

    /// The account being switched to, while shellrunner types into the terminal itself.
    pub(super) fn switching_to(&self) -> Option<&str> {
        let typing = !matches!(self.phase, Phase::Draft { .. } | Phase::Turn { .. });
        (typing && !self.asks).then_some(self.to.as_str())
    }
}

pub(super) fn agent_name(kind: &str) -> &'static str {
    match kind {
        "codex" => "Codex",
        "antigravity" => "Antigravity",
        "opencode" => "OpenCode",
        _ => "Claude",
    }
}

/// The account folder name of a `CLAUDE_CONFIG_DIR` value.
pub(super) fn account_of(dir: Option<&str>) -> String {
    dir.map(bus::account_id)
        .filter(|n| !n.is_empty())
        .unwrap_or(".claude")
        .to_string()
}

/// The account folder name an agent of that kind runs on.
pub(super) fn account_of_kind(kind: Option<&str>, dir: Option<&str>) -> String {
    match dir {
        None => bus::default_account(kind).into(),
        _ => account_of(dir),
    }
}

fn interrupted(transcript: &str) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(transcript) else {
        return false;
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(8192)));
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    String::from_utf8_lossy(&buf)
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .is_some_and(|l| l.contains("[Request interrupted by user"))
}

fn changed_since(path: &str, at: f64) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
        .is_some_and(|m| m.as_secs_f64() > at)
}

fn find_transcript(config_dirs: &[PathBuf], session: &str) -> Option<(PathBuf, PathBuf)> {
    let file = format!("{session}.jsonl");
    config_dirs.iter().find_map(|dir| {
        std::fs::read_dir(dir.join("projects"))
            .ok()?
            .flatten()
            .map(|project| project.path().join(&file))
            .find(|path| path.is_file())
            .map(|path| (path, dir.clone()))
    })
}

/// The folder a Claude session was started in.
/// The project folder is named after it, with every other character replaced by a dash.
pub(super) fn session_folder(transcript: &Path) -> Option<String> {
    use std::io::BufRead;
    let project = transcript.parent()?.file_name()?.to_str()?;
    let file = std::io::BufReader::new(std::fs::File::open(transcript).ok()?);
    let mut first = None;
    for line in file.lines().map_while(Result::ok) {
        let Ok(record) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let Some(cwd) = record["cwd"].as_str() else {
            continue;
        };
        let slug: String = cwd
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        if slug == project {
            return Some(cwd.to_string());
        }
        first.get_or_insert_with(|| cwd.to_string());
    }
    first
}

/// Points a Claude agent at its transcript and at the folder it can be resumed from.
fn locate(agent: &mut Agent, config_dirs: &[PathBuf], default: Option<&Path>) {
    let stored = agent.transcript.as_deref().map(PathBuf::from);
    let transcript = match stored.filter(|t| t.is_file()) {
        Some(transcript) => transcript,
        None => {
            let Some(session) = agent
                .session
                .as_deref()
                .filter(|s| bus::valid_session_id(s))
            else {
                return;
            };
            let Some((transcript, dir)) = find_transcript(config_dirs, session) else {
                return;
            };
            if config_dirs.first() != Some(&dir) {
                agent.config_dir =
                    (Some(dir.as_path()) != default).then(|| dir.to_string_lossy().into_owned());
            }
            agent.transcript = Some(transcript.to_string_lossy().into_owned());
            transcript
        }
    };
    if let Some(folder) = session_folder(&transcript) {
        agent.cwd = Some(folder);
    }
}

/// What switches the given plugins off, and every skill except those named.
fn light(plugins: &[String], skills: &[String], named: &[String]) -> serde_json::Value {
    let plugins: serde_json::Map<String, serde_json::Value> = plugins
        .iter()
        .map(|p| (p.clone(), serde_json::Value::Bool(false)))
        .collect();
    let skills: serde_json::Map<String, serde_json::Value> = skills
        .iter()
        .filter(|s| !named.contains(s))
        .map(|s| (s.clone(), serde_json::Value::from("off")))
        .collect();
    serde_json::json!({"enabledPlugins": plugins, "skillOverrides": skills})
}

/// Why a conversation cannot be resumed, if it cannot.
fn lost(agent: &Agent) -> Option<&'static str> {
    let opencode = agent.kind == "opencode";
    let needs_file = matches!(agent.kind.as_str(), "codex" | "antigravity");
    if agent.session.is_none() && !opencode {
        Some("its session is not known")
    } else if !agent.cwd.as_deref().is_some_and(|c| Path::new(c).is_dir()) {
        Some("its folder is gone")
    } else if opencode && !agent.session.as_deref().is_none_or(bus::valid_id) {
        Some("its session id is not valid")
    } else if agent
        .transcript
        .as_deref()
        .map_or(needs_file, |t| !Path::new(t).is_file())
    {
        Some("its transcript is gone")
    } else {
        None
    }
}

/// How the user gets back to a conversation that shellrunner lost.
fn find_again(kind: &str) -> &'static str {
    match kind {
        "codex" => "To find the conversation, run: codex resume --all",
        "antigravity" => "To find the conversation, run: agy --continue",
        "opencode" => "To find the conversation, run: opencode --continue",
        _ => "To find the conversation, run: claude --resume",
    }
}

/// `--model` and `--effort` for the model and effort a session was started or set with.
pub(super) fn chosen_flags(pane: &PaneState) -> Vec<String> {
    let mut flags = Vec::new();
    for (flag, value) in [("--model", &pane.model), ("--effort", &pane.effort)] {
        let own = pane.chosen_for.is_none();
        if let Some(v) = value.as_deref().filter(|v| own && !v.is_empty()) {
            flags.extend([flag.to_string(), v.to_string()]);
        }
    }
    if let Some(file) = pane
        .mcp_config
        .as_deref()
        .filter(|f| Path::new(f).is_file())
    {
        flags.extend([
            "--strict-mcp-config".into(),
            "--mcp-config".into(),
            file.into(),
        ]);
    }
    if let Some(tools) = pane.tools.as_deref().filter(|t| !t.is_empty()) {
        flags.extend(["--tools".into(), tools.into()]);
    }
    if super::providers::was_handed_out(pane) {
        flags.extend(["--permission-mode".into(), "auto".into()]);
    } else {
        let refused = pane.mode.as_ref().is_some_and(|m| m.id == "full")
            && !crate::runs::takes_full(pane.account.as_deref());
        let mode = pane.mode.as_ref().filter(|_| !refused);
        flags.extend(crate::runs::mode_flags("claude", mode));
    }
    flags
}

/// The built-in tools of an agent that starts light: those for working in a repository.
pub(crate) fn working_tools() -> Vec<String> {
    let mut tools = vec!["Bash"];
    if cfg!(windows) {
        tools.push("PowerShell");
    }
    tools.extend([
        "Read",
        "Edit",
        "Write",
        "Grep",
        "Glob",
        "WebFetch",
        "WebSearch",
    ]);
    tools.into_iter().map(String::from).collect()
}

impl Core {
    /// The `--settings` of a lite agent, which switch off every plugin that does more
    /// than change the interface, and every skill except those it names; none for any other agent.
    pub(super) fn light_args(&mut self, tab: &str) -> Result<Vec<String>, String> {
        let file = crate::paths::state_dir()
            .join("light")
            .join(format!("{tab}.json"));
        let pane = self.bus.pane(tab).unwrap_or_default();
        if pane.profile.as_deref() != Some("lite") {
            let _ = std::fs::remove_file(&file);
            return Ok(Vec::new());
        }
        let home = crate::paths::home().unwrap_or_default();
        let folder = self.layout.tabs.get(tab).map(|t| t.cwd.clone());
        let (plugins, skills) =
            crate::inventory::loaded_by_default(&home, folder.as_deref().map(Path::new));
        let settings = light(&plugins, &skills, &pane.skills);
        bus::write_json(&file, &settings)
            .map_err(|e| format!("The settings of the agent could not be written: {e}"))?;
        Ok(vec![
            "--settings".into(),
            file.to_string_lossy().into_owned(),
        ])
    }

    /// Takes over what the hooks and helpers report about each terminal.
    pub(super) fn watch_agents(&mut self, now: f64) {
        let tabs: Vec<String> = self.terms.keys().cloned().collect();
        for tab in tabs {
            let pane = self.bus.pane(&tab);
            let Some(term) = self.terms.get_mut(&tab) else {
                continue;
            };
            if term.handover.is_none() && term.agent_ends_at.is_some_and(|at| now >= at) {
                term.agent_ends_at = None;
                if let Some(t) = self.layout.tabs.get_mut(&tab) {
                    t.agent = None;
                    t.pull_request = None;
                }
                self.drop_calls(&tab);
                self.changed();
            }
            let Some(mut pane) = pane else { continue };
            let Some(term) = self.terms.get_mut(&tab) else {
                continue;
            };
            let in_turn = matches!(pane.status.as_str(), "working" | "asking");
            if pane.kind.is_none() && in_turn && term.handover.is_none() {
                let stopped = pane
                    .transcript
                    .as_deref()
                    .is_some_and(|t| changed_since(t, pane.at) && interrupted(t));
                if stopped {
                    pane.rested = true;
                    pane.status = "idle".into();
                    pane.asks = None;
                    pane.since = Some(now);
                    pane.at = now;
                    let _ = self.bus.save_pane(&pane);
                    term.status = pane.status.clone();
                    term.status_at = pane.at;
                    self.state_dirty = true;
                }
            }
            self.follow_title(&tab, &mut pane, now);
            self.follow_reports(&tab, &mut pane, now);
            self.watch_start(&tab, &mut pane, now);
            self.apply(&tab, pane, now);
        }
    }

    /// The user answered what an agent asked: it works on, which no hook tells.
    pub(super) fn answered(&mut self, tab: &str) {
        let now = bus::now();
        if let Some(mut st) = self.bus.pane(tab).filter(|p| p.status == "asking") {
            st.status = "working".into();
            st.asks = None;
            st.since = Some(now);
            st.at = now;
            let _ = self.bus.save_pane(&st);
        }
    }

    fn apply(&mut self, tab: &str, pane: PaneState, now: f64) {
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        if pane.at <= term.status_at && pane.status == term.status {
            return;
        }
        let before = std::mem::replace(&mut term.status, pane.status.clone());
        term.status_at = pane.at;
        self.state_dirty = true;
        self.wait_turned(tab, &pane.status, now);
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        let kind = pane.kind.as_deref().unwrap_or("claude");
        let (no_hooks, claude) = (bus::no_hooks(Some(kind)), kind == "claude");
        if pane.status == "ended" {
            term.reports = Default::default();
            if self.layout.tabs.get(tab).is_some_and(|t| t.agent.is_some()) {
                term.agent_ends_at = Some(now + 3.0);
            }
            return;
        }
        term.agent_ends_at = None;
        term.starting = pane.status == STARTING;
        let has_run = !no_hooks || term.reports.app().is_none() || term.reports.has_run();
        let account = account_of_kind(pane.kind.as_deref(), pane.account.as_deref());
        let Some(t) = self.layout.tabs.get_mut(tab) else {
            return;
        };
        let known = t
            .agent
            .clone()
            .filter(|a| a.kind == kind)
            .unwrap_or_default();
        let file = |path: &Option<String>| path.as_deref().is_some_and(|p| Path::new(p).is_file());
        let same = pane.session_id.is_none() || pane.session_id == known.session;
        let written = !claude || file(&pane.transcript);
        let agent = if !written && !same && file(&known.transcript) {
            known
        } else {
            let kept = no_hooks || same && file(&known.transcript);
            let earlier = known.transcript.filter(|_| kept);
            Agent {
                kind: kind.into(),
                session: pane
                    .session_id
                    .clone()
                    .or(known.session.filter(|_| no_hooks)),
                config_dir: pane.account.clone().or(known
                    .config_dir
                    .filter(|_| no_hooks && pane.session_id.is_none())),
                cwd: pane.cwd.clone(),
                transcript: pane.transcript.clone().filter(|_| written).or(earlier),
            }
        };
        if t.agent.as_ref() != Some(&agent) {
            t.agent = Some(agent);
            self.changed();
        }
        if pane.status == "idle" && claude {
            self.type_later(tab, now);
        }
        if pane.hushed {
            self.hush(tab);
            return;
        }
        self.task_turn(tab, &before, &pane.status);
        let name = agent_name(kind);
        if pane.status == "asking" && (before == "working" || no_hooks && before != "asking") {
            self.mark(tab, None, &format!("{name} needs an answer"));
        }
        if matches!(before.as_str(), "working" | "asking")
            && matches!(pane.status.as_str(), "idle" | "limit")
        {
            if self.asks_user(tab) {
                self.mark(tab, None, &format!("{name} needs an answer"));
            } else if has_run && self.task_of(tab).is_none() && self.goes_on_at(tab).is_none() {
                self.mark(tab, None, &format!("{name} is done"));
            }
            if claude || kind == "antigravity" {
                self.after_turn(&account);
            }
        }
    }

    pub(super) fn type_later(&mut self, tab: &str, now: f64) {
        if let Some(term) = self.terms.get_mut(tab) {
            for (i, c) in std::mem::take(&mut term.later).into_iter().enumerate() {
                term.typed.push((now + 1.0 + 2.0 * i as f64, c));
            }
        }
        if let Some(mut pane) = self.bus.pane(tab).filter(|p| p.chosen_waits) {
            pane.chosen_waits = false;
            let _ = self.bus.save_pane(&pane);
        }
    }

    pub(super) fn find_sessions(&mut self) {
        let missing: Vec<(String, Agent, f64)> = self
            .terms
            .iter()
            .filter_map(|(id, term)| {
                let a = self.layout.tabs.get(id)?.agent.clone()?;
                // An agent that reports its turns is matched by them.
                term.reports.app().is_none().then_some(())?;
                (bus::no_hooks(Some(&a.kind)) && a.session.is_none())
                    .then(|| (id.clone(), a, term.started))
            })
            .collect();
        for (tab, agent, since) in missing {
            let taken: Vec<String> = self
                .layout
                .tabs
                .values()
                .filter_map(|t| t.agent.as_ref()?.session.clone())
                .collect();
            let (Some(home), Some(cwd)) = (home_of(&agent), agent.cwd.as_deref()) else {
                continue;
            };
            let found = if agent.kind == "antigravity" {
                crate::antigravity::session_for(&home, cwd, since, &taken)
                    .map(|(session, path)| (session, Some(path)))
            } else {
                crate::codex::session_for(&home, cwd, since, &taken).map(|session| {
                    let path = crate::codex::session_file(&home, &session);
                    (session, path)
                })
            };
            let Some((session, path)) = found else {
                continue;
            };
            if let Some(a) = self
                .layout
                .tabs
                .get_mut(&tab)
                .and_then(|t| t.agent.as_mut())
            {
                a.transcript = path.map(|p| p.to_string_lossy().into_owned());
                a.session = Some(session);
                self.changed();
            }
        }
    }

    /// Puts the agent of a restored terminal back, without telling it to go on.
    pub(super) fn resume(&mut self, tab: &str) {
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        if !std::mem::take(&mut term.resume) {
            return;
        }
        let Some(mut agent) = self.layout.tabs.get(tab).and_then(|t| t.agent.clone()) else {
            return;
        };
        if self.is_starting(tab) {
            let account = account_of_kind(Some(&agent.kind), agent.config_dir.as_deref());
            if let Err(e) = self.start_anew(tab, &account) {
                self.notify(Some(tab), "An agent could not start", &e);
            }
            return;
        }
        let codex = agent.kind == "codex";
        let antigravity = agent.kind == "antigravity";
        let claude = agent.kind == "claude";
        if claude {
            self.find_conversation(&mut agent);
            if let Some(t) = self.layout.tabs.get_mut(tab) {
                if t.agent.as_ref() != Some(&agent) {
                    t.agent = Some(agent.clone());
                    self.changed();
                }
            }
        }
        self.unhook_calls(tab);
        let held = match agent.kind.as_str() {
            "claude" => {
                let account = account_of(agent.config_dir.as_deref());
                self.trust_folder(&account, agent.cwd.as_deref().unwrap_or(""));
                self.light_args(tab)
            }
            kind if bus::no_hooks(Some(kind)) => {
                let account = account_of_kind(Some(kind), agent.config_dir.as_deref());
                let pane = self.bus.pane(tab).unwrap_or_default();
                let folder = agent.cwd.as_deref().unwrap_or("");
                self.start_args(tab, kind, &account, &pane, folder)
            }
            _ => Ok(Vec::new()),
        };
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        let name = agent_name(&agent.kind);
        let cwd = agent.cwd.clone().unwrap_or_default();
        let opencode = agent.kind == "opencode";
        let problem = if held.is_err() {
            Some("its settings could not be written")
        } else {
            lost(&agent)
        };
        if let Some(problem) = problem {
            let session = agent.session.as_deref().unwrap_or("");
            let find = find_again(&agent.kind);
            let text = format!(
                "shellrunner could not resume the {name} session {session}: {problem}. {find}"
            );
            let print = if cfg!(windows) { "Write-Host" } else { "echo" };
            term.write(&format!("{print} {}", quote(cfg!(windows), &text)));
            term.enters.push(bus::now() + 0.2);
            if let Some(t) = self.layout.tabs.get_mut(tab) {
                t.agent = None;
                t.pull_request = None;
            }
            self.changed();
            return;
        }
        let started = agent.session.is_some();
        let home = home_of(&agent);
        let session = agent.session.unwrap_or_default();
        let resume_id = match (codex, home) {
            (true, Some(home)) => crate::codex::resumable(&home, &session),
            _ => session.clone(),
        };
        let (var, argv) = if opencode {
            let mut argv = vec!["opencode"];
            if started {
                argv.extend(["--session", &session]);
            }
            ("SHELLRUNNER_OPENCODE", argv)
        } else if codex {
            ("CODEX_HOME", vec!["codex", "resume", &resume_id])
        } else if antigravity {
            (
                crate::antigravity::REPORTS,
                vec!["agy", "--conversation", &session],
            )
        } else if agent.transcript.is_none() {
            ("CLAUDE_CONFIG_DIR", vec!["claude"])
        } else {
            ("CLAUDE_CONFIG_DIR", vec!["claude", "--resume", &session])
        };
        let mut argv: Vec<String> = argv.into_iter().map(str::to_owned).collect();
        if claude && agent.transcript.is_some() {
            let mut pane = self.bus.pane(tab).unwrap_or_default();
            crate::choices::read_on(&mut pane);
            if !pane.pane.is_empty() {
                let _ = self.bus.save_pane(&pane);
            }
            argv.extend(chosen_flags(&pane));
        }
        argv.extend(held.unwrap_or_default());
        let line = command_line(
            cfg!(windows),
            Some(&cwd),
            var,
            match agent.kind.as_str() {
                "opencode" => Some("1"),
                "antigravity" => Some("on"),
                _ => agent.config_dir.as_deref(),
            },
            &argv,
        );
        term.write(&line);
        term.enters.push(bus::now() + 0.2);
    }

    /// Where the conversation of a Claude is now: another account may have taken it over.
    fn find_conversation(&self, agent: &mut Agent) {
        let own = agent
            .config_dir
            .as_deref()
            .map(PathBuf::from)
            .or_else(|| crate::paths::home().map(|h| h.join(".claude")));
        let others = self.accounts.iter().filter(|a| a.kind == "claude");
        let dirs: Vec<PathBuf> = own
            .into_iter()
            .chain(others.map(|a| a.config_dir.clone()))
            .collect();
        let default = dirs::home_dir().map(|h| h.join(".claude"));
        locate(agent, &dirs, default.as_deref());
    }

    /// Whether the agent in `tab` could be resumed once its terminal is gone.
    pub(super) fn can_come_back(&self, tab: &str) -> bool {
        let agent = self.layout.tabs.get(tab).and_then(|t| t.agent.clone());
        agent.is_some_and(|mut agent| {
            if agent.kind == "claude" {
                self.find_conversation(&mut agent);
            }
            lost(&agent).is_none()
        })
    }

    pub(super) fn bus_events(&mut self) {
        for (_, ev) in self.bus.take_events() {
            let Some(tab) = ev["pane"].as_str().map(str::to_owned) else {
                continue;
            };
            if ev["type"] == "differs" {
                let name = self.workspace_name_of(&tab).unwrap_or_default();
                let text = ev["text"].as_str().unwrap_or("");
                self.notify(Some(&tab), &name, text);
                continue;
            }
            if ev["type"] == "message"
                && (self.asleep.contains(&tab) || self.terms.contains_key(&tab))
            {
                self.deliver_or_hold(&tab, ev);
                continue;
            }
            if !self.terms.contains_key(&tab) {
                continue;
            }
            match ev["type"].as_str() {
                Some("message") => self.message(&tab, &ev),
                Some("limit") => self.begin_handover(&tab, &ev, true),
                Some("handover") => self.begin_handover(&tab, &ev, false),
                _ => {}
            }
        }
    }

    /// How a message names its sender to the user and the receiving agent.
    pub(super) fn sender_name(&self, from: &str, account: &str, from_name: Option<&str>) -> String {
        match self
            .workspace_name_of(from)
            .or_else(|| from_name.map(str::to_owned))
        {
            Some(w) => format!("{w} ({account})"),
            None if account.is_empty() => from.to_string(),
            None => account.to_string(),
        }
    }

    pub(super) fn message(&mut self, tab: &str, ev: &Value) {
        let from = ev["from"].as_str().unwrap_or("");
        let account = ev["fromAccount"].as_str().unwrap_or("");
        let name = self.sender_name(from, account, ev["fromName"].as_str());
        let kind = ev["kind"].as_str().unwrap_or("claude");
        if kind == "claude" && (!self.bus.has_messages(tab) || self.post_messages(tab)) {
            return;
        }
        let now = bus::now();
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        if kind != "claude" {
            let text = ev["text"].as_str().unwrap_or("");
            let answer = if bus::no_hooks(Some(kind)) {
                format!(" (answer with the shellrunner send_message tool, to: \"{from}\")")
            } else {
                String::new()
            };
            term.input.queue(
                &format!("[shellrunner] Message from {name}: {text}{answer}"),
                false,
                now,
            );
        } else {
            term.input.queue(
                &format!("[shellrunner] New message from {name}."),
                true,
                now,
            );
        }
    }

    pub(super) fn visible_accounts(&self) -> impl Iterator<Item = &crate::accounts::Account> {
        self.accounts
            .iter()
            .filter(|a| !self.settings.hidden_accounts.contains(&a.id))
    }

    pub(super) fn begin_handover(&mut self, tab: &str, ev: &Value, limit: bool) {
        let now = bus::now();
        let no_hooks = bus::no_hooks(ev["kind"].as_str());
        let from = account_of_kind(ev["kind"].as_str(), ev["account"].as_str());
        let from_name = self.settings.name_of(&from);
        // One that waited for a reset met its limit before, and an account was found for it.
        if limit && ev["again"] != true {
            let until = self
                .usage
                .by_account
                .get(&from)
                .and_then(|u| crate::limits::full_until(u, now))
                .unwrap_or(now + 1800.0);
            self.exhausted.insert(from.clone(), until);
            self.limit_before_switch(tab, now);
            if let Ok(pane) = serde_json::from_value::<PaneState>(ev.clone()) {
                self.waits_for_reset(tab, &pane, now);
            }
        }
        let Some(term) = self.terms.get(tab) else {
            return;
        };
        if term.handover.is_some() {
            return;
        }
        let draft = term.unsent(no_hooks);
        let handed_out = self.is_handed_out(tab);
        let target = ev["target"].as_str().unwrap_or("").trim().to_lowercase();
        let again = ev["again"] == true;
        let named = ((!limit || again) && !target.is_empty()).then(|| {
            let account = self.account_named(&target);
            account.map(|a| a.id.clone())
        });
        let to = match named {
            Some(Some(id)) if id == from => {
                let text = format!("The agent already runs on {from_name}.");
                return self.notify(Some(tab), "Handover failed", &text);
            }
            Some(Some(id)) => Some(id),
            Some(None) => {
                let text = format!("There is no account \"{target}\".");
                return self.notify(Some(tab), "Handover failed", &text);
            }
            None => self.pick(&from, now, handed_out),
        };
        let Some(to) = to else {
            let why = self.why_none(&from, handed_out, now);
            let goes_on = match self.goes_on_at(tab) {
                Some(_) => " The agent waits and then goes on by itself.",
                None => "",
            };
            let (title, body) = if limit {
                (
                    "No account left",
                    format!("{from_name} reached its limit and no other account that may take over has room.{why}{goes_on}"),
                )
            } else {
                (
                    "Handover failed",
                    format!("No other account has room.{why}"),
                )
            };
            return self.notify(Some(tab), title, &body);
        };
        let to_name = self.settings.name_of(&to);
        let why = if limit {
            "reached its limit"
        } else {
            "handed over"
        };
        self.notify(
            Some(tab),
            &format!("Continues on {to_name}"),
            &format!("{from_name} {why}; the work goes on on {to_name}."),
        );
        if draft {
            self.notify(
                Some(tab),
                "Handover waits for your input",
                "Send or clear (Ctrl+C) what you typed in that pane, then the handover starts.",
            );
        }
        if let Some(term) = self.terms.get_mut(tab) {
            term.handover = Some(Handover {
                from,
                to,
                limit,
                quiet: false,
                asks: false,
                returned: false,
                phase: Phase::Draft {
                    until: now + DRAFT_WAIT,
                },
            });
        }
    }

    /// The Claude account of that name, or the work account whose week ends first.
    pub(super) fn account_for(&self, name: &str) -> Result<String, String> {
        if !name.is_empty() {
            return self
                .named_account(name, Some("claude"))
                .map_err(|e| format!("{e} Nothing was started."));
        }
        let now = bus::now();
        let free = self
            .work_accounts("claude")
            .filter(|a| self.has_room(a, now));
        if let Some(first) = free.min_by(|a, b| self.before(&a.id, &b.id, now)) {
            return Ok(first.id.clone());
        }
        if !self.is_kept_free(&self.settings.main_account) {
            return Ok(self.default_account());
        }
        let work = self.work_accounts("claude").map(|a| a.id.as_str());
        Err(format!(
            "Every work account is at its usage limit.{}{} Nothing was started.",
            self.next_room(work, now),
            self.main_stays_free()
        ))
    }

    /// Whether an account gets no agent that was handed out unless somebody names it: the main
    /// one, if there is another Claude account to work on.
    pub(super) fn is_kept_free(&self, id: &str) -> bool {
        let main = &self.settings.main_account;
        let mut others = self.visible_accounts().filter(|a| a.id != *main);
        !main.is_empty() && id == main && others.any(|a| a.kind == "claude")
    }

    /// The accounts of a provider that handed-out agents may run on without being named.
    pub(super) fn work_accounts<'a>(
        &'a self,
        kind: &'a str,
    ) -> impl Iterator<Item = &'a crate::accounts::Account> {
        self.visible_accounts()
            .filter(move |a| a.kind == kind && !self.is_kept_free(&a.id))
    }

    fn main_stays_free(&self) -> String {
        let main = self.settings.name_of(&self.settings.main_account);
        format!(" {main} is the main account and gets a task only by its name.")
    }

    /// Which of these accounts has room again first, and when.
    pub(super) fn next_room<'a>(&self, ids: impl Iterator<Item = &'a str>, now: f64) -> String {
        ids.filter_map(|id| Some((id, self.full_account(id, now)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(String::new(), |(id, until)| {
                format!(
                    " {} has room again in {}.",
                    self.settings.name_of(id),
                    super::brief::say((until - now).max(0.0) as u64)
                )
            })
    }

    /// When an agent that found no other account can go on, and why the main one is none.
    pub(super) fn why_none(&self, from: &str, handed_out: bool, now: f64) -> String {
        let kept = |id: &str| handed_out && self.is_kept_free(id);
        let may = |id: &str| id == from || self.settings.takes_over(id) && !kept(id);
        let ids = self.visible_accounts().map(|a| a.id.as_str());
        let mut why = self.next_room(ids.filter(|id| may(id)), now);
        let main = &self.settings.main_account;
        if from != main && kept(main) {
            why.push_str(&self.main_stays_free());
        }
        why
    }

    /// Why an account was taken for a task that named none, to follow its name in a sentence.
    pub(super) fn why_picked(&self, id: &str, now: f64) -> String {
        let kind = bus::kind_of(id);
        let what = match self.is_kept_free(&self.settings.main_account) && kind == "claude" {
            true => "work account".to_string(),
            false => format!("{} account", agent_name(kind)),
        };
        let mut free: Vec<_> = self
            .work_accounts(kind)
            .filter(|a| self.has_room(a, now))
            .collect();
        free.sort_by(|a, b| self.before(&a.id, &b.id, now));
        let week = self.week_ends(id, now).filter(|_| self.has_main());
        match (free.as_slice(), week) {
            _ if self.work_accounts(kind).count() < 2 => format!("the only {what}"),
            ([], _) => "as none has room".into(),
            ([_], _) => format!("the only {what} with room"),
            ([first, ..], _) if first.id != id => format!("the first {what} that can run it"),
            (_, Some(end)) => format!(
                "the {what} whose week ends first, in {}",
                super::brief::say((end - now).max(0.0) as u64)
            ),
            _ => format!("the {what} with the most room"),
        }
    }

    fn has_main(&self) -> bool {
        !self.settings.main_account.is_empty()
    }

    fn week_ends(&self, id: &str, now: f64) -> Option<f64> {
        let week = self.usage.by_account.get(id)?.as_of(now).seven_day?;
        Some(now + week.resets_in(now)? as f64)
    }

    /// Which of two accounts of one provider is taken first: the main one last, else the one whose
    /// week ends first, as what is left of it is lost then. Without a main account, and where the
    /// weeks do not tell, the one with the most room in its 5-hour limit.
    pub(super) fn before(&self, a: &str, b: &str, now: f64) -> std::cmp::Ordering {
        let main = |id: &str| id == self.settings.main_account;
        let used = |id: &str| {
            let usage = self.usage.by_account.get(id);
            let window = usage.and_then(|u| u.as_of(now).five_hour);
            window.and_then(|w| w.utilization).unwrap_or(50.0)
        };
        let ends = |id: &str| {
            let end = self.week_ends(id, now).filter(|_| self.has_main());
            end.unwrap_or(f64::INFINITY)
        };
        main(a)
            .cmp(&main(b))
            .then(ends(a).total_cmp(&ends(b)))
            .then(used(a).total_cmp(&used(b)))
    }

    /// The account a running agent goes on with, among those that may take over: another Claude
    /// account, the main one last and never for an agent that was handed out, then Codex and
    /// last Antigravity.
    pub(super) fn pick(&self, from: &str, now: f64, handed_out: bool) -> Option<String> {
        self.visible_accounts()
            .filter(|a| a.id != from && self.settings.takes_over(&a.id))
            .filter(|a| !(handed_out && self.is_kept_free(&a.id)))
            .filter(|a| self.has_room(a, now))
            .min_by(|a, b| {
                let turn = |kind: &str| ["claude", "codex"].iter().position(|k| *k == kind);
                let turn = |kind: &str| turn(kind).unwrap_or(2);
                turn(a.kind)
                    .cmp(&turn(b.kind))
                    .then(self.before(&a.id, &b.id, now))
            })
            .map(|a| a.id.clone())
    }

    /// Whether another agent, the desktop app or a task started the agent of a terminal.
    pub(super) fn is_handed_out(&self, tab: &str) -> bool {
        let opened = self.layout.tabs.get(tab);
        opened.is_some_and(|t| t.started_by.is_some())
            || self
                .bus
                .pane(tab)
                .is_some_and(|p| super::providers::was_handed_out(&p))
    }

    pub(super) fn end_handover(&mut self, tab: &str, error: Option<&str>) {
        if let Some(term) = self.terms.get_mut(tab) {
            term.handover = None;
            if error.is_none() {
                term.agent_ends_at = term.agent_ends_at.map(|_| bus::now() + 30.0);
            }
        }
        match error {
            None => self.stop_waiting(tab),
            Some(_) => self.waits_here(tab),
        }
        if let Some(error) = error {
            self.notify(Some(tab), "Handover failed", error);
        }
    }

    pub(super) fn step_handover(&mut self, tab: &str, now: f64) {
        let switching = |core: &Self| {
            let term = core.terms.get(tab)?;
            Some(term.handover.as_ref()?.switching_to()?.to_string())
        };
        let waits = |h: &Handover| matches!(h.phase, Phase::Draft { .. } | Phase::Turn { .. });
        let pending = self.terms.get(tab).and_then(|t| t.handover.as_ref());
        // The hook writes the status before its event is read.
        if pending.is_some_and(|h| !h.limit && waits(h))
            && self.bus.pane(tab).is_some_and(|p| p.status == "limit")
        {
            self.limit_before_switch(tab, now);
        }
        let before = switching(self);
        self.advance_handover(tab, now);
        let after = switching(self);
        let leaves = |h: &Handover| matches!(h.phase, Phase::Exit { .. });
        let term = self.terms.get(tab);
        if before.is_none() && term.is_some_and(|t| t.handover.as_ref().is_some_and(leaves)) {
            if let Some(why) = self.before_exit(tab, now) {
                return self.end_handover(tab, Some(&why));
            }
        }
        if after != before {
            self.state_dirty = true;
        }
    }

    fn advance_handover(&mut self, tab: &str, now: f64) {
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        let Some(mut handover) = term.handover.take() else {
            return;
        };
        let pane = self.bus.pane(tab).unwrap_or_default();
        let ended = pane.status == "ended";
        let no_hooks = bus::no_hooks(pane.kind.as_deref());
        let name = agent_name(pane.kind.as_deref().unwrap_or("claude"));
        let draft = term.unsent(no_hooks);
        // A move somebody asked for waits as long as the turn takes.
        let turn_until = match handover.limit {
            true => now + TURN_WAIT,
            false => f64::INFINITY,
        };
        let in_turn = matches!(pane.status.as_str(), "working" | "asking");
        let limit = handover.limit;
        let stopped = || {
            let working = pane.status == "working";
            pane.transcript
                .as_deref()
                .is_some_and(|t| interrupted(t) && (limit || !working || changed_since(t, pane.at)))
        };
        match handover.phase {
            Phase::Draft { until } => {
                if !draft {
                    handover.phase = Phase::Turn { until: turn_until };
                } else if now > until {
                    return self.end_handover(
                        tab,
                        Some("The input in that pane was not sent or cleared within 30 minutes."),
                    );
                }
            }
            Phase::Turn { until } => {
                if no_hooks {
                    if !matches!(pane.status.as_str(), "working" | "asking") {
                        handover.phase = Phase::Exit {
                            attempt: 0,
                            step: 0,
                            at: now + 1.5,
                        };
                    } else if now > until {
                        return self.end_handover(
                            tab,
                            Some(&format!("{name} did not end its turn within 15 minutes.")),
                        );
                    }
                    term.handover = Some(handover);
                    return;
                }
                let working = pane.status == "working";
                let busy = working || in_turn && !handover.limit;
                let over = !busy || stopped() || now > until;
                if over {
                    handover.phase = Phase::Exit {
                        attempt: 0,
                        step: 0,
                        at: now + 1.5,
                    };
                }
            }
            Phase::Exit { attempt, step, at } => {
                let next = |attempt, step, wait| Phase::Exit {
                    attempt,
                    step,
                    at: now + wait,
                };
                if ended {
                    handover.phase = Phase::Launch { at: now + 1.0 };
                } else if now >= at {
                    let busy = no_hooks
                        && step < 2
                        && matches!(term.reports.status(now), Some(("working" | "asking", _)));
                    let begun = !handover.limit && step < 2 && in_turn && !stopped();
                    handover.phase = match step {
                        _ if busy || begun => Phase::Turn { until: turn_until },
                        0 if draft && (!no_hooks || attempt == 0 || term.input.has_draft()) => {
                            Phase::Draft {
                                until: now + DRAFT_WAIT,
                            }
                        }
                        // Works without commands; with a question open, the next attempt ends it.
                        0 if !no_hooks && attempt > 0 => {
                            term.write("\x03\x03");
                            next(attempt, 3, 6.0)
                        }
                        0 => {
                            if attempt > 0 {
                                term.write("\x03");
                            } else if no_hooks && term.screen.input_empty().is_none() {
                                term.write("\x1b");
                            }
                            next(attempt, 1, 0.5)
                        }
                        1 if no_hooks && draft => Phase::Draft {
                            until: now + DRAFT_WAIT,
                        },
                        1 if no_hooks && term.screen.input_empty().is_none() => {
                            next(attempt, 3, 1.0)
                        }
                        1 => {
                            term.write("/exit");
                            let wait = if no_hooks { CODEX_ENTER_AFTER } else { 0.4 };
                            next(attempt, 2, wait)
                        }
                        2 => {
                            term.write("\r");
                            next(attempt, 3, 6.0)
                        }
                        _ if attempt < 2 => next(attempt + 1, 0, 0.0),
                        _ => return self.end_handover(tab, Some(&format!("{name} did not exit."))),
                    };
                }
            }
            Phase::Launch { at } => {
                if now >= at {
                    term.handover = Some(handover);
                    return self.launch(tab, pane, now);
                }
            }
            Phase::Confirm {
                since,
                seen,
                asked,
                at,
            } => {
                if handover.returned {
                    let error = format!(
                        "{} ended right after it was started on {}. Its output stays in the terminal.",
                        agent_name(bus::kind_of(&handover.to)),
                        self.settings.name_of(&handover.to)
                    );
                    return self.end_handover(tab, Some(&error));
                }
                if now >= at {
                    let screen = term.screen.screen_text();
                    let selected = screen
                        .lines()
                        .rev()
                        .map(str::trim_start)
                        .find_map(|l| l.strip_prefix("❯ "))
                        .unwrap_or("")
                        .trim_start();
                    let trust = screen.contains("Yes, I trust this folder")
                        && (selected.starts_with("No, exit")
                            || selected.starts_with("Yes, I trust"));
                    let asks = no_hooks && pane.status == "asking";
                    if asked.is_some() && screen.contains("because this folder isn't trus") {
                        return self.end_handover(tab, Some("The folder was not trusted."));
                    }
                    handover.asks = trust || asks;
                    if handover.asks {
                        let first = asked.unwrap_or(now);
                        if now - first > DRAFT_WAIT {
                            return self.end_handover(
                                tab,
                                Some("Nobody answered whether to trust the folder."),
                            );
                        }
                        handover.phase = Phase::Confirm {
                            since: now,
                            seen,
                            asked: Some(first),
                            at: now + 0.6,
                        };
                        term.handover = Some(handover);
                        if asked.is_none() && !asks {
                            self.mark(
                                tab,
                                None,
                                "Handover waits: Claude asks whether you trust this folder.",
                            );
                        }
                        return;
                    }
                    let ask = screen.contains("This session belongs to another account");
                    let copy = screen.contains("Copy this session to");
                    if ask {
                        term.write(if selected.starts_with("Copy to") {
                            "\r"
                        } else {
                            "\x1b[B"
                        });
                    } else if copy {
                        term.write(if selected.starts_with("Continue") {
                            "\r"
                        } else {
                            "\x1b[A"
                        });
                    }
                    let done = term.sign == Sign::Works
                        || (handover.quiet && !ended && !ask && !copy)
                        || (!seen && !ask && !copy && now - since > crate::paths::switched_secs())
                        || now - since > 90.0;
                    if done {
                        self.end_handover(tab, None);
                        if handover.quiet {
                            self.nudge_after_switch(tab);
                        }
                        return;
                    }
                    handover.phase = Phase::Confirm {
                        since,
                        seen: seen || ask || copy,
                        asked,
                        at: now + 0.6,
                    };
                }
            }
        }
        if let Some(term) = self.terms.get_mut(tab) {
            term.handover = Some(handover);
        }
    }

    /// Resumes the session on the other account in the same shell.
    fn launch(&mut self, tab: &str, mut pane: PaneState, now: f64) {
        let Some((from, to, limit, quiet)) = self
            .terms
            .get(tab)
            .and_then(|t| t.handover.as_ref())
            .map(|h| (h.from.clone(), h.to.clone(), h.limit, h.quiet))
        else {
            return;
        };
        let Some(session) = pane.session_id.clone().filter(|s| bus::valid_session_id(s)) else {
            return self.end_handover(tab, Some("shellrunner does not know this session"));
        };
        let kind = pane.kind.clone().unwrap_or_else(|| "claude".into());
        let no_hooks = bus::no_hooks(Some(&kind));
        let to_kind = bus::kind_of(&to);
        let from_name = self.settings.name_of(&from);
        let to_name = self.settings.name_of(&to);
        let reason = if limit {
            format!("{from_name} reached its usage limit")
        } else {
            format!("the previous agent handed it over from {from_name}")
        };
        crate::choices::read_on(&mut pane);
        if !no_hooks && to_kind == "claude" && pane.chosen_for.is_none() {
            pane.moved = Some(crate::choices::Choice {
                model: pane.model.clone(),
                effort: pane.effort.clone(),
            });
        }
        let mut told = String::new();
        if no_hooks || to_kind != "claude" {
            let source = match kind.as_str() {
                "claude" => "Claude Code",
                other => agent_name(other),
            };
            told = super::takeover::prompt(&pane, source, &reason);
            let missed = self.terms.get_mut(tab).map(|t| t.input.undelivered());
            for line in missed.into_iter().flatten() {
                told.push_str(&format!(" Not delivered before: «{line}»"));
            }
        }
        let note = pane
            .note
            .take()
            .map(|n| format!(" Its note: {n}"))
            .unwrap_or_default();
        let (var, dir, argv) = if to_kind != "claude" {
            let folder = pane.cwd.clone().unwrap_or_default();
            let held = match self.start_args(tab, to_kind, &to, &pane, &folder) {
                Ok(held) => held,
                Err(e) => return self.end_handover(tab, Some(&e)),
            };
            let (var, value, mut argv) = self.program(to_kind, &to);
            pane.kind = Some(to_kind.into());
            pane.account = value.clone().filter(|_| to_kind == "codex");
            argv.extend(held);
            argv.extend((to_kind == "antigravity").then(|| "-i".to_string()));
            argv.push(told);
            (var, value, argv)
        } else if no_hooks {
            if let Err(e) = self.lighten(tab, &to, &mut pane) {
                return self.end_handover(tab, Some(&e));
            }
            if let Some(cwd) = pane.cwd.as_deref() {
                self.trust_folder(&to, cwd);
            }
            self.unhook_calls(tab);
            pane.account = self.config_dir(&to);
            let mut argv = vec!["claude".to_string()];
            argv.extend(chosen_flags(&pane));
            match self.light_args(tab) {
                Ok(light) => argv.extend(light),
                Err(e) => return self.end_handover(tab, Some(&e)),
            }
            crate::term::push_prompt(&mut argv, told);
            // It starts anew without the old session, so that nothing is taken for a new Claude.
            pane.session_id = None;
            ("CLAUDE_CONFIG_DIR", self.config_dir(&to), argv)
        } else {
            let started = pane.transcript.as_deref().map(Path::new);
            if let Some(folder) = started.and_then(session_folder) {
                pane.cwd = Some(folder);
            }
            if let Some(cwd) = pane.cwd.as_deref() {
                self.trust_folder(&to, cwd);
            }
            if let Some(t) = started {
                if let Err(e) = crate::install::claim_session(&to, t, &session) {
                    crate::log::note(&format!("could not hand the session to the account: {e}"));
                }
            }
            let prompt = format!(
                "[shellrunner] This session continues on {to_name}: {reason}.{note} Pick up the task where it stopped."
            );
            self.unhook_calls(tab);
            pane.account = self.config_dir(&to);
            let mut argv = vec!["claude".to_string()];
            // Before its first prompt Claude has written nothing that could be resumed.
            if started.is_none_or(Path::is_file) {
                argv.extend(["--resume".into(), session]);
            }
            argv.extend(chosen_flags(&pane));
            match self.light_args(tab) {
                Ok(light) => argv.extend(light),
                Err(e) => return self.end_handover(tab, Some(&e)),
            }
            if !quiet {
                crate::term::push_prompt(&mut argv, prompt);
            }
            ("CLAUDE_CONFIG_DIR", self.config_dir(&to), argv)
        };
        let _ = self.bus.save_pane(&pane);
        if let Some(t) = self.layout.tabs.get_mut(tab) {
            t.account = to.clone();
            self.changed();
        }
        let line = command_line(
            cfg!(windows),
            pane.cwd.as_deref(),
            var,
            dir.as_deref(),
            &argv,
        );
        if let Some(term) = self.terms.get_mut(tab) {
            term.write(&line);
            term.enters.push(now + 0.2);
            if let Some(h) = term.handover.as_mut() {
                h.phase = Phase::Confirm {
                    since: now,
                    seen: false,
                    asked: None,
                    at: now + 1.0,
                };
            }
        }
    }
}

fn home_of(agent: &Agent) -> Option<PathBuf> {
    match &agent.config_dir {
        Some(d) => Some(PathBuf::from(d)),
        None => crate::paths::home().map(|h| h.join(bus::default_account(Some(&agent.kind)))),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_light_agent_has_the_working_tools_and_keeps_its_commands() {
        let tools = super::working_tools();
        assert!(tools.iter().all(|t| !t.contains(',')));
        for t in [
            "Bash",
            "Read",
            "Edit",
            "Write",
            "Grep",
            "Glob",
            "WebFetch",
            "WebSearch",
        ] {
            assert!(tools.contains(&t.to_string()), "{t}");
        }
        assert_eq!(tools.contains(&"PowerShell".to_string()), cfg!(windows));
        let mut pane = crate::bus::PaneState {
            profile: Some("lite".into()),
            ..Default::default()
        };
        assert!(!super::chosen_flags(&pane).contains(&"--disable-slash-commands".to_string()));
        let full = crate::bus::PaneState::default();
        assert!(!super::chosen_flags(&full).contains(&"--permission-mode".to_string()));
        pane.task = Some("T1".into());
        let flags = super::chosen_flags(&pane);
        let at = flags.iter().position(|f| f == "--permission-mode").unwrap();
        assert_eq!(flags[at + 1], "auto");
    }

    use super::*;
    use serde_json::json;

    const SESSION: &str = "e3afc2ae-79af-4b8b-bc27-4c371861dc22";

    fn slug(path: &Path) -> String {
        path.to_string_lossy()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect()
    }

    fn setup(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("sr-resume-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let start = root.join("repo");
        let sub = start.join("src-tauri");
        std::fs::create_dir_all(&sub).unwrap();
        (root, start, sub)
    }

    fn write_transcript(config: &Path, start: &Path, sub: &Path) -> PathBuf {
        let project = config.join("projects").join(slug(start));
        std::fs::create_dir_all(&project).unwrap();
        let file = project.join(format!("{SESSION}.jsonl"));
        let lines = [
            json!({"type": "mode"}),
            json!({"cwd": sub}),
            json!({"cwd": start}),
        ];
        std::fs::write(&file, lines.map(|l| l.to_string()).join("\n")).unwrap();
        file
    }

    fn agent(cwd: &Path, transcript: &Path) -> Agent {
        Agent {
            kind: "claude".into(),
            session: Some(SESSION.into()),
            config_dir: None,
            cwd: Some(cwd.to_string_lossy().into_owned()),
            transcript: Some(transcript.to_string_lossy().into_owned()),
        }
    }

    #[test]
    fn resumes_where_the_session_started_after_a_cd() {
        let (root, start, sub) = setup("cd");
        let config = root.join("config");
        let file = write_transcript(&config, &start, &sub);
        let mut a = agent(&sub, &file);
        locate(&mut a, &[config], None);
        assert_eq!(a.cwd.as_deref(), start.to_str());
        assert_eq!(a.transcript.as_deref(), file.to_str());
        assert_eq!(a.config_dir, None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn finds_a_transcript_that_is_not_where_it_was() {
        let (root, start, sub) = setup("moved");
        let (own, other) = (root.join("own"), root.join("other"));
        let file = write_transcript(&other, &start, &sub);
        let mut a = agent(&sub, &root.join("gone.jsonl"));
        locate(&mut a, &[own, other.clone()], None);
        assert_eq!(a.transcript.as_deref(), file.to_str());
        assert_eq!(a.cwd.as_deref(), start.to_str());
        assert_eq!(a.config_dir.as_deref(), other.to_str());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn names_no_folder_for_the_default_account() {
        let (root, start, sub) = setup("default");
        let (own, default) = (root.join("own"), root.join(".claude"));
        write_transcript(&default, &start, &sub);
        let mut a = agent(&sub, &root.join("gone.jsonl"));
        a.config_dir = Some(own.to_string_lossy().into_owned());
        locate(&mut a, &[own, default.clone()], Some(&default));
        assert_eq!(a.config_dir, None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn leaves_a_lost_session_as_it_was() {
        let (root, _, sub) = setup("lost");
        let mut a = agent(&sub, &root.join("gone.jsonl"));
        let before = a.clone();
        locate(&mut a, &[root.join("config")], None);
        assert!(a == before);
        let _ = std::fs::remove_dir_all(root);
    }
}
