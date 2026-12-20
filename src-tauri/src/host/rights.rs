//! Who may do what: the proof of the Claude desktop app and of shellrunner's window, the levels of
//! agents that were started for the user, the record, and who passes on the user's decisions.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

use super::{state_file, Core};
use crate::bus;
use crate::levels;
use crate::model::Grant;

const KEPT: usize = 500;

/// One line of the record: who decided what about whom.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub at: f64,
    /// `user` or `rule`; `chef` in records of earlier versions.
    pub by: String,
    pub agent: String,
    pub project: String,
    pub what: String,
}

fn record_file() -> PathBuf {
    state_file("chef-record.json")
}

fn settings_file(tab: &str) -> PathBuf {
    state_file("levels").join(format!("{tab}.json"))
}

/// What a folder counts as: its GitHub repository, else the root of its project, else itself.
pub(super) fn project_of(folder: &str) -> String {
    if folder.is_empty() {
        return String::new();
    }
    match crate::repo::project(Path::new(folder)) {
        Some((_, Some(repo))) => repo,
        Some((root, None)) => root.to_string_lossy().replace('\\', "/"),
        None => folder.replace('\\', "/"),
    }
}

fn normal(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

/// Whether two files are the same program: the host runs from a copy of the window's file.
fn same_program(a: &Path, b: &Path) -> bool {
    let len = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
    len(a).is_some()
        && len(a) == len(b)
        && matches!((std::fs::read(a), std::fs::read(b)), (Ok(x), Ok(y)) if x == y)
}

const DESKTOP_APPS: [&str; 3] = [
    "/windowsapps/claude_",
    "/claude.app/contents/",
    "/anthropicclaude/",
];

fn trusts_claims() -> bool {
    cfg!(debug_assertions) && std::env::var("SHELLRUNNER_TRUST_CLAIMED").as_deref() == Ok("1")
}

/// Test builds may take a client for the window without trusting what panes claim.
fn trusts_window() -> bool {
    trusts_claims()
        || cfg!(debug_assertions) && std::env::var("SHELLRUNNER_TRUST_WINDOW").as_deref() == Ok("1")
}

impl Core {
    /// Whether a local connection comes from the Claude desktop app: no terminal of ours above it,
    /// and a program of the app's installation among its parent processes.
    pub(super) fn is_desktop(&self, client: u64, claimed: &str) -> bool {
        if self.clients.get(&client).is_none_or(|c| c.remote) || self.caller_pane(client).is_some()
        {
            return false;
        }
        if trusts_claims() && claimed == "claude-desktop" {
            return true;
        }
        self.caller_chain(client).iter().any(|(pid, _)| {
            bus::exe_path(*pid).is_some_and(|p| {
                let p = normal(&p);
                DESKTOP_APPS.iter().any(|d| p.contains(d))
            })
        })
    }

    /// Whether a connection is shellrunner's own window, told by its program file, or a paired phone.
    pub(super) fn is_app(&self, client: u64) -> bool {
        let Some(c) = self.clients.get(&client) else {
            return false;
        };
        if c.remote {
            return c.greeted;
        }
        if self.caller_pane(client).is_some() || self.is_desktop(client, "") {
            return false;
        }
        if trusts_window() {
            return true;
        }
        let Some(theirs) = c.pid.and_then(bus::exe_path) else {
            return false;
        };
        let helper = crate::install::helper_path();
        normal(&theirs) != normal(&helper.to_string_lossy())
            && std::env::current_exe().is_ok_and(|mine| same_program(Path::new(&theirs), &mine))
    }

    /// Whether a connection may type into terminals: shellrunner's window or a paired phone.
    pub(super) fn may_type(&mut self, client: u64) -> bool {
        let local = self.clients.get(&client).is_some_and(|c| !c.remote);
        if let Some(known) = self.clients.get(&client).and_then(|c| c.app) {
            return known;
        }
        let app = self.is_app(client);
        if let Some(c) = self.clients.get_mut(&client).filter(|_| local) {
            c.app = Some(app);
        }
        app
    }

    /// Whether the Claude desktop app, entered as the chat session, is the caller.
    fn is_chat(&self, client: u64, claimed: &str) -> bool {
        self.chat_allowed() && self.is_desktop(client, claimed)
    }

    /// Removes the chef entry of earlier versions from the settings; its session goes on as one the
    /// user opened, and the agents it started keep their level.
    pub(super) fn forget_chef(&mut self) {
        let saved: Option<Value> = bus::read_json(&state_file("settings.json"));
        let Some(chef) = saved.as_ref().and_then(|s| s.get("chef")) else {
            return;
        };
        if let Some(tab) = chef["tab"].as_str().filter(|_| chef["on"] == true) {
            let tab = tab.to_string();
            self.record(
                "rule",
                &tab,
                "",
                "Chef sessions are gone; it goes on as a normal session",
            );
        }
        self.save_settings();
    }

    /// The level of a new agent: what is asked for, at most the one of the agent that starts it.
    pub(super) fn pass_on(&self, by: Option<&str>, asked: &Value) -> Result<u8, String> {
        let asked = match asked {
            Value::Null => levels::BUILD,
            v => v
                .as_u64()
                .filter(|n| (1..=2).contains(n))
                .ok_or("level is 1 (read) or 2 (build)")? as u8,
        };
        let own = by.and_then(|by| self.own_level(by));
        Ok(own.map_or(asked, |own| asked.min(own)))
    }

    /// The level of an agent that was started for the user; none for a session the user opened.
    pub(super) fn own_level(&self, tab: &str) -> Option<u8> {
        self.layout.tabs.get(tab)?.held_level()
    }

    /// Whether what the agent here publishes waits for the user.
    pub(super) fn steered(&self, tab: &str) -> bool {
        self.own_level(tab).is_some()
    }

    /// The arguments that hold a Claude session to its level; none for one the user opened.
    pub(super) fn level_args(&mut self, tab: &str) -> Result<Vec<String>, String> {
        self.restore_level(tab);
        let Some(level) = self
            .layout
            .tabs
            .get(tab)
            .and_then(|t| t.grant.as_ref())
            .map(|g| g.level)
        else {
            return Ok(Vec::new());
        };
        let gate = crate::install::hook_command(&crate::install::helper_path())
            .replace(" agent hook", " agent gate");
        let file = settings_file(tab);
        let mut settings = levels::settings(level, &gate);
        let pane = self.bus.pane(tab).unwrap_or_default();
        if pane.profile.as_deref() == Some("lite") {
            let home = crate::paths::home().unwrap_or_default();
            let folder = self.layout.tabs.get(tab).map(|t| t.cwd.clone());
            let (plugins, skills) =
                crate::inventory::loaded_by_default(&home, folder.as_deref().map(Path::new));
            settings = levels::light(settings, &plugins, &skills, &pane.skills);
        }
        bus::write_json(&file, &settings)
            .map_err(|e| format!("The rules of its level could not be written: {e}"))?;
        self.runs_at(tab, level);
        Ok(vec![
            "--settings".into(),
            file.to_string_lossy().into_owned(),
        ])
    }

    /// An agent that was started for the user comes back with the level it had, or with Build.
    fn restore_level(&mut self, tab: &str) {
        let pane = self.bus.pane(tab).unwrap_or_default();
        let Some(t) = self.layout.tabs.get(tab).filter(|t| t.grant.is_none()) else {
            return;
        };
        let Some(level) = t.held_level() else {
            return;
        };
        let project = project_of(&pane.cwd.unwrap_or_else(|| t.cwd.clone()));
        if let Some(t) = self.layout.tabs.get_mut(tab) {
            t.grant = Some(grant(level, project, ""));
        }
        self.changed();
    }

    /// Notes who started the agents of earlier versions, as far as the bus still knows it.
    pub(super) fn recall_starters(&mut self) {
        let mut found = false;
        for (tab, t) in self.layout.tabs.iter_mut() {
            if t.started_by.is_some() {
                continue;
            }
            if let Some(by) = self.bus.pane(tab).and_then(|p| p.started_by.or(p.starter)) {
                t.started_by = Some(by);
                found = true;
            }
        }
        if found {
            self.changed();
        }
    }

    fn runs_at(&mut self, tab: &str, level: u8) {
        if let Some(grant) = self.layout.tabs.get_mut(tab).and_then(|t| t.grant.as_mut()) {
            if grant.running != level {
                grant.running = level;
                self.changed();
            }
        }
    }

    pub(super) fn forget_level(&mut self, tab: &str) {
        let _ = std::fs::remove_file(settings_file(tab));
        if let Some(t) = self.layout.tabs.get_mut(tab) {
            if let Some(grant) = t.grant.take() {
                t.last_level = Some(grant.level);
            }
        }
    }

    pub(super) fn record(&mut self, by: &str, agent: &str, project: &str, what: &str) {
        let agent = self
            .workspace_name_of(agent)
            .unwrap_or_else(|| agent.to_string());
        self.record_book.push(Entry {
            at: bus::now(),
            by: by.into(),
            agent,
            project: project.into(),
            what: what.into(),
        });
        let over = self.record_book.len().saturating_sub(KEPT);
        self.record_book.drain(..over);
        let _ = bus::write_json(&record_file(), &self.record_book);
        self.state_dirty = true;
    }

    pub(super) fn read_record() -> Vec<Entry> {
        bus::read_json(&record_file()).unwrap_or_default()
    }

    /// The last lines of the record, as the windows show them.
    pub(super) fn record_state(&self) -> Value {
        let last = self.record_book.len().saturating_sub(50);
        json!(self.record_book[last..])
    }

    /// Whether `tab` runs a session the user opened: no task, no level, not started by an agent.
    pub(super) fn opened_by_user(&self, tab: &str) -> bool {
        !tab.is_empty()
            && self.own_level(tab).is_none()
            && !self.works_on_task(tab)
            && self
                .layout
                .tabs
                .get(tab)
                .is_some_and(|t| t.agent.is_some() && t.started_by.is_none())
    }

    /// What the user changes in the window.
    pub(super) fn window_request(
        &mut self,
        client: u64,
        method: &str,
        p: &Value,
    ) -> Result<Value, String> {
        if !self.is_app(client) {
            return Err("Only shellrunner's own window and the user's phone do this.".into());
        }
        match method {
            "agents.level" => {
                let tab = p["tab"].as_str().unwrap_or("").to_string();
                let level = match p["level"].as_u64() {
                    Some(1) => levels::READ,
                    Some(2) => levels::BUILD,
                    _ => return Err("level is 1 or 2".into()),
                };
                let grant = self
                    .layout
                    .tabs
                    .get_mut(&tab)
                    .and_then(|t| t.grant.as_mut())
                    .ok_or("No agent was started for the user there")?;
                grant.level = level;
                let project = grant.project.clone();
                self.changed();
                self.record(
                    "user",
                    &tab,
                    &project,
                    &format!("Level set to {}", levels::name(level)),
                );
                self.restart_agent(&tab)?;
            }
            "approvals.decide" => {
                let ids: Vec<String> = p["ids"]
                    .as_array()
                    .map(|i| {
                        i.iter()
                            .filter_map(|i| i.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                let note = p["note"]
                    .as_str()
                    .map(str::to_owned)
                    .filter(|n| !n.trim().is_empty());
                return self.decide(&ids, p["approve"] == true, "user in the window", None, note);
            }
            _ => return Err(format!("Unknown method {method}")),
        }
        Ok(Value::Null)
    }

    /// What agents ask of the host about approvals; the pane is the one the helper runs in.
    pub(super) fn agent_approvals(
        &mut self,
        client: u64,
        method: &str,
        p: &Value,
    ) -> Result<Value, String> {
        let claimed = p["pane"].as_str().unwrap_or("");
        let chat = self.is_chat(client, claimed);
        let desktop = self.is_desktop(client, claimed);
        let by = self.caller(client, claimed).unwrap_or_default();
        let mut p = p.clone();
        p["pane"] = json!(by);
        let p = &p;
        match method {
            "approvals.gate" => self.gate(p),
            "approvals.request" => self.ask_approval(p),
            "approvals.prompt" => self.permission_prompt(p),
            "approvals.wait" => self.permission_wait(p),
            "approvals.blocked" => self.permission_blocked(p),
            "approvals.pass" => self.permission_pass(p),
            "approvals.list" => {
                let own = self.opened_by_user(&by);
                self.list_approvals(&by, chat, own, desktop)
            }
            "approvals.confirm" | "approvals.deny" => {
                let own = self.opened_by_user(&by);
                if method == "approvals.confirm" && !chat {
                    if !own {
                        return Err(format!(
                            "Only the user says yes: in shellrunner's window, on their phone, or by telling the Claude desktop app or a session they opened themselves. No agent approves. {}",
                            self.refusal(&by, desktop, "pass on the user's yes")
                        ));
                    }
                    let given = &p["checks"];
                    let asked = self.user_asked(&by, super::approvals::APPROVE, |input| {
                        input["approvals"] == *given
                    });
                    match asked {
                        Ok(()) => {}
                        Err(super::approvals::Unproven::NotItsCall) => {
                            return Err(crate::agent_cli::NOT_ITS_CALL.into())
                        }
                        Err(super::approvals::Unproven::NotTyped) => return Err(
                            "Nothing was approved: your turn was not started by a message the user typed to you. Tell the user what waits and approve only after they say so in this session."
                                .into(),
                        ),
                        Err(super::approvals::Unproven::Unseen) => return Err(
                            "Nothing was approved: shellrunner did not see the user send the words of this turn in your terminal within the last 10 minutes, or something else reached you since. Tell the user what waits; they say yes again in this session or in shellrunner's window."
                                .into(),
                        ),
                    }
                }
                if !chat && !own {
                    return Err(self.refusal(&by, desktop, "pass on the user's decisions"));
                }
                let ids: Vec<String> = p["ids"]
                    .as_array()
                    .map(|i| {
                        i.iter()
                            .filter_map(|i| i.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                if ids.is_empty() {
                    return Err("Name the approvals.".into());
                }
                let through = if chat {
                    "user through the Claude desktop app".to_string()
                } else {
                    let name = self.workspace_name_of(&by).unwrap_or_else(|| by.clone());
                    format!("user in {name}")
                };
                if method == "approvals.confirm" {
                    self.decide(&ids, true, &through, Some(&p["checks"]), None)
                } else {
                    let note = p["reason"].as_str().map(str::to_owned);
                    self.decide(&ids, false, &through, None, note)
                }
            }
            _ => Err(format!("Unknown method {method}")),
        }
    }
}

pub(super) fn grant(level: u8, project: String, task: &str) -> Grant {
    Grant {
        level,
        running: level,
        project,
        task: task.chars().take(200).collect(),
        at: bus::now(),
    }
}
