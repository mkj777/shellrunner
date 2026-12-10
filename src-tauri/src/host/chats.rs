use std::path::PathBuf;

use serde_json::{json, Value};

use super::Core;
use crate::proto::Frame;

impl Core {
    fn transcript(&self, tab: &str) -> Option<PathBuf> {
        let agent = self.layout.tabs.get(tab)?.agent.as_ref()?;
        agent.transcript.as_ref().map(PathBuf::from)
    }

    /// The conversation of an agent, or the text of a plain shell.
    pub(super) fn chat(&self, tab: &str) -> Option<Value> {
        let term = self.terms.get(tab)?;
        let items = match self.transcript(tab) {
            Some(path) => crate::chat::read(&path),
            None => vec![crate::chat::Item {
                role: "output",
                text: term.screen.text(500),
                detail: None,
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
        let term = self.terms.get(tab)?;
        let content = match self.transcript(tab) {
            Some(path) => std::fs::metadata(path)
                .map(|m| m.len())
                .unwrap_or(0)
                .to_string(),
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
