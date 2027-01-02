#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::time::Duration;

/// A host in the chat view with one account of a stand-in for Claude.
async fn in_chats() -> (Host, Client) {
    let (h, mut c, _) = host().await;
    c.request("settings.set", json!({"chatView": true}))
        .await
        .unwrap();
    (h, c)
}

fn companion(s: &Value, id: &str) -> Value {
    let mut all = s["companions"].as_array().unwrap().iter();
    all.find(|c| c["id"] == id).cloned().unwrap_or_default()
}

#[tokio::test]
async fn the_main_companion_hands_work_out_and_its_session_can_end() {
    let (h, mut c) = in_chats().await;
    let chosen = json!({"name": "Kora", "shape": "dome", "color": "#e8c26a"});
    let early = json!({"main": true, "text": "Hello"});
    assert!(c.request("chat.start", early.clone()).await.is_err());
    let main = c.request("companion.main", chosen.clone()).await.unwrap();
    assert!(main["main"] == true && main["tab"].is_null());
    assert!(c.request("companion.main", chosen).await.is_err());

    let begun = c.request("chat.start", early.clone()).await.unwrap();
    let tab = begun["tab"].as_str().unwrap().to_string();
    assert_eq!(begun["companion"], "main");
    let again = c.request("chat.start", early).await.unwrap();
    assert_eq!(again["tab"], tab.as_str(), "it has only one session");
    idle(&mut c, &tab).await;
    let who = context_with(&h, &["Your name is Kora", "start_task"]).await;
    assert!(who.contains("Your name is Kora") && !who.contains("rename_self"));

    let task = json!({"title": "Compare the offers", "task": "Say which is best."});
    let said = h.tool(&tab, "start_task", task);
    assert!(said.contains("starting outside of your projects"), "{said}");
    let work = c.request("work.get", json!({})).await.unwrap();
    let t = &work["tasks"][0];
    assert!(t["main"] == true && t["repository"] == "" && t["branch"].is_null());
    let folder = std::path::PathBuf::from(t["folder"].as_str().unwrap());
    assert!(folder.is_dir() && folder.parent().unwrap().ends_with("chats"));
    let started = |c: &Value| c.to_string().contains("New task from Kora.");
    assert!(eventually(|| h.claude_calls().iter().any(started)).await);

    let closed = json!({"tab": tab, "force": true});
    c.request("tab.close", closed).await.unwrap();
    let s = until(&mut c, "the end of its session", |s| {
        companion(s, "main")["tab"].is_null()
    })
    .await;
    assert_eq!(companion(&s, "main")["name"], "Kora");
}

/// Writes into a chat and tells whether the client gets to hear of its conversation in time.
async fn said_in(c: &mut Client, tab: &str, time: Duration) -> bool {
    idle(c, tab).await;
    c.events.clear();
    let message = json!({"tab": tab, "text": "work a little"});
    c.request("chat.send", message).await.unwrap();
    let told = |e: &Value| e["event"] == "chat" && e["data"]["tab"] == tab;
    c.wait(time, |c| c.events.iter().any(told)).await
}

#[tokio::test]
async fn a_client_follows_one_conversation_beside_another() {
    let (h, mut c) = in_chats().await;
    let folder = h.work().join("app").to_string_lossy().into_owned();
    let mut tabs = Vec::new();
    for start in [json!({"folder": folder}), json!({})] {
        let begun = c.request("chat.start", start).await.unwrap();
        tabs.push(begun["tab"].as_str().unwrap().to_string());
        idle(&mut c, &tabs[tabs.len() - 1]).await;
    }
    for (tab, beside) in [(&tabs[0], false), (&tabs[1], true)] {
        let read = json!({"tab": tab, "quiet": true, "beside": beside});
        c.request("chat.get", read).await.unwrap();
    }
    for tab in [&tabs[0], &tabs[1]] {
        assert!(said_in(&mut c, tab, PATIENCE).await, "{tab} was not sent");
    }
    c.request("chat.leave", json!({"beside": true}))
        .await
        .unwrap();
    let left = said_in(&mut c, &tabs[1], Duration::from_secs(2));
    assert!(!left.await, "it was followed on");
    assert!(said_in(&mut c, &tabs[0], PATIENCE).await);
    let s = state(&mut c).await;
    let list = s["companions"].as_array().unwrap();
    let projects: Vec<bool> = list.iter().map(|c| c["project"].is_string()).collect();
    assert_eq!(projects, [true, false]);
}
