//! Approvals: what an agent may not do by itself waits here until the user says yes or no.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;

use super::{state_file, Core};
use crate::bus::{self, Message};
use crate::levels;

/// An approved request that is not used within this time has to be asked for again.
const LASTS: f64 = 24.0 * 3600.0;
const KEPT: usize = 200;
const LONGEST: usize = 2_000;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Approval {
    pub id: String,
    /// The terminal of the agent that asked.
    pub agent: String,
    pub workspace: String,
    pub project: String,
    pub action: String,
    /// Exactly as the agent will run them.
    pub commands: Vec<String>,
    pub reason: String,
    pub ci: Option<String>,
    /// The commit the agent's branch was at; a new one ends the approval.
    pub head: Option<String>,
    /// The newest check run of the branch when it was asked; a change ends the approval.
    pub checks: Option<String>,
    pub at: f64,
    /// `open`, `approved`, `denied`, `done` or `expired`.
    pub state: String,
    pub by: Option<String>,
    pub decided: Option<f64>,
    pub note: Option<String>,
    pub used: Vec<String>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Book {
    next: u64,
    list: Vec<Approval>,
    /// Whether the chef was told about open approvals and has not listed them since.
    told: bool,
}

fn book_file() -> PathBuf {
    state_file("approvals.json")
}

impl Book {
    pub fn load() -> Book {
        bus::read_json(&book_file()).unwrap_or_default()
    }
}

fn text(v: &Value, longest: usize) -> String {
    v.as_str()
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(longest)
        .collect()
}

fn same(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

const AFTER: &str = "Go on with what works without it, then end your turn. You get a message \
    with the decision; do not wait, poll, retry it or get it done another way.";

impl Core {
    fn save_book(&mut self) {
        let over = self.approvals.list.len().saturating_sub(KEPT);
        if over > 0 {
            let mut dropped = 0;
            self.approvals.list.retain(|a| {
                let old = dropped < over && !matches!(a.state.as_str(), "open" | "approved");
                dropped += usize::from(old);
                !old
            });
        }
        let _ = bus::write_json(&book_file(), &self.approvals);
        self.state_dirty = true;
    }

    fn new_approval(&mut self, tab: &str, mut a: Approval) -> String {
        self.approvals.next += 1;
        a.id = format!("A{}", self.approvals.next);
        a.agent = tab.into();
        a.workspace = self.workspace_name_of(tab).unwrap_or_else(|| tab.into());
        a.at = bus::now();
        a.state = "open".into();
        let id = a.id.clone();
        let what = format!("{id} asked: {}", a.action);
        let body = format!("{}: {}", a.workspace, a.action);
        let project = a.project.clone();
        self.approvals.list.push(a);
        self.save_book();
        self.record("rule", tab, &project, &what);
        self.notify(Some(tab), "Approval needed", &body);
        self.tell_chef();
        id
    }

    /// Wakes the chef once while approvals wait; listing them lets the next one wake it again.
    fn tell_chef(&mut self) {
        let Some(chef) = self.chef().map(str::to_owned) else {
            return;
        };
        if self.approvals.told {
            return;
        }
        let open = self.open_approvals().count();
        if open == 0 {
            return;
        }
        self.approvals.told = true;
        let _ = bus::write_json(&book_file(), &self.approvals);
        self.tell_agent(
            &chef,
            &format!(
                "{open} approval(s) of your agents wait for the user. Call the approvals tool to list \
                 them, explain each to the user in a sentence and pass on their answer with approve \
                 or deny. You cannot approve anything yourself."
            ),
        );
    }

    fn tell_agent(&mut self, to: &str, text: &str) {
        let message = Message {
            from: "shellrunner".into(),
            from_account: String::new(),
            from_folder: String::new(),
            text: text.into(),
            at: bus::now(),
            workspace: Some("shellrunner".into()),
            computer: None,
        };
        let _ = self.bus.send(to, &message);
    }

    fn open_approvals(&self) -> impl Iterator<Item = &Approval> {
        self.approvals.list.iter().filter(|a| a.state == "open")
    }

    /// The hook of a steered agent asks whether a command may run.
    pub(super) fn gate(&mut self, p: &Value) -> Result<Value, String> {
        let tab = p["pane"].as_str().unwrap_or("").to_string();
        let command = text(&p["command"], LONGEST);
        let Some(kind) = levels::gated(&command) else {
            return Ok(json!({"decision": "none"}));
        };
        if !self.steered(&tab) {
            return Ok(json!({"decision": "none"}));
        }
        let head = p["head"].as_str().map(str::to_owned);
        let checks = p["checks"].as_str().map(str::to_owned);
        let now = bus::now();
        let found = self.approvals.list.iter().position(|a| {
            a.agent == tab
                && a.state == "approved"
                && a.commands.iter().any(|c| same(c, &command))
                && !a.used.iter().any(|c| same(c, &command))
        });
        if let Some(i) = found {
            let a = &mut self.approvals.list[i];
            let moved = a.head.is_some() && head.is_some() && a.head != head;
            let rerun = a.checks.is_some() && checks.is_some() && a.checks != checks;
            let stale = now - a.decided.unwrap_or(a.at) > LASTS;
            if moved || rerun || stale {
                a.state = "expired".into();
                a.note = Some(if moved {
                    "the branch got new commits after the approval".into()
                } else if rerun {
                    "the checks of the branch changed after the approval".into()
                } else {
                    "it was not used within a day".into()
                });
                let id = a.id.clone();
                let note = a.note.clone().unwrap_or_default();
                self.save_book();
                return Ok(json!({"decision": "deny", "reason": format!(
                    "Approval {id} no longer holds: {note}. Ask for it again with request_approval. {AFTER}"
                )}));
            }
            a.used.push(command.clone());
            if a.commands.iter().all(|c| a.used.iter().any(|u| same(u, c))) {
                a.state = "done".into();
            }
            let (id, project) = (a.id.clone(), a.project.clone());
            self.save_book();
            self.record("user", &tab, &project, &format!("{id} ran: {command}"));
            return Ok(json!({"decision": "allow", "reason": format!(
                "The user approved this as {id} through shellrunner."
            )}));
        }
        let waiting = self
            .open_approvals()
            .find(|a| a.agent == tab && a.commands.iter().any(|c| same(c, &command)))
            .map(|a| a.id.clone());
        let id = match waiting {
            Some(id) => id,
            None => {
                let project = super::chef::project_of(p["cwd"].as_str().unwrap_or(""));
                self.new_approval(
                    &tab,
                    Approval {
                        project,
                        action: kind,
                        commands: vec![command],
                        reason: text(&p["description"], 300),
                        head,
                        checks,
                        ..Approval::default()
                    },
                )
            }
        };
        Ok(json!({"decision": "deny", "reason": format!(
            "This needs the user's approval. It waits as {id} in shellrunner, where the user decides. {AFTER} \
             Related steps (push, pull request, merge, tag, release) go into one request with request_approval."
        )}))
    }

    /// An agent asks for an approval before it runs into the gate.
    pub(super) fn ask_approval(&mut self, p: &Value) -> Result<Value, String> {
        let tab = p["pane"].as_str().unwrap_or("").to_string();
        if !self.layout.tabs.contains_key(&tab) {
            return Err("Only an agent in a shellrunner terminal can ask for an approval.".into());
        }
        let commands: Vec<String> = p["commands"]
            .as_array()
            .map(|c| {
                c.iter()
                    .map(|c| text(c, LONGEST))
                    .filter(|c| !c.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let action = text(&p["action"], 200);
        if action.is_empty() || commands.is_empty() || commands.len() > 10 {
            return Err("Say the action and the exact commands (one to ten).".into());
        }
        let id = self.new_approval(
            &tab,
            Approval {
                project: super::chef::project_of(p["cwd"].as_str().unwrap_or("")),
                action,
                commands,
                reason: text(&p["reason"], 500),
                ci: Some(text(&p["ci"], 200)).filter(|c| !c.is_empty()),
                head: p["head"].as_str().map(str::to_owned),
                checks: p["checks"].as_str().map(str::to_owned),
                ..Approval::default()
            },
        );
        Ok(json!({"id": id, "note": format!(
            "It waits for the user. Run the commands only after the message that {id} was approved, \
             exactly as written here. {AFTER}"
        )}))
    }

    /// The open approvals, short, for the chef to explain.
    pub(super) fn list_approvals(&mut self, by: &str, chat: bool) -> Result<Value, String> {
        if !chat && (by.is_empty() || self.chef() != Some(by)) {
            return Err(
                "Only the chef or the chat session lists the approvals.".into(),
            );
        }
        self.approvals.told = false;
        let now = bus::now();
        let open: Vec<Value> = self
            .open_approvals()
            .map(|a| {
                let mut v = json!({"id": a.id, "agent": a.workspace, "project": a.project,
                    "action": a.action, "commands": a.commands, "reason": a.reason,
                    "waits_minutes": ((now - a.at) / 60.0) as u64});
                if let Some(ci) = &a.ci {
                    v["ci"] = json!(ci);
                }
                v
            })
            .collect();
        let _ = bus::write_json(&book_file(), &self.approvals);
        Ok(json!({"open": open}))
    }

    /// Says yes or no to approvals. Only the user decides: in the window, or through the chef's
    /// tool that Claude Code always puts before the user, which repeats the full commands.
    pub(super) fn decide(
        &mut self,
        ids: &[String],
        yes: bool,
        by: &str,
        commands: Option<&Value>,
        note: Option<String>,
    ) -> Result<Value, String> {
        for id in ids {
            let a = self
                .open_approvals()
                .find(|a| &a.id == id)
                .ok_or_else(|| format!("{id} does not wait for a decision"))?;
            if let Some(shown) = commands {
                let shown: Vec<String> = shown[id.as_str()]
                    .as_array()
                    .map(|c| c.iter().map(|c| text(c, LONGEST)).collect())
                    .unwrap_or_default();
                let matches = shown.len() == a.commands.len()
                    && shown.iter().zip(&a.commands).all(|(s, c)| same(s, c));
                if !matches {
                    return Err(format!(
                        "The commands given for {id} are not the ones it asks for; nothing was approved. Give them exactly as listed."
                    ));
                }
            }
        }
        let now = bus::now();
        let mut done = Vec::new();
        for id in ids {
            let Some(a) = self.approvals.list.iter_mut().find(|a| &a.id == id) else {
                continue;
            };
            a.state = if yes { "approved" } else { "denied" }.into();
            a.by = Some(by.into());
            a.decided = Some(now);
            a.note = note.clone();
            done.push(a.clone());
        }
        self.save_book();
        for a in &done {
            let what = if yes {
                format!("{} approved: {}", a.id, a.action)
            } else {
                format!("{} denied: {}", a.id, a.action)
            };
            self.record("user", &a.agent, &a.project, &what);
            let text = if yes {
                format!(
                    "Approval {} ({}) was granted by the user. Run exactly these commands now, unchanged, once: {}. \
                     It ends if the branch gets new commits or its checks change first.",
                    a.id,
                    a.action,
                    a.commands.join(" ; ")
                )
            } else {
                format!(
                    "Approval {} ({}) was denied by the user{}. Do not run it or anything that does the same.",
                    a.id,
                    a.action,
                    a.note.as_deref().map(|n| format!(": {n}")).unwrap_or_default()
                )
            };
            self.tell_agent(&a.agent.clone(), &text);
        }
        Ok(json!({"decided": done.iter().map(|a| &a.id).collect::<Vec<_>>()}))
    }

    /// Approvals of a terminal that is gone can no longer be used.
    pub(super) fn drop_approvals_of(&mut self, tab: &str) {
        let mut changed = false;
        for a in self
            .approvals
            .list
            .iter_mut()
            .filter(|a| a.agent == tab && matches!(a.state.as_str(), "open" | "approved"))
        {
            a.state = "expired".into();
            a.note = Some("the agent was closed".into());
            changed = true;
        }
        if changed {
            self.save_book();
        }
    }

    /// What the windows show: everything that waits, and the last decisions.
    pub(super) fn approvals_state(&self) -> Value {
        let mut shown: Vec<&Approval> = self.open_approvals().collect();
        shown.extend(
            self.approvals
                .list
                .iter()
                .rev()
                .filter(|a| a.state != "open")
                .take(20),
        );
        json!(shown)
    }
}
