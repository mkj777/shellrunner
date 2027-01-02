use std::path::PathBuf;

use serde_json::{json, Value};

use super::Core;
use crate::bus;
use crate::proto::Frame;

/// How long a message from a chat waits for an agent that comes up or switches accounts.
const SEND_WITHIN: f64 = 90.0;

/// A message from a chat whose agent cannot take it yet.
pub(super) struct Outgoing {
    text: String,
    until: f64,
}

/// What a terminal is sent for a message: new lines as Shift+Enter, no other control characters.
fn typed(text: &str) -> String {
    let lines = text.replace("\r\n", "\n").replace('\r', "\n");
    lines
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect::<String>()
        .replace('\n', "\x1b\r")
}

impl Core {
    /// Sends a message of the user to the agent of a chat. A sleeping agent is woken, and one that
    /// is not ready yet gets it once it is. Text that stands unsent in the terminal is never sent
    /// along or overwritten.
    pub(super) fn chat_send(&mut self, tab: &str, text: &str) -> Result<Value, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("The message is empty".into());
        }
        if !self.layout.tabs.get(tab).is_some_and(|t| t.agent.is_some()) {
            return Err("No agent runs in this chat".into());
        }
        self.wake_sleeper(tab);
        if let Some(why) = self.cannot_send(tab) {
            return Err(why.into());
        }
        self.hold_message(tab, text);
        self.companion_used(tab);
        self.seen(tab);
        self.send_outbox();
        Ok(Value::Null)
    }

    /// Keeps a message until the agent of the chat can take it.
    pub(super) fn hold_message(&mut self, tab: &str, text: &str) {
        let held = Outgoing {
            text: text.to_string(),
            until: bus::now() + SEND_WITHIN,
        };
        self.outbox
            .entry(tab.to_string())
            .or_default()
            .push_back(held);
    }

    /// What in the terminal stands in the way of a message that the user has to settle first.
    pub(super) fn cannot_send(&self, tab: &str) -> Option<&'static str> {
        let term = self.terms.get(tab)?;
        if self.comes_up(tab) || term.switching() || self.outbox.contains_key(tab) {
            return None;
        }
        let asks =
            self.holds_a_prompt(tab) || self.bus.pane(tab).is_some_and(|p| p.status == "asking");
        if asks || crate::chat::question(&term.screen.rows_text()).is_some() {
            return Some("Answer the open question first");
        }
        let empty = term.screen.input_empty();
        (term.input.holds_text(bus::now(), empty)).then_some(
            "There is unsent text in the terminal of this chat. Send or clear it there first",
        )
    }

    /// Types the next message of each chat whose agent is ready for it.
    pub(super) fn send_outbox(&mut self) {
        let now = bus::now();
        let tabs: Vec<String> = self.outbox.keys().cloned().collect();
        for tab in tabs {
            let late = self.outbox[&tab].front().is_some_and(|m| now > m.until);
            if late || !self.terms.contains_key(&tab) {
                self.give_back(&tab);
                continue;
            }
            if !self.takes_message(&tab) {
                continue;
            }
            let Some(queue) = self.outbox.get_mut(&tab) else {
                continue;
            };
            let next = queue.pop_front();
            if queue.is_empty() {
                self.outbox.remove(&tab);
            }
            if let Some(next) = next {
                self.type_message(&tab, &next.text, now);
            }
        }
    }

    pub(super) fn takes_message(&self, tab: &str) -> bool {
        let Some(term) = self.terms.get(tab) else {
            return false;
        };
        let now = bus::now();
        let agent = self.layout.tabs.get(tab).and_then(|t| t.agent.as_ref());
        // Only an input that shows can take a message from a program without hooks.
        let reads =
            agent.is_some_and(|a| a.kind == "claude" || term.screen.input_empty().is_some());
        reads
            && !self.comes_up(tab)
            && !self.restarts.contains(tab)
            && !self.mode_wishes.contains_key(tab)
            && term.typed.is_empty()
            && !term.voice.is_typing()
            && !term.switching()
            && term.enters.is_empty()
            && crate::chat::question(&term.screen.rows_text()).is_none()
            && !term.input.holds_text(now, term.screen.input_empty())
    }

    fn type_message(&mut self, tab: &str, text: &str, now: f64) {
        let mut text = text.to_string();
        let mut pane = self.bus.pane(tab).unwrap_or_default();
        let claude = pane.kind.as_deref().unwrap_or("claude") == "claude";
        // Claude Code hears who it is from its hooks; the others read it below the message.
        let who = self.bus.identities().by_tab.get(tab).map(|i| i.say());
        if !claude && who.is_some() && pane.identity != who {
            text.push_str(&format!("\n\n{}", who.as_deref().unwrap_or("")));
            pane.identity = who;
            let _ = self.bus.save_pane(&pane);
        }
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        term.write(&typed(&text));
        term.input.typed("\r", now);
        let wait = if claude {
            0.3
        } else {
            crate::input::CODEX_ENTER_AFTER
        };
        term.enters.push(now + wait);
        self.answered(tab);
        self.worked(tab, now);
    }

    /// Returns messages that could not be sent to the window, which puts them back into the chat.
    fn give_back(&mut self, tab: &str) {
        let Some(queue) = self.outbox.remove(tab) else {
            return;
        };
        let text: Vec<String> = queue.into_iter().map(|m| m.text).collect();
        let ended = !self.layout.tabs.contains_key(tab);
        let data = json!({"tab": tab, "text": text.join("\n\n"), "ended": ended});
        for c in self.clients.values().filter(|c| !c.remote && c.greeted) {
            let _ = c
                .out
                .send(Frame::Json(json!({"event": "chat.unsent", "data": data})));
        }
    }

    fn transcript(&self, tab: &str) -> Option<PathBuf> {
        let agent = self.layout.tabs.get(tab)?.agent.as_ref()?;
        // A session that was just cleared has no file yet; the layout keeps the one before it.
        let began = self.bus.pane(tab).is_some_and(|p| {
            p.session_id.is_some()
                && p.session_id != agent.session
                && p.transcript
                    .is_some_and(|t| !std::path::Path::new(&t).is_file())
        });
        let path = agent.transcript.as_ref().filter(|_| !began)?;
        Some(PathBuf::from(path))
    }

    fn sending(&self, tab: &str) -> Vec<&str> {
        let queue = self.outbox.get(tab).into_iter().flatten();
        queue.map(|m| m.text.as_str()).collect()
    }

    fn sleeping(&self, tab: &str) -> Option<PathBuf> {
        self.asleep.contains(tab).then(|| self.transcript(tab))?
    }

    /// The conversation of an agent, or the text of a plain shell. An agent that sleeps is read
    /// from its session file and goes on sleeping.
    pub(super) fn chat(&self, tab: &str) -> Option<Value> {
        let Some(term) = self.terms.get(tab) else {
            let items = crate::chat::read(&self.sleeping(tab)?);
            return Some(
                json!({"tab": tab, "items": items, "question": null, "busy": false, "asleep": true, "runs": self.chat_runs(tab), "branch": self.branch_of(tab)}),
            );
        };
        let items = match self.transcript(tab) {
            Some(path) => crate::chat::read(&path),
            None => vec![crate::chat::Item {
                role: "output",
                text: term.screen.text(500),
                ..Default::default()
            }],
        };
        Some(json!({
            "tab": tab,
            "items": items,
            "question": crate::chat::question(&term.screen.rows_text()),
            "busy": term.busy(),
            "sending": self.sending(tab),
            "runs": self.chat_runs(tab),
            "branch": self.branch_of(tab),
            "hangs": self.bus.pane(tab).and_then(|p| p.hangs),
        }))
    }

    /// Changes whenever `chat` would answer differently, without reading the transcript.
    pub(super) fn chat_stamp(&self, tab: &str) -> Option<String> {
        let size = |path: PathBuf| std::fs::metadata(path).map_or(0, |m| m.len());
        let Some(term) = self.terms.get(tab) else {
            return Some(format!(
                "asleep {} {}",
                size(self.sleeping(tab)?),
                self.choices(tab)
            ));
        };
        let content = match self.transcript(tab) {
            Some(path) => size(path).to_string(),
            None => term.screen.text(500),
        };
        let question = json!(crate::chat::question(&term.screen.rows_text()));
        let sending = self.sending(tab).len();
        let (busy, choices) = (term.busy(), self.choices(tab));
        let mode = crate::runs::shown_mode(&term.screen.rows_text());
        Some(format!(
            "{content}\n{question}\n{busy}\n{sending}\n{choices}\n{mode:?}"
        ))
    }

    fn branch_of(&self, tab: &str) -> Option<String> {
        let (root, _) = crate::repo::project(self.layout.tabs.get(tab)?.cwd.as_ref())?;
        crate::repo::checked_out(&root)?
    }

    /// Changes with what the chat was set to.
    fn choices(&self, tab: &str) -> String {
        let pane = self.bus.pane(tab).unwrap_or_default();
        let waits = self.restarts.contains(tab) || self.mode_wishes.contains_key(tab);
        let (mode, held) = (pane.mode.map(|m| m.id), pane.chosen_waits);
        format!(
            "{:?} {:?} {mode:?} {waits} {held} {:?}",
            pane.model, pane.effort, pane.hangs
        )
    }

    /// Sends the windows what the model of their chat is writing. Only Claude Code tells it; the
    /// sessions write it down only while a chat asks for it.
    pub(super) fn push_live(&mut self) {
        let wanted: std::collections::HashSet<String> = self
            .clients
            .values()
            .flat_map(|c| &c.chats)
            .filter(|w| w.live && self.chat_kind(&w.tab).as_deref() == Some("claude"))
            .map(|w| w.tab.clone())
            .collect();
        let over: Vec<String> = self
            .writing
            .keys()
            .filter(|t| !wanted.contains(*t))
            .cloned()
            .collect();
        for tab in over {
            self.writing.remove(&tab);
            let _ = self.bus.follow_writing(&tab, false);
        }
        for tab in wanted {
            if !self.writing.contains_key(&tab) {
                let _ = self.bus.follow_writing(&tab, true);
                self.writing.insert(tab.clone(), None);
            }
            let path = self.bus.writing_path(&tab);
            let at = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if at.is_none() || self.writing.get(&tab) == Some(&at) {
                continue;
            }
            // The file is read while it is written at times; the next look gets all of it.
            let Some(texts) = bus::read_json::<Vec<String>>(&path) else {
                continue;
            };
            self.writing.insert(tab.clone(), at);
            let frame = json!({"event": "chat.live", "data": {"tab": tab, "texts": texts}});
            let reads = |c: &&super::Client| c.chats.iter().any(|w| w.live && w.tab == tab);
            for c in self.clients.values().filter(reads) {
                let _ = c.out.send(Frame::Json(frame.clone()));
            }
        }
    }

    /// Sends every client the conversation it reads once it has changed.
    pub(super) fn push_chats(&mut self) {
        let watched = self.clients.iter();
        let watched = watched.flat_map(|(id, c)| c.chats.iter().map(move |w| (*id, w)));
        let changed: Vec<(u64, String, String)> = watched
            .filter_map(|(id, w)| {
                let stamp = self.chat_stamp(&w.tab)?;
                (stamp != w.seen).then(|| (id, w.tab.clone(), stamp))
            })
            .collect();
        for (client, tab, stamp) in changed {
            let Some(chat) = self.chat(&tab) else {
                continue;
            };
            if let Some(c) = self.clients.get_mut(&client) {
                for w in c.chats.iter_mut().filter(|w| w.tab == tab) {
                    w.seen = stamp.clone();
                }
                let _ = c
                    .out
                    .send(Frame::Json(json!({"event": "chat", "data": chat})));
            }
        }
    }
}
