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
        self.pick(&account, now, !self.steered(tab))
            .is_none()
            .then_some(until)
    }

    /// Whether there is a prompt to send: text in Claude's input box, or keys typed into Codex.
    /// Claude's menus and dialogs have no input box, so their Enter is never held.
    fn prompt_waits(&self, tab: &str, pending: bool) -> bool {
        let Some(term) = self.terms.get(tab) else {
            return false;
        };
        let typed = pending || term.input.has_draft();
        let claude = self
            .layout
            .tabs
            .get(tab)
            .and_then(|t| t.agent.as_ref())
            .is_some_and(|a| a.kind == "claude");
        match term.screen.input_empty() {
            Some(empty) => typed || !empty,
            None => !claude && typed,
        }
    }

    /// Keeps back the Enter of a prompt; says whether it did. `pending` is text that was just written.
    pub(super) fn hold_enter(&mut self, tab: &str, now: f64, pending: bool) -> bool {
        if !self.prompt_waits(tab, pending) {
            return false;
        }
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
        if self.layout.tabs.get(tab).is_none_or(|t| t.agent.is_none()) {
            self.cancel_held(tab);
            return;
        }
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
        if !self.may_press(tab) {
            self.cancel_held(tab);
            self.notify(
                Some(tab),
                "Prompt not sent",
                "The agent shows a question now, so the held Enter was dropped.",
            );
            return;
        }
        self.send_held(tab, true);
    }

    /// Whether an Enter now still sends the prompt and cannot answer a question the agent put up since.
    fn may_press(&self, tab: &str) -> bool {
        let Some(term) = self.terms.get(tab) else {
            return false;
        };
        let claude = self
            .layout
            .tabs
            .get(tab)
            .and_then(|t| t.agent.as_ref())
            .is_some_and(|a| a.kind == "claude");
        term.status != "asking" && (!claude || term.screen.input_empty().is_some())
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
        term.said.keys("\r", bus::now());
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
