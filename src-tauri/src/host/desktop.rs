//! The Claude desktop app: connected by itself once the user agreed, with a state that says whether it works.

use serde_json::{json, Value};

use super::{Core, Msg};
use crate::bus;

impl Core {
    /// Whether the Claude desktop app may list approvals and pass on the user's yes: the user agreed
    /// in the consent and has not disconnected it.
    pub(super) fn chat_allowed(&self) -> bool {
        let d = &self.settings.desktop;
        self.settings.consented && d.confirmed && !d.disconnected
    }

    /// What the settings show about the app: whether it is found, and in which state its connection is.
    pub(super) fn desktop_report(&self) -> Value {
        let (found, added) = crate::install::desktop_status();
        let d = &self.settings.desktop;
        let problem = crate::install::desktop_problem();
        let (state, reason) = if !found {
            ("absent", None)
        } else if d.disconnected {
            ("disconnected", None)
        } else if !self.settings.consented && !added {
            ("off", Some("Set up shellrunner first.".to_string()))
        } else if problem.is_some() {
            ("failing", problem)
        } else if added && d.seen.is_some() {
            ("connected", None)
        } else {
            ("waiting", None)
        };
        json!({
            "found": found,
            "added": added,
            "state": state,
            "reason": reason,
            "confirmed": d.confirmed,
            "disconnected": d.disconnected,
            "switchGone": d.switch_gone,
        })
    }

    /// Writes the entry into the app's settings off the host's loop, unless the user disconnected it.
    pub(super) fn keep_desktop(&self) {
        if !self.settings.consented || self.settings.desktop.disconnected {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            if !crate::install::desktop_status().0 {
                return;
            }
            match crate::install::desktop_set(true) {
                Ok(true) => {
                    let _ = tx.send(Msg::Run(Box::new(|core| {
                        core.settings.desktop.seen = None;
                        core.save_settings();
                        core.state_dirty = true;
                    })));
                }
                Ok(false) => {}
                Err(e) => eprintln!("shellrunner: Claude desktop app: {e}"),
            }
        });
    }

    /// The helper of the desktop app says hello when the app loads it.
    pub(super) fn desktop_hello(&mut self, client: u64, claimed: &str) -> Result<Value, String> {
        if !self.is_desktop(client, claimed) {
            return Err("Only the Claude desktop app says this.".into());
        }
        self.settings.desktop.seen = Some(bus::now());
        self.save_settings();
        self.state_dirty = true;
        Ok(Value::Null)
    }

    /// Connect, disconnect, allow or note the told switch; answers with the state afterwards.
    pub(super) fn change_desktop(&mut self, client: u64, request: Value) {
        let method = request["method"].as_str().unwrap_or("").to_string();
        if !self.is_app(client) {
            let error = "Only shellrunner's own window and the user's phone do this.".to_string();
            return self.answer(client, request, Err(error));
        }
        let d = &mut self.settings.desktop;
        let work = match method.as_str() {
            "desktop.add" => {
                d.disconnected = false;
                d.confirmed = true;
                d.seen = None;
                Some(true)
            }
            "desktop.remove" => {
                d.disconnected = true;
                d.seen = None;
                Some(false)
            }
            "desktop.allow" => {
                d.confirmed = true;
                d.switch_gone = false;
                None
            }
            _ => {
                d.switch_gone = false;
                None
            }
        };
        self.save_settings();
        let Some(add) = work else {
            let report = self.desktop_report();
            return self.answer(client, request, Ok(report));
        };
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let done = crate::install::desktop_set(add);
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                let result = done.map(|_| core.desktop_report());
                core.answer(client, request, result);
            })));
        });
    }
}
