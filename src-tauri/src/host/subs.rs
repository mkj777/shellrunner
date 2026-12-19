//! Agents that wait for others: a message wakes them when another agent finishes, asks or hits a limit.

use serde_json::{json, Value};
use std::time::Duration;

use super::Core;
use crate::bus::{self, Message};

/// Starts the message a subscription sends, so that the receiver knows what woke it.
pub(super) const NOTICE: &str = "Subscription: ";
const EVENTS: [&str; 4] = ["finished", "asking", "limit", "ended"];

pub(super) struct Sub {
    watcher: String,
    target: String,
    events: Vec<String>,
    repeat: bool,
}

impl Core {
    /// Lets `watcher` (a pane here, or `@computer/pane`) hear when the agent `target` here does something.
    pub(super) fn subscribe(
        &mut self,
        watcher: &str,
        target: &str,
        events: &Value,
        repeat: bool,
        cancel: bool,
    ) -> Result<Value, String> {
        if watcher == target {
            return Err("An agent cannot subscribe to itself.".into());
        }
        if !self.terms.contains_key(target) {
            return Err("No such agent here. See list_agents.".into());
        }
        self.subs
            .retain(|s| !(s.watcher == watcher && s.target == target));
        if cancel {
            return Ok(json!({"note": "Unsubscribed."}));
        }
        let wanted: Vec<String> = events
            .as_array()
            .map(|e| {
                e.iter()
                    .filter_map(|e| e.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(bad) = wanted.iter().find(|e| !EVENTS.contains(&e.as_str())) {
            return Err(format!(
                "Unknown event {bad:?}. Use finished, asking, limit or ended."
            ));
        }
        let events = if wanted.is_empty() {
            EVENTS.iter().map(|e| e.to_string()).collect()
        } else {
            wanted
        };
        self.subs.push(Sub {
            watcher: watcher.into(),
            target: target.into(),
            events: events.clone(),
            repeat,
        });
        Ok(json!({"events": events, "repeat": repeat,
            "note": "You get a message when it happens. Subscriptions end with the session host."}))
    }

    /// Tells the watchers of an agent what its new status means for them.
    pub(super) fn notify_subs(&mut self, tab: &str, before: &str, after: &str, asks: Option<&str>) {
        if self.subs.is_empty() {
            return;
        }
        let name = self
            .workspace_name_of(tab)
            .unwrap_or_else(|| "an agent".into());
        let mut happened: Vec<(&str, String)> = Vec::new();
        if after == "asking" && before != "asking" {
            let what = match asks {
                Some("permission") => "is stuck on a permission prompt",
                Some("question") => "has a question for the user",
                _ => "waits for the user",
            };
            happened.push(("asking", what.into()));
        }
        if after == "idle" && matches!(before, "working" | "asking") {
            if self.woken.remove(tab) {
                self.state_dirty = true;
            } else {
                happened.push(("finished", "finished its turn".into()));
            }
        }
        if after == "limit" && before != "limit" {
            happened.push(("limit", "hit its usage limit".into()));
        }
        if after == "ended" {
            happened.push(("ended", "ended".into()));
        }
        for (event, what) in happened {
            let text = format!(
                "{NOTICE}the agent {name:?} ({tab}) {what}. Read it with agent_details or read_agent_transcript."
            );
            let watchers: Vec<String> = self
                .subs
                .iter()
                .filter(|s| s.target == tab && s.events.iter().any(|e| e == event))
                .map(|s| s.watcher.clone())
                .collect();
            self.subs.retain(|s| {
                s.target != tab
                    || !s.events.iter().any(|e| e == event)
                    || s.repeat && event != "ended"
            });
            for watcher in watchers {
                self.wake(&watcher, tab, &name, &text);
            }
        }
        if after == "ended" {
            self.subs.retain(|s| s.target != tab);
        }
    }

    fn wake(&mut self, watcher: &str, from: &str, name: &str, text: &str) {
        let message = Message {
            from: from.into(),
            from_account: String::new(),
            from_folder: String::new(),
            text: text.into(),
            at: bus::now(),
            workspace: Some(name.into()),
            computer: None,
        };
        let Some(id) = watcher.strip_prefix('@') else {
            if self.bus.send(watcher, &message).is_ok() {
                self.woken.insert(watcher.into());
            }
            return;
        };
        let Some((peer, pane)) = id.split_once('/') else {
            return;
        };
        let Some((_, link)) = self.online_links().into_iter().find(|(p, _)| p == peer) else {
            return;
        };
        let answer = link.request("peer.deliver", json!({"pane": pane, "message": message}));
        self.runtime.spawn(async move {
            let _ = tokio::time::timeout(Duration::from_secs(5), answer).await;
        });
    }

    /// Notes that `watcher` here waits for `target` on another computer, or that it stopped.
    pub(super) fn watch_remote(&mut self, watcher: &str, target: &str, cancel: bool) {
        self.remote_subs
            .retain(|(w, t)| !(w == watcher && t == target));
        if !cancel {
            self.remote_subs.push((watcher.into(), target.into()));
        }
    }

    /// Forgets what an agent that ended or was closed watched.
    pub(super) fn drop_subs_of(&mut self, tab: &str) {
        self.subs.retain(|s| s.watcher != tab);
        self.remote_subs.retain(|(watcher, _)| watcher != tab);
        self.woken.remove(tab);
    }
}
