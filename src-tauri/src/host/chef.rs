//! The chef: the one session that may pass rights on to other agents, up to the user's ceiling.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

use super::{state_file, Core, Msg};
use crate::bus;
use crate::levels;
use crate::model::Grant;

const KEPT: usize = 500;
const USUAL: u8 = levels::DELIVER;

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

#[derive(Debug)]
pub(super) struct Passed {
    pub level: u8,
    pub note: Option<String>,
}

fn record_file() -> PathBuf {
    state_file("chef-record.json")
}

fn settings_file(tab: &str) -> PathBuf {
    state_file("levels").join(format!("{tab}.json"))
}

/// What a folder counts as: its GitHub repository, else the root of its project, else itself.
pub(super) fn project_of(folder: &str) -> String {
    match crate::repo::project(Path::new(folder)) {
        Some((_, Some(repo))) => repo,
        Some((root, None)) => root.to_string_lossy().replace('\\', "/"),
        None => folder.replace('\\', "/"),
    }
}

fn level_of(v: &Value) -> Result<u8, String> {
    v.as_u64()
        .filter(|n| (levels::READ.into()..=levels::ALL.into()).contains(n))
        .map(|n| n as u8)
        .ok_or_else(|| "A level is a number from 1 to 5".into())
}

/// The GitHub account that `gh` is signed in with; it answers with the name only.
fn github_account() -> Option<String> {
    let mut gh = std::process::Command::new("gh");
    gh.args(["config", "get", "user", "-h", "github.com"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        gh.creation_flags(0x0800_0000);
    }
    let out = gh.output().ok().filter(|o| o.status.success())?;
    let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!name.is_empty()).then_some(name)
}

impl Core {
    /// Whether the chef mode is on and its session is there.
    pub(super) fn chef(&self) -> Option<&str> {
        let chef = &self.settings.chef;
        let tab = chef.tab.as_deref().filter(|_| chef.on)?;
        let agent = self.layout.tabs.get(tab)?.agent.is_some();
        agent.then_some(tab)
    }

    /// The level that holds now for an agent the chef steers: with the mode off no more than building.
    pub(super) fn level_now(&self, grant: &Grant) -> u8 {
        let most = match self.settings.chef.on {
            true => self.settings.chef.ceiling(&grant.project),
            false => levels::BUILD,
        };
        grant.level.min(most).max(levels::READ)
    }

    /// What a new agent in `project` gets from the agent that starts it.
    pub(super) fn pass_on(
        &mut self,
        by: &str,
        asked: &Value,
        project: &str,
    ) -> Result<Option<Passed>, String> {
        let asked = match asked {
            Value::Null => None,
            level => Some(level_of(level)?),
        };
        if self.chef() == Some(by) {
            let ceiling = self.settings.chef.ceiling(project);
            let wanted = asked.unwrap_or(USUAL);
            let note = (asked.is_some() && wanted > ceiling).then(|| {
                format!(
                    "Level {wanted} is above the user's ceiling for {project}; the agent got level {ceiling} ({}). Only the user can raise it, in shellrunner's settings.",
                    levels::name(ceiling)
                )
            });
            return Ok(Some(Passed {
                level: wanted.min(ceiling),
                note,
            }));
        }
        if asked.is_some() {
            self.record(
                "rule",
                by,
                project,
                "Refused: only the chef may pass on a level",
            );
            return Err("Only the session the user chose as chef in shellrunner may pass on a level. Start the agent without one.".into());
        }
        let own = self.layout.tabs.get(by).and_then(|t| t.grant.as_ref());
        Ok(own.map(|grant| Passed {
            level: self.level_now(grant).min(levels::BUILD),
            note: None,
        }))
    }

    pub(super) fn steered(&self, tab: &str) -> bool {
        self.layout.tabs.get(tab).is_some_and(|t| t.grant.is_some())
    }

    /// The arguments that hold a Claude session to its level; none for one the chef does not steer.
    pub(super) fn level_args(&mut self, tab: &str) -> Result<Vec<String>, String> {
        let Some(grant) = self.layout.tabs.get(tab).and_then(|t| t.grant.clone()) else {
            return Ok(Vec::new());
        };
        let level = self.level_now(&grant);
        let settings = levels::settings(level, &grant.project, &self.settings.chef.always);
        let file = settings_file(tab);
        bus::write_json(&file, &settings)
            .map_err(|e| format!("The rules of its level could not be written: {e}"))?;
        self.runs_at(tab, level);
        Ok(vec![
            "--settings".into(),
            file.to_string_lossy().into_owned(),
        ])
    }

    /// The same for Codex, which takes its limits as arguments.
    pub(super) fn codex_level_args(&mut self, tab: &str) -> Vec<String> {
        let Some(grant) = self.layout.tabs.get(tab).and_then(|t| t.grant.clone()) else {
            return Vec::new();
        };
        let level = self.level_now(&grant);
        self.runs_at(tab, level);
        levels::codex_args(level).map(str::to_owned).to_vec()
    }

    fn runs_at(&mut self, tab: &str, level: u8) {
        if let Some(grant) = self.layout.tabs.get_mut(tab).and_then(|t| t.grant.as_mut()) {
            grant.running = level;
            self.changed();
        }
    }

    pub(super) fn forget_level(&mut self, tab: &str) {
        let _ = std::fs::remove_file(settings_file(tab));
        if let Some(t) = self.layout.tabs.get_mut(tab) {
            t.grant = None;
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
        state["recorded"] = json!(self.chef_record.last().map(|e| e.at));
        state
    }

    /// What the user changes in the window; agents and other devices cannot.
    pub(super) fn chef_request(&mut self, method: &str, p: &Value) -> Result<Value, String> {
        match method {
            "chef.set" => self.set_chef(p)?,
            "chef.project" => {
                let project = p["project"].as_str().unwrap_or("").trim().to_string();
                if project.is_empty() {
                    return Err("project is missing".into());
                }
                self.settings
                    .chef
                    .projects
                    .retain(|k, _| !k.eq_ignore_ascii_case(&project));
                let what = if p["level"].is_null() {
                    "Ceiling as for its kind again".to_string()
                } else {
                    let level = level_of(&p["level"])?;
                    self.settings.chef.projects.insert(project.clone(), level);
                    format!("Ceiling set to {} ({level})", levels::name(level))
                };
                self.save_settings();
                self.record("user", "", &project, &what);
            }
            "chef.revoke" | "chef.restart" => {
                let tab = p["tab"].as_str().unwrap_or("").to_string();
                let grant = self
                    .layout
                    .tabs
                    .get_mut(&tab)
                    .and_then(|t| t.grant.as_mut())
                    .ok_or("The chef does not steer this one")?;
                let project = grant.project.clone();
                if method == "chef.revoke" {
                    grant.level = grant.level.min(levels::BUILD);
                    self.changed();
                    self.record("user", &tab, &project, "Passed-on rights taken back");
                }
                self.restart_agent(&tab)?;
            }
            "chef.record" => return Ok(json!({"entries": self.chef_record})),
            _ => return Err(format!("Unknown method {method}")),
        }
        Ok(Value::Null)
    }

    fn set_chef(&mut self, p: &Value) -> Result<(), String> {
        let mut chef = self.settings.chef.clone();
        let mut said: Vec<(String, String)> = Vec::new();
        if let Some(tab) = p["tab"].as_str() {
            if !self.layout.tabs.get(tab).is_some_and(|t| t.agent.is_some()) {
                return Err("No agent runs there".into());
            }
            if chef.tab.as_deref() != Some(tab) {
                said.push((tab.into(), "Chosen as chef".into()));
            }
            chef.tab = Some(tab.into());
        }
        if let Some(on) = p["on"].as_bool() {
            if on != chef.on {
                let what = if on { "Chef mode on" } else { "Chef mode off" };
                said.push((String::new(), what.into()));
            }
            chef.on = on;
        }
        for (key, level, whose) in [
            ("own", &mut chef.own, "own repositories"),
            ("other", &mut chef.other, "everything else"),
        ] {
            if !p[key].is_null() {
                *level = level_of(&p[key])?;
                said.push((
                    String::new(),
                    format!(
                        "Ceiling for {whose} set to {} ({level})",
                        levels::name(*level)
                    ),
                ));
            }
        }
        if let Some(owners) = p["owners"].as_array() {
            chef.owners = owners
                .iter()
                .filter_map(Value::as_str)
                .map(|o| o.trim().trim_start_matches('@').to_string())
                .filter(|o| !o.is_empty())
                .collect();
            said.push((
                String::new(),
                format!("Own GitHub accounts: {}", chef.owners.join(", ")),
            ));
        }
        if let Some(always) = p["always"].as_array() {
            chef.always = levels::always()
                .filter(|id| always.iter().any(|a| a == id))
                .map(str::to_owned)
                .collect();
            said.push((
                String::new(),
                format!("Always asks me about: {}", chef.always.join(", ")),
            ));
        }
        let look_up = chef.on && chef.owners.is_empty() && p["owners"].is_null();
        self.settings.chef = chef;
        self.save_settings();
        self.sync_names();
        for (agent, what) in said {
            self.record("user", &agent, "", &what);
        }
        if look_up {
            let tx = self.tx.clone();
            self.runtime.spawn_blocking(move || {
                let Some(name) = github_account() else { return };
                let _ = tx.send(Msg::Run(Box::new(move |core| {
                    if core.settings.chef.owners.is_empty() {
                        core.settings.chef.owners = vec![name];
                        core.save_settings();
                    }
                })));
            });
        }
        Ok(())
    }
}
