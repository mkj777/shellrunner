use serde_json::{json, Value};

use super::{state_file, Core};
use crate::bus;
use crate::companions::{Change, Companions, Identities, Identity};

pub(super) fn load() -> Companions {
    bus::read_json(&state_file("companions.json")).unwrap_or_default()
}

impl Core {
    /// Whether the user opened this session themselves; tasks, helpers and agents that another agent
    /// started have no companion.
    fn is_own_chat(&self, tab: &str) -> bool {
        let Some(t) = self.layout.tabs.get(tab) else {
            return false;
        };
        t.agent.is_some()
            && t.started_by.is_none()
            && self.task_tab(tab).is_none()
            && !self.bus.pane(tab).is_some_and(|p| p.helper)
    }

    /// The folder and name of the repository a terminal works in. Reads the disk.
    fn project_of(&self, tab: &str) -> Option<(String, String)> {
        let cwd = &self.layout.tabs.get(tab)?.cwd;
        crate::recent::look(cwd, &self.home, bus::now())
            .filter(|e| e.kind != "folder")
            .map(|e| (e.path, e.name))
    }

    /// Gives every chat of the user its companion and parts those whose chat is gone.
    pub(super) fn keep_companions(&mut self) {
        if !self.settings.chat_view {
            return;
        }
        let new: Vec<String> = self
            .layout
            .tabs
            .keys()
            .filter(|t| self.companions.of_tab(t).is_none() && self.is_own_chat(t))
            .cloned()
            .collect();
        let tabs = &self.layout.tabs;
        let mut changed = self
            .companions
            .part(|t| tabs.get(t).is_some_and(|t| t.agent.is_some()));
        for tab in new {
            let project = self.project_of(&tab);
            let project = project.as_ref().map(|(f, n)| (f.as_str(), n.as_str()));
            changed |= self.companions.meet(&tab, project, bus::now());
        }
        if changed {
            self.save_companions();
        }
    }

    pub(super) fn save_companions(&mut self) {
        let _ = bus::write_json(&state_file("companions.json"), &self.companions);
        self.tell_identities();
        self.state_dirty = true;
    }

    /// Writes down who each chat is, for the hooks and tools of its agent.
    pub(super) fn tell_identities(&self) {
        let known = self.companions.list.iter().filter_map(|c| {
            let identity = Identity {
                name: c.name.clone(),
                role: c.role.clone(),
                scope: c.scope.clone(),
                main: c.main,
            };
            Some((c.tab.clone()?, identity))
        });
        let on = self.settings.chat_view;
        let _ = self.bus.set_identities(&Identities {
            on,
            by_tab: known.filter(|_| on).collect(),
        });
    }

    pub(super) fn companions_state(&self) -> Value {
        match self.settings.chat_view {
            true => {
                let shown = self.companions.list.iter().map(|c| {
                    let mut shown = json!(c);
                    shown["repo"] = json!(c.project.as_deref().and_then(|p| self.repo_of(p)));
                    shown
                });
                json!(shown.collect::<Vec<Value>>())
            }
            false => json!([]),
        }
    }

    /// Notes that the user wrote to the chat in `tab`, so that it is the latest one.
    pub(super) fn companion_used(&mut self, tab: &str) {
        let now = bus::now();
        let mut list = self.companions.list.iter_mut();
        if let Some(c) = list.find(|c| c.tab.as_deref() == Some(tab)) {
            c.used = now;
            self.save_companions();
        }
    }

    /// The user chooses the figure, color and name of their main companion for the first time. Its
    /// session starts with the first message.
    pub(super) fn set_main(&mut self, p: &Value) -> Result<Value, String> {
        let chosen: Change = serde_json::from_value(p.clone()).map_err(|e| e.to_string())?;
        let now = self.companions.choose_main(&chosen, bus::now())?;
        self.save_companions();
        Ok(json!(now))
    }

    /// The user gives a companion another name, figure or area.
    pub(super) fn set_companion(&mut self, p: &Value) -> Result<Value, String> {
        let id = p["id"].as_str().ok_or("id is missing")?;
        let change: Change = serde_json::from_value(p.clone()).map_err(|e| e.to_string())?;
        let now = self.companions.change(id, &change)?;
        self.save_companions();
        Ok(json!(now))
    }

    /// A companion renames itself because the user told it to. The main one is renamed in the settings.
    pub(super) fn rename_companion(&mut self, client: u64, p: &Value) -> Result<Value, String> {
        let tab = &self.asks_for_itself(client, p["pane"].as_str().unwrap_or(""))?;
        let name = p["name"].as_str().unwrap_or("");
        let me = self
            .companions
            .of_tab(tab)
            .filter(|_| self.settings.chat_view)
            .ok_or("This session has no name to change")?;
        if me.main {
            return Err(format!(
                "You stay {} here. The user renames you in shellrunner's Settings under Main companion.",
                me.name
            ));
        }
        let id = me.id.clone();
        let change = Change {
            name: Some(name.into()),
            ..Default::default()
        };
        let now = self.companions.change(&id, &change)?;
        self.save_companions();
        Ok(json!({"name": now.name}))
    }
}
