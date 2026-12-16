#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use std::time::Duration;

async fn claude_agent() -> (Host, shellrunner_lib::proto::Client, String) {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, tab) = workspace(&h, &mut c).await;
    type_line(&mut c, &tab, "claude").await;
    expect_text(&mut c, &tab, "FAKE CLAUDE READY").await;
    until(&mut c, "agent known", |s| {
        s["tabs"][&tab]["agent"] == "claude"
    })
    .await;
    (h, c, tab)
}

fn listed(h: &Host, tab: &str) -> Value {
    let answers = h.desktop(&[json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "list_agents", "arguments": {}}})]);
    let text = answers[0]["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or("{}");
    let all: Value = serde_json::from_str(text).unwrap_or_default();
    all["others"]
        .as_array()
        .and_then(|o| o.iter().find(|a| a["id"] == tab))
        .cloned()
        .unwrap_or_default()
}

async fn agent_is(h: &Host, tab: &str, what: &str, check: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..100 {
        let a = listed(h, tab);
        if check(&a) {
            return a;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    panic!("never: {what}\n{:#}", listed(h, tab));
}

#[tokio::test]
async fn a_permission_prompt_and_a_question_are_told_apart_and_end_with_the_answer() {
    let (h, mut c, tab) = claude_agent().await;
    type_line(&mut c, &tab, "permission").await;
    let a = agent_is(&h, &tab, "asks permission", |a| {
        a["waiting_for"] == "permission"
    })
    .await;
    assert_eq!(a["status"], "asking");
    assert!(a["for_seconds"].is_u64());

    c.request(
        "term.input",
        json!({"tab": tab, "data": "\r", "user": true}),
    )
    .await
    .unwrap();
    let a = agent_is(&h, &tab, "works on", |a| a["status"] == "working").await;
    assert!(a["waiting_for"].is_null());

    type_line(&mut c, &tab, "question").await;
    agent_is(&h, &tab, "asks a question", |a| {
        a["waiting_for"] == "question"
    })
    .await;
}

#[tokio::test]
async fn an_idle_notice_is_not_a_question() {
    let (h, mut c, tab) = claude_agent().await;
    type_line(&mut c, &tab, "idleprompt").await;
    expect_text(&mut c, &tab, "IDLE NOTIFIED").await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let a = listed(&h, &tab);
    assert_eq!(a["status"], "idle");
    assert!(a["waiting_for"].is_null());
}

#[tokio::test]
async fn the_last_prompt_is_what_the_user_wrote_not_what_an_agent_put_there() {
    let (h, mut c, tab) = claude_agent().await;
    type_line(&mut c, &tab, "write the tests").await;
    agent_is(&h, &tab, "the prompt", |a| {
        a["last_prompt"] == "write the tests"
    })
    .await;
    type_line(
        &mut c,
        &tab,
        "[shellrunner] New message from another agent.",
    )
    .await;
    expect_text(&mut c, &tab, "GOT: [shellrunner]").await;
    type_line(&mut c, &tab, "<task-notification> done").await;
    expect_text(&mut c, &tab, "GOT: <task-notification>").await;
    let a = listed(&h, &tab);
    assert_eq!(a["last_prompt"], "write the tests");
}
