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
        let now = bus::now();
        self.outbox
            .entry(tab.to_string())
            .or_default()
            .push_back(Outgoing {
                text: text.to_string(),
                until: now + SEND_WITHIN,
            });
        self.seen(tab);
        self.send_outbox();
        Ok(Value::Null)
    }

    /// What in the terminal stands in the way of a message that the user has to settle first.
    fn cannot_send(&self, tab: &str) -> Option<&'static str> {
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

    fn takes_message(&self, tab: &str) -> bool {
        let Some(term) = self.terms.get(tab) else {
            return false;
        };
        let now = bus::now();
        !self.comes_up(tab)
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
        let data = json!({"tab": tab, "text": text.join("\n\n")});
        for c in self.clients.values().filter(|c| !c.remote && c.greeted) {
            let _ = c
                .out
                .send(Frame::Json(json!({"event": "chat.unsent", "data": data})));
        }
    }

    fn transcript(&self, tab: &str) -> Option<PathBuf> {
        let agent = self.layout.tabs.get(tab)?.agent.as_ref()?;
        agent.transcript.as_ref().map(PathBuf::from)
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
                json!({"tab": tab, "items": items, "question": null, "busy": false, "asleep": true}),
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
        }))
    }

    /// Changes whenever `chat` would answer differently, without reading the transcript.
    pub(super) fn chat_stamp(&self, tab: &str) -> Option<String> {
        let size = |path: PathBuf| std::fs::metadata(path).map_or(0, |m| m.len());
        let Some(term) = self.terms.get(tab) else {
            return Some(format!("asleep {}", size(self.sleeping(tab)?)));
        };
        let content = match self.transcript(tab) {
            Some(path) => size(path).to_string(),
            None => term.screen.text(500),
        };
        let question = json!(crate::chat::question(&term.screen.rows_text()));
        let sending = self.sending(tab).len();
        Some(format!("{content}\n{question}\n{}\n{sending}", term.busy()))
    }

    /// Sends every client the conversation it reads once it has changed.
    pub(super) fn push_chats(&mut self) {
        let changed: Vec<(u64, String, String)> = self
            .clients
            .iter()
            .filter_map(|(id, c)| {
                let watched = c.chat.as_ref()?;
                let stamp = self.chat_stamp(&watched.tab)?;
                (stamp != watched.seen).then(|| (*id, watched.tab.clone(), stamp))
            })
            .collect();
        for (client, tab, stamp) in changed {
            let Some(chat) = self.chat(&tab) else {
                continue;
            };
            if let Some(c) = self.clients.get_mut(&client) {
                c.chat = Some(super::Watched { tab, seen: stamp });
                let _ = c
                    .out
                    .send(Frame::Json(json!({"event": "chat", "data": chat})));
            }
        }
    }
}
