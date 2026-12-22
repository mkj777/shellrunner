//! The connection to the keeper broke: the host connects again and takes its terminals back.

use super::*;

/// Seconds between two tries to reach the keeper.
const AGAIN: f64 = 5.0;

impl Core {
    /// Connects again once a terminal lost the keeper, after the output that already came.
    pub(super) fn watch_keeper(&mut self, now: f64) {
        let lost = |t: &Term| t.pty.as_ref().is_some_and(Pty::lost);
        if now < self.reconnect_at || !self.terms.values().any(lost) {
            return;
        }
        self.reconnect_at = now + AGAIN;
        let _ = self.tx.send(Msg::Run(Box::new(Core::reconnect)));
    }

    fn reconnect(&mut self) {
        let held = match crate::keeper::held() {
            Ok(held) => held,
            Err(e) => {
                self.keeper_error = Some(e);
                self.reconnect_at = bus::now() + AGAIN;
                return;
            }
        };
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
        for stray in held.keys().filter(|tab| !self.terms.contains_key(*tab)) {
            if let Ok(link) = crate::keeper::link() {
                let _ = link.request("kill", json!({"tab": stray}));
            }
        }
        self.sync_live();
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
