use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::levels;

/// The chef mode: one session of the user's choice may pass rights on, up to a ceiling.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Chef {
    pub on: bool,
    /// The terminal of the chosen session.
    pub tab: Option<String>,
    /// The GitHub accounts whose repositories are the user's own.
    pub owners: Vec<String>,
    pub own: u8,
    pub other: u8,
    /// Ceilings of single projects, by `owner/repo` or folder.
    pub projects: BTreeMap<String, u8>,
    /// What the user decides at every level.
    pub always: Vec<String>,
}

impl Default for Chef {
    fn default() -> Self {
        Chef {
            on: false,
            tab: None,
            owners: Vec::new(),
            own: levels::DELIVER,
            other: levels::BUILD,
            projects: BTreeMap::new(),
            always: levels::always().map(str::to_owned).collect(),
        }
    }
}

impl Chef {
    /// The highest level the chef may pass on in a project.
    pub fn ceiling(&self, project: &str) -> u8 {
        let named = |p: &&String| p.eq_ignore_ascii_case(project);
        if let Some(key) = self.projects.keys().find(named) {
            return self.projects[key].clamp(levels::READ, levels::ALL);
        }
        let owner = project
            .split_once('/')
            .filter(|(o, r)| !o.is_empty() && !o.contains(':') && !r.contains('/'))
            .map(|(o, _)| o);
        let own = owner.is_some_and(|o| self.owners.iter().any(|x| x.eq_ignore_ascii_case(o)));
        let level = if own { self.own } else { self.other };
        level.clamp(levels::READ, levels::ALL)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub account_names: BTreeMap<String, String>,
    pub hidden_accounts: Vec<String>,
    pub takes_over: BTreeMap<String, bool>,
    /// The account that is used last and keeps a reserve; empty for none.
    pub main_account: String,
    /// Percent of the main account's 5-hour and weekly limit that others may not use up.
    pub reserve: u8,
    pub start_dir: String,
    pub autostart: bool,
    pub consented: bool,
    pub allow_tools: bool,
    pub remote: bool,
    /// Windows: whether the coffee switch holds the computer awake.
    pub awake: bool,
    pub autosync: bool,
    /// Whether agents of other computers may write to and read the agents here.
    pub agents_from_others: bool,
    /// Empty for the system's name of this computer.
    pub computer_name: String,
    pub chef: Chef,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            account_names: BTreeMap::new(),
            hidden_accounts: Vec::new(),
            takes_over: BTreeMap::new(),
            main_account: String::new(),
            reserve: 25,
            start_dir: String::new(),
            autostart: true,
            consented: false,
            allow_tools: false,
            remote: false,
            awake: false,
            autosync: false,
            agents_from_others: true,
            computer_name: String::new(),
            chef: Chef::default(),
        }
    }
}

impl Settings {
    /// On for Claude accounts, off for Codex, unless the user said otherwise.
    pub fn takes_over(&self, id: &str) -> bool {
        self.takes_over
            .get(id)
            .copied()
            .unwrap_or(!id.starts_with(".codex"))
    }

    pub fn name_of(&self, id: &str) -> String {
        self.account_names
            .get(id)
            .cloned()
            .unwrap_or_else(|| crate::bus::account_name(Some(id)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ceiling_is_the_projects_then_the_own_repositories_then_the_rest() {
        let mut chef = Chef {
            owners: vec!["Me".into()],
            ..Chef::default()
        };
        assert!(!chef.on);
        assert_eq!(chef.ceiling("me/app"), levels::DELIVER);
        assert_eq!(chef.ceiling("else/app"), levels::BUILD);
        assert_eq!(chef.ceiling("C:/work/app"), levels::BUILD);
        assert_eq!(chef.ceiling("/home/me/app"), levels::BUILD);
        chef.projects.insert("me/app".into(), levels::PUBLISH);
        chef.projects.insert("else/app".into(), 99);
        assert_eq!(chef.ceiling("Me/App"), levels::PUBLISH);
        assert_eq!(chef.ceiling("else/app"), levels::ALL);
    }
}
