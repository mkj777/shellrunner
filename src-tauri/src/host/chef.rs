//! The chef: this computer's session that starts and steers agents and gathers what they need approved.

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
    /// `user`, `chef` or `rule`.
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
        if trusts_claims() {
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
        self.settings.chef.chat && self.is_desktop(client, claimed)
    }

    /// The chef's terminal, while the mode is on and an agent runs there.
    pub(super) fn chef(&self) -> Option<&str> {
        let chef = &self.settings.chef;
        let tab = chef.tab.as_deref().filter(|_| chef.on)?;
        let agent = self.layout.tabs.get(tab)?.agent.is_some();
        agent.then_some(tab)
    }

    /// Whether the user made this terminal the chef and chef mode is on, also while its agent restarts.
    pub(super) fn is_chef_tab(&self, tab: &str) -> bool {
        let chef = &self.settings.chef;
        chef.on && !tab.is_empty() && chef.tab.as_deref() == Some(tab)
    }

    fn conversation(&self, tab: &str) -> Option<String> {
        let agent = self.layout.tabs.get(tab)?.agent.as_ref()?;
        let written = agent
            .transcript
            .as_deref()
            .is_some_and(|t| Path::new(t).is_file());
        (agent.kind == "claude" && written)
            .then(|| agent.session.clone())
            .flatten()
    }

    /// Keeps the agents a chef session started known as such once that terminal is no chef any more.
    pub(super) fn keep_chefs_agents(&mut self, chef: &str) {
        let started: Vec<String> = self
            .layout
            .tabs
            .keys()
            .filter(|tab| {
                self.bus
                    .pane(tab)
                    .is_some_and(|p| p.starter.as_deref() == Some(chef))
            })
            .cloned()
            .collect();
        for tab in started {
            if let Some(t) = self.layout.tabs.get_mut(&tab) {
                t.by_chef = true;
                self.changed();
            }
        }
    }

    /// Moves the chef role along when its conversation goes on in a terminal that the user opened.
    pub(super) fn follow_chef(&mut self) {
        if !self.settings.chef.on {
            return;
        }
        if let Some(session) = self.chef().and_then(|tab| self.conversation(tab)) {
            if self.settings.chef.session.as_ref() != Some(&session) {
                self.settings.chef.session = Some(session);
                self.save_settings();
            }
            return;
        }
        let Some(session) = self.settings.chef.session.clone() else {
            return;
        };
        let old = self.settings.chef.tab.clone();
        let next = self
            .layout
            .tabs
            .iter()
            .find(|(id, t)| {
                Some(id.as_str()) != old.as_deref()
                    && t.grant.is_none()
                    && t.started_by.is_none()
                    && (self.terms.contains_key(id.as_str()) || self.asleep.contains(id.as_str()))
                    && self.conversation(id).as_ref() == Some(&session)
            })
            .map(|(id, _)| id.clone());
        let Some(tab) = next else {
            return;
        };
        if let Some(old) = old {
            self.keep_chefs_agents(&old);
        }
        self.record("rule", &tab, "", "Chef role followed its session");
        self.settings.chef.tab = Some(tab);
        self.save_settings();
        self.sync_names();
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
        bus::write_json(&file, &levels::settings(level, &gate))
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
        let starter = pane.starter.as_deref();
        let by_chef = t.by_chef || starter.is_some_and(|s| self.is_chef_tab(s));
        let project = project_of(&pane.cwd.unwrap_or_else(|| t.cwd.clone()));
        if let Some(t) = self.layout.tabs.get_mut(tab) {
            t.grant = Some(grant(level, project, ""));
            t.by_chef = by_chef;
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
        self.chef_record.push(Entry {
            at: bus::now(),
            by: by.into(),
            agent,
            project: project.into(),
            what: what.into(),
        });
        let over = self.chef_record.len().saturating_sub(KEPT);
        self.chef_record.drain(..over);
        let _ = bus::write_json(&record_file(), &self.chef_record);
        self.state_dirty = true;
    }

    pub(super) fn read_record() -> Vec<Entry> {
        bus::read_json(&record_file()).unwrap_or_default()
    }

    /// The chef mode as the windows show it.
    pub(super) fn chef_state(&self) -> Value {
        let mut state = json!(self.settings.chef);
        state["active"] = json!(self.chef().is_some());
        let last = self.chef_record.len().saturating_sub(50);
        state["record"] = json!(self.chef_record[last..]);
        state["approvals"] = self.approvals_state();
        state
    }

    /// What the user changes in the window.
    pub(super) fn chef_request(
        &mut self,
        client: u64,
        method: &str,
        p: &Value,
    ) -> Result<Value, String> {
        if !self.is_app(client) {
            return Err("Only shellrunner's own window and the user's phone do this.".into());
        }
        match method {
            "chef.set" => {
                let mut chef = self.settings.chef.clone();
                if let Some(tab) = p["tab"].as_str() {
                    if !self.layout.tabs.get(tab).is_some_and(|t| t.agent.is_some()) {
                        return Err("No agent runs there".into());
                    }
                    if chef.tab.as_deref() != Some(tab) {
                        if let Some(old) = &chef.tab {
                            self.keep_chefs_agents(old);
                        }
                        chef.session = self.conversation(tab);
                        self.record("user", tab, "", "Chosen as chef");
                    }
                    chef.tab = Some(tab.into());
                }
                if let Some(chat) = p["chat"].as_bool() {
                    if chat != chef.chat {
                        self.record(
                            "user",
                            "",
                            "",
                            if chat {
                                "Claude desktop app entered as the chat session"
                            } else {
                                "Claude desktop app is no chat session"
                            },
                        );
                    }
                    chef.chat = chat;
                }
                if let Some(on) = p["on"].as_bool() {
                    if on != chef.on {
                        self.record(
                            "user",
                            "",
                            "",
                            if on { "Chef mode on" } else { "Chef mode off" },
                        );
                    }
                    chef.on = on;
                    if !on {
                        chef.session = None;
                    }
                }
                self.settings.chef = chef;
                self.save_settings();
                self.sync_names();
            }
            "chef.level" => {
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
                    .ok_or("The chef does not steer this one")?;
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
            "approvals.list" => self.list_approvals(&by, chat),
            "approvals.confirm" | "approvals.deny" => {
                let chef = !by.is_empty() && self.chef() == Some(by.as_str());
                if method == "approvals.confirm" && !chat {
                    if !chef {
                        return Err(
                            "Only the user says yes: in shellrunner's window, on their phone, or by telling the Claude desktop app entered as the chat session or the chef session. No other agent approves."
                                .into(),
                        );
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
                if !chat && !chef {
                    return Err(
                        "Only the chef or the chat session passes on the user's decisions.".into(),
                    );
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
                if method == "approvals.confirm" {
                    let by = if chat {
                        "user through the Claude desktop app"
                    } else {
                        "user through the chef session"
                    };
                    self.decide(&ids, true, by, Some(&p["checks"]), None)
                } else {
                    let note = p["reason"].as_str().map(str::to_owned);
                    let by = if chat {
                        "user through the Claude desktop app"
                    } else {
                        "user through the chef"
                    };
                    self.decide(&ids, false, by, None, note)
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
