use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub account_names: BTreeMap<String, String>,
    pub hidden_accounts: Vec<String>,
    pub takes_over: BTreeMap<String, bool>,
    pub start_dir: String,
    pub autostart: bool,
    pub consented: bool,
    pub allow_tools: bool,
    pub remote: bool,
    pub sync: bool,
    pub autosync: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            account_names: BTreeMap::new(),
            hidden_accounts: Vec::new(),
            takes_over: BTreeMap::new(),
            start_dir: String::new(),
            autostart: true,
            consented: false,
            allow_tools: false,
            remote: false,
            sync: false,
            autosync: false,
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
