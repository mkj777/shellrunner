//! A prompt sent while the account is full waits for the reset.

use super::{agents, Core};
use crate::bus;

impl Core {
    /// Until when the agent in a terminal has no room and no other account may take over.
    pub(super) fn hold_until(&self, tab: &str, now: f64) -> Option<f64> {
        let t = self.layout.tabs.get(tab)?;
        let agent = t.agent.as_ref().filter(|a| a.kind != "opencode")?;
        let account = match (&agent.config_dir, t.account.as_str()) {
            (Some(dir), _) => agents::account_of(Some(dir)),
            (None, "") if agent.kind == "codex" => ".codex".into(),
            (None, "") => self.default_account(),
            (None, account) => account.to_string(),
        };
        let until = crate::limits::full_until(self.usage.by_account.get(&account)?, now)?;
        self.pick(&account, now).is_none().then_some(until)
    }

    /// Keeps back the Enter of a prompt; says whether it did.
    pub(super) fn hold_enter(&mut self, tab: &str, now: f64) -> bool {
        let Some(until) = self.hold_until(tab, now) else {
            return false;
        };
        if let Some(term) = self.terms.get_mut(tab) {
            term.held = Some(until);
            self.state_dirty = true;
        }
        true
    }

    /// Presses the held Enter once the limit is over, or keeps waiting while another one is not.
    pub(super) fn release_held(&mut self, tab: &str, now: f64) {
        let Some(until) = self.terms.get(tab).and_then(|t| t.held) else {
            return;
        };
        if now < until + crate::paths::hold_margin() {
            return;
        }
        if let Some(next) = self.hold_until(tab, now) {
            if let Some(term) = self.terms.get_mut(tab) {
                term.held = Some(next);
            }
            self.state_dirty = true;
            return;
        }
        self.send_held(tab, true);
    }

    /// Ends a hold, pressing the Enter unless the user took the prompt back.
    pub(super) fn send_held(&mut self, tab: &str, announce: bool) {
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        if term.held.take().is_none() {
            return;
        }
        self.state_dirty = true;
        if term.switching() {
            return;
        }
        term.input.typed("\r", bus::now());
        term.write("\r");
        if announce {
            self.notify(
                Some(tab),
                "Limit is over",
                "The prompt you held back was sent.",
            );
        }
    }

    pub(super) fn cancel_held(&mut self, tab: &str) {
        if let Some(term) = self.terms.get_mut(tab) {
            if term.held.take().is_some() {
                self.state_dirty = true;
            }
        }
    }
}
