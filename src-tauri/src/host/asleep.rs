//! Sessions that are not running: agents are resumed when somebody needs them, not at start.

use super::*;

/// Seconds an idle agent nobody looks at keeps its terminal before it goes to sleep.
const SLEEP_AFTER: f64 = 4.0 * 3600.0;
/// Seconds a message waits for a woken agent to come up.
const COMES_UP_WITHIN: f64 = 180.0;

/// Whether a terminal that is not held by the keeper sleeps instead of starting.
pub(super) fn sleeps_at_start(tab: &Tab, held: Option<bool>) -> bool {
    tab.kind == Kind::Term && tab.agent.is_some() && held != Some(true)
}

impl Core {
    /// What list_agents shows of a sleeping agent.
    fn sleeper_state(&self, tab: &str) -> Option<bus::PaneState> {
        let agent = self.layout.tabs.get(tab)?.agent.as_ref()?;
        let known = self.bus.pane(tab).unwrap_or_default();
        Some(bus::PaneState {
            pane: tab.to_string(),
            session_id: agent.session.clone(),
            cwd: agent.cwd.clone(),
            transcript: agent.transcript.clone(),
            account: agent.config_dir.clone(),
            kind: Some(agent.kind.clone()),
            status: "asleep".into(),
            note: None,
            at: bus::now(),
            pid: None,
            ..known
        })
    }

    pub(super) fn put_to_sleep(&mut self, tab: &str) {
        if let Some(state) = self.sleeper_state(tab) {
            let _ = self.bus.save_pane(&state);
            self.asleep.insert(tab.to_string());
        }
    }

    /// Whether text of the user stands in the terminal's input.
    pub(super) fn has_text(term: &Term) -> bool {
        term.input.holds_text(bus::now(), term.screen.input_empty())
    }

    /// Whether putting the terminal to sleep loses no input: no draft, queued prompt, handover
    /// or voice conversation.
    pub(super) fn may_sleep(term: &Term) -> bool {
        !Self::has_text(term)
            && term.input.waiting().is_none()
            && term.handover.is_none()
            && !term.voice.is_on()
    }

    /// Whether an agent can be put to sleep right now without losing anything.
    pub(super) fn is_resting(&self, tab: &str) -> bool {
        self.terms.get(tab).is_some_and(Self::may_sleep)
            && self.bus.pane(tab).is_some_and(|p| p.status == "idle")
            && !self.bus.has_messages(tab)
    }

    /// Puts a running agent to sleep now and frees its terminal. Windows that show the terminal
    /// stay attached: they keep a view of it as long as they are open and attach only once.
    pub(super) fn put_to_sleep_now(&mut self, tab: &str) {
        if !self.terms.contains_key(tab)
            || !self.layout.tabs.get(tab).is_some_and(|t| t.agent.is_some())
        {
            return;
        }
        let showing: Vec<u64> = self
            .clients
            .iter()
            .filter(|(_, c)| c.attached.contains(tab))
            .map(|(id, _)| *id)
            .collect();
        self.forget_term(tab);
        for id in showing {
            if let Some(c) = self.clients.get_mut(&id) {
                c.attached.insert(tab.to_string());
            }
        }
        self.put_to_sleep(tab);
        self.sync_live();
        self.state_dirty = true;
    }

    /// Resumes a sleeping agent; false when the tab was not asleep.
    pub(super) fn wake_sleeper(&mut self, tab: &str) -> bool {
        if !self.asleep.remove(tab) {
            return false;
        }
        let _ = self.bus.set_inbox_socket(tab, None);
        self.open_term(tab, true);
        self.show_anew(tab);
        self.sync_live();
        self.state_dirty = true;
        true
    }

    /// Sends the size and the screen of a terminal to all that show it.
    pub(super) fn show_anew(&self, tab: &str) {
        let Some(term) = self.terms.get(tab) else {
            return;
        };
        let (cols, rows) = term.screen.size();
        let data = term.screen.snapshot();
        for c in self.clients.values().filter(|c| c.attached.contains(tab)) {
            let _ = c.out.send(super::resized(tab, cols, rows));
            let _ = c.out.send(Frame::Output {
                tab: tab.to_string(),
                data: data.clone(),
            });
        }
    }

    /// Whether the agent of a woken terminal has reported in since it started.
    pub(super) fn is_up(&self, tab: &str) -> bool {
        self.bus
            .pane(tab)
            .is_some_and(|p| !matches!(p.status.as_str(), "ended" | "asleep" | "starting"))
    }

    /// Whether the agent of a terminal that started a moment ago has yet to report in. Until then
    /// its state may be that of the process before.
    pub(super) fn comes_up(&self, tab: &str) -> bool {
        let agent = self.layout.tabs.get(tab).is_some_and(|l| l.agent.is_some());
        let started = self
            .terms
            .get(tab)
            .is_some_and(|t| t.starting || agent && bus::now() - t.started < COMES_UP_WITHIN);
        started && !self.is_up(tab)
    }

    /// A message for a sleeping agent wakes it; it is handed over once the agent is up.
    pub(super) fn deliver_or_hold(&mut self, tab: &str, ev: Value) {
        let now = bus::now();
        if self.asleep.contains(tab) {
            self.wake_sleeper(tab);
        }
        if self.comes_up(tab) {
            self.held_events
                .push((tab.to_string(), ev, now + COMES_UP_WITHIN));
        } else if self.terms.contains_key(tab) {
            self.message(tab, &ev);
        }
    }

    pub(super) fn deliver_held(&mut self) {
        let now = bus::now();
        for (tab, ev, until) in std::mem::take(&mut self.held_events) {
            if !self.terms.contains_key(&tab) {
                if ev["kind"].as_str().unwrap_or("claude") != "claude"
                    && self.layout.tabs.contains_key(&tab)
                {
                    self.held_events.push((tab, ev, until));
                }
                continue;
            }
            let starting = self.terms.get(&tab).is_some_and(|t| t.starting);
            if self.is_up(&tab) || !starting && now >= until {
                self.message(&tab, &ev);
            } else {
                self.held_events.push((tab, ev, until));
            }
        }
    }

    /// Lets agents that have been idle for long and that nobody looks at go to sleep.
    pub(super) fn sleep_idle(&mut self, now: f64) {
        let watched: HashSet<&String> = self
            .clients
            .values()
            .flat_map(|c| c.attached.iter().chain(c.focus.iter()))
            .collect();
        let tired: Vec<String> = self
            .terms
            .iter()
            .filter(|(tab, t)| {
                let Some(pane) = self.bus.pane(tab) else {
                    return false;
                };
                self.layout
                    .tabs
                    .get(*tab)
                    .is_some_and(|l| l.agent.is_some())
                    && pane.status == "idle"
                    && now - pane.at > SLEEP_AFTER
                    && now - t.status_at > SLEEP_AFTER
                    && !watched.contains(tab)
                    && !self.holds_call(tab)
                    && Self::may_sleep(t)
                    && !self.bus.has_messages(tab)
                    && self.can_come_back(tab)
            })
            .map(|(tab, _)| tab.clone())
            .collect();
        for tab in tired {
            self.forget_term(&tab);
            self.put_to_sleep(&tab);
        }
        if !self.asleep.is_empty() {
            self.sync_live();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Agent;

    fn tab(agent: bool) -> Tab {
        Tab {
            kind: Kind::Term,
            agent: agent.then(|| Agent {
                kind: "claude".into(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn only_agents_that_are_not_running_sleep_at_start() {
        assert!(sleeps_at_start(&tab(true), None));
        assert!(sleeps_at_start(&tab(true), Some(false)));
        assert!(!sleeps_at_start(&tab(true), Some(true)));
        assert!(!sleeps_at_start(&tab(false), None));
    }
}
