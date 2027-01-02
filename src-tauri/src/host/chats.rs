use std::path::PathBuf;

use serde_json::{json, Value};

use super::Core;
use crate::proto::Frame;

impl Core {
    fn transcript(&self, tab: &str) -> Option<PathBuf> {
        let agent = self.layout.tabs.get(tab)?.agent.as_ref()?;
        agent.transcript.as_ref().map(PathBuf::from)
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
            "question": crate::chat::question(&term.screen.screen_text()),
            "busy": term.busy(),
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
        let question = json!(crate::chat::question(&term.screen.screen_text()));
        Some(format!("{content}\n{question}\n{}", term.busy()))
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
