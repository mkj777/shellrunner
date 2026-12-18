#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use std::time::Duration;

fn listed(h: &Host, from: &str, id: &str) -> Value {
    let out = h.tool(from, "list_agents", json!({}));
    let all: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    all["others"]
        .as_array()
        .and_then(|o| o.iter().find(|a| a["id"] == id))
        .cloned()
        .unwrap_or(Value::Null)
}

async fn until_listed(h: &Host, from: &str, id: &str, what: &str, ok: impl Fn(&Value) -> bool) {
    for _ in 0..60 {
        if ok(&listed(h, from, id)) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    panic!("{what}: {}", listed(h, from, id));
}

#[tokio::test]
async fn model_and_effort_are_listed_and_set_while_running() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, a) = workspace(&h, &mut c).await;
    type_line(&mut c, &a, "claude").await;
    expect_text(&mut c, &a, "FAKE CLAUDE READY").await;
    until(&mut c, "known", |s| s["tabs"][&a]["agent"] == "claude").await;

    let out = h.tool(&a, "start_agent", json!({"task": "x", "folder": h.work()}));
    let new: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    let id = new["id"].as_str().unwrap().to_string();
    until_listed(&h, &a, &id, "started", |l| {
        l["status"] == "idle" && l["model"] == "sonnet" && l["effort"] == "medium"
    })
    .await;
    assert!(listed(&h, &a, &id)["started_by"].is_string());
    until(&mut c, "marked as started by an agent", |s| {
        s["workspaces"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["startedBy"].is_string())
    })
    .await;

    until(&mut c, "the new agent", |s| {
        s["tabs"][&id]["agent"] == "claude"
    })
    .await;
    let out = h.tool(
        &a,
        "control_agent",
        json!({"agent": id, "action": "set", "model": "haiku", "effort": "low"}),
    );
    assert!(out.contains("Typed"), "{out}");
    expect_text(&mut c, &id, "GOT: /model haiku").await;
    expect_text(&mut c, &id, "GOT: /effort low").await;
    let l = listed(&h, &a, &id);
    assert_eq!(
        (&l["model"], &l["effort"]),
        (&json!("haiku"), &json!("low"))
    );

    for bad in [
        json!({"agent": id, "action": "set"}),
        json!({"agent": id, "action": "set", "model": "-x"}),
        json!({"agent": id, "action": "set", "effort": "turbo"}),
    ] {
        let out = h.tool(&a, "control_agent", bad);
        assert!(
            out.contains("Say a model") || out.contains("not a"),
            "{out}"
        );
    }
}

#[tokio::test]
async fn an_agent_is_closed_only_at_once_when_the_user_said_so() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, a) = workspace(&h, &mut c).await;
    type_line(&mut c, &a, "claude").await;
    expect_text(&mut c, &a, "FAKE CLAUDE READY").await;
    let (_, b) = workspace(&h, &mut c).await;
    type_line(&mut c, &b, "claude").await;
    expect_text(&mut c, &b, "FAKE CLAUDE READY").await;
    until(&mut c, "both known", |s| {
        s["tabs"][&a]["agent"] == "claude" && s["tabs"][&b]["agent"] == "claude"
    })
    .await;

    let asked = h.tool(&a, "control_agent", json!({"agent": b, "action": "close"}));
    assert!(asked.contains("asked"), "{asked}");
    let claimed = h.tool(
        &a,
        "control_agent",
        json!({"agent": b, "action": "close", "by_user": true, "caller": "p-someone"}),
    );
    assert!(
        claimed.contains("asked"),
        "a claim in the arguments is no permission: {claimed}"
    );
    until(&mut c, "the question", |s| s["tabs"].get(&b).is_some()).await;

    let out = h.tool(&a, "start_agent", json!({"task": "x", "folder": h.work()}));
    let own: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    let own = own["id"].as_str().unwrap().to_string();
    until(&mut c, "the sub-session", |s| {
        s["tabs"][&own]["agent"] == "claude"
    })
    .await;
    let closed = h.tool(
        &a,
        "control_agent",
        json!({"agent": own, "action": "close"}),
    );
    assert!(closed.contains("closed"), "{closed}");
    until(&mut c, "the tab is gone", |s| s["tabs"].get(&own).is_none()).await;
    assert!(c.request("state", json!({})).await.unwrap()["tabs"]
        .get(&b)
        .is_some());
}
