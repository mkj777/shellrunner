use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Only read: the `chef` entry of earlier versions. Its chat switch turns into the desktop consent;
/// the rest is ignored and is gone with the next save.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Former {
    pub chat: bool,
}

/// The Claude desktop app: whether the user agreed, in the first-start consent, that it may pass on their yes, and whether they disconnected it for good.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Desktop {
    pub confirmed: bool,
    pub disconnected: bool,
    /// Set when the user is still to be told that the chat-session switch is gone.
    pub switch_gone: bool,
    /// When the host last saw the app's connection; cleared when the entry is written again.
    pub seen: Option<f64>,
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
    #[serde(skip_serializing)]
    pub chef: Former,
    pub desktop: Desktop,
    /// Whether Claude in a terminal that the user opens starts with the lean MCP config.
    pub lean_mcp: bool,
    /// Stdio servers that run once for all sessions.
    pub shared_mcp: Vec<String>,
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
            chef: Former::default(),
            desktop: Desktop::default(),
            lean_mcp: false,
            shared_mcp: Vec::new(),
        }
    }
}

impl Settings {
    /// The chat-session switch of earlier versions turns into the consent for the desktop app.
    pub fn migrated(mut self) -> Self {
        if self.chef.chat {
            self.chef.chat = false;
            self.desktop.confirmed = true;
            self.desktop.switch_gone = true;
        }
        self
    }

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
    fn the_old_chat_switch_becomes_the_consent_and_is_told_once() {
        let on: Settings = serde_json::from_str(r#"{"chef": {"chat": true}}"#).unwrap();
        let on = on.migrated();
        assert!(!on.chef.chat && on.desktop.confirmed && on.desktop.switch_gone);
        let off: Settings = serde_json::from_str(r#"{"consented": true}"#).unwrap();
        let off = off.migrated();
        assert!(!off.desktop.confirmed && !off.desktop.switch_gone);
    }

    #[test]
    fn a_former_chef_is_read_and_not_written_again() {
        let old = r#"{"chef": {"on": true, "tab": "p-1", "session": "s-1"}, "consented": true}"#;
        let read: Settings = serde_json::from_str(old).unwrap();
        let read = read.migrated();
        assert!(read.consented && !read.desktop.confirmed);
        let saved = serde_json::to_value(&read).unwrap();
        assert!(saved.get("chef").is_none());
    }
}
