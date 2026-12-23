//! The connection to the keeper broke or the keeper hangs: the host connects again and takes its terminals back.

use super::*;

/// Seconds between two tries to reach the keeper.
const AGAIN: f64 = 5.0;
/// Rounds of the host between two looks at whether the keeper still answers.
const LOOK: u64 = 20;

impl Core {
    /// The keeper cannot be used. One that hangs may still hold every terminal.
    pub(super) fn keeper_failed(&mut self, error: String) {
        let silent = error == crate::keeper::SILENT;
        if silent && !self.stuck {
            crate::log::note("waits for the terminal keeper");
        }
        self.stuck |= silent;
        self.keeper_error = Some(error);
        self.state_dirty = true;
    }

    /// Notices a keeper that hangs, and connects again once it answers or once a terminal lost it,
    /// after the output that already came.
    pub(super) fn watch_keeper(&mut self, now: f64) {
        if self.ticks.is_multiple_of(LOOK) && crate::keeper::watch() && !self.stuck {
            self.keeper_failed(crate::keeper::SILENT.into());
        }
        let lost = |t: &Term| t.pty.as_ref().is_some_and(Pty::lost);
        let back = self.stuck && !crate::keeper::is_silent();
        if now < self.reconnect_at || !back && !self.terms.values().any(lost) {
            return;
        }
        self.reconnect_at = now + AGAIN;
        let _ = self.tx.send(Msg::Run(Box::new(Core::reconnect)));
    }

    /// What goes on while the keeper hangs. Agents and tasks wait, as nobody knows how they are.
    pub(super) fn tick_stuck(&mut self) {
        self.tell_changes();
    }

    /// Opens every terminal of the layout that neither runs here nor sleeps, and ends what the
    /// keeper holds without a tab. Stops where the keeper stops to answer.
    pub(super) fn open_missing(&mut self) {
        let missing = self.layout.tabs.iter().filter(|(id, t)| {
            t.kind == Kind::Term && !self.terms.contains_key(*id) && !self.asleep.contains(*id)
        });
        let missing: Vec<(String, Tab)> = missing.map(|(id, t)| (id.clone(), t.clone())).collect();
        for (id, tab) in missing {
            if self.stuck {
                return;
            }
            if asleep::sleeps_at_start(&tab, self.held.get(&id).copied()) {
                self.put_to_sleep(&id);
            } else {
                self.open_term(&id, tab.agent.is_some());
                self.show_anew(&id);
            }
        }
        if self.stuck {
            return;
        }
        for (stray, _) in std::mem::take(&mut self.held) {
            if let Ok(link) = crate::keeper::link() {
                let _ = link.request("kill", json!({"tab": stray}));
            }
        }
        self.sync_live();
    }

    fn reconnect(&mut self) {
        let held = match crate::keeper::held() {
            Ok(held) => held,
            Err(e) => {
                self.keeper_failed(e);
                self.reconnect_at = bus::now() + AGAIN;
                return;
            }
        };
        if self.stuck {
            crate::log::note("the terminal keeper answers again");
        }
        self.stuck = false;
        self.keeper_error = None;
        let lost = self.terms.iter();
        let lost: Vec<String> = lost
            .filter(|(_, t)| t.pty.as_ref().is_some_and(Pty::lost))
            .map(|(tab, _)| tab.clone())
            .collect();
        for tab in &lost {
            if held.contains_key(tab) {
                self.take_back(tab);
            } else {
                self.start_again(tab);
            }
        }
        let new = |tab: &String| !self.terms.contains_key(tab);
        self.held = held.into_iter().filter(|(tab, _)| new(tab)).collect();
        self.open_missing();
        self.state_dirty = true;
    }

    /// Goes on with a terminal the keeper still holds, with the output that came meanwhile.
    fn take_back(&mut self, tab: &str) {
        let Ok((pty, held)) = Pty::adopt(tab, self.listener(tab)) else {
            return;
        };
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        let (cols, rows) = term.screen.size();
        if (cols, rows) != (held.cols, held.rows) {
            pty.resize(cols, rows);
        }
        term.pty = Some(pty);
        match handoff::after(&term.tail, &held.replay) {
            Some([]) => {}
            Some(missed) => self.output(tab, missed),
            None => {
                term.screen = Screen::local(cols, rows);
                let signals = term.screen.feed(&held.replay);
                term.screen.take_replies();
                term.tail.clear();
                handoff::remember(&mut term.tail, &held.replay);
                let full_screen = term.screen.alternate();
                self.replayed(tab, signals);
                self.show_anew(tab);
                if full_screen {
                    self.nudge(tab, cols, rows);
                }
            }
        }
        if !held.alive {
            self.exited(tab, held.code);
        }
    }

    /// The keeper ended and the shell with it: as after a start of the computer, an agent sleeps
    /// until somebody needs it and any other terminal gets a new shell.
    fn start_again(&mut self, tab: &str) {
        let agent = self.layout.tabs.get(tab).is_some_and(|t| t.agent.is_some());
        if agent {
            self.put_to_sleep_now(tab);
            if self.watched(tab) {
                self.wake_sleeper(tab);
            }
        } else {
            self.open_term(tab, false);
            self.show_anew(tab);
        }
    }
}
