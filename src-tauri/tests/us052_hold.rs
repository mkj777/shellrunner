#![cfg(windows)]

mod common;

use common::*;
use serde_json::json;
use std::time::Duration;

fn full_until(h: &Host, account: &str, seconds: u64) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    std::fs::write(
        h.home().join(account).join("shellrunner-limits.json"),
        json!({"at": now, "rate_limits": {
            "five_hour": {"used_percentage": 100, "resets_at": now + seconds},
            "seven_day": {"used_percentage": 20, "resets_at": now + 86_400}}})
        .to_string(),
    )
    .unwrap();
}

fn single_account(seconds: u64) -> Host {
    let h = Host::dirs()
        .env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage")
        .env("SHELLRUNNER_HOLD_MARGIN", "1");
    h.claude_account(".claude");
    h.fake_claude();
    full_until(&h, ".claude", seconds);
    h
}

async fn full_claude(h: &Host, c: &mut shellrunner_lib::proto::Client) -> String {
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, tab) = workspace(h, c).await;
    type_line(c, &tab, "claude").await;
    expect_text(c, &tab, "FAKE CLAUDE READY").await;
    until(c, "agent known", |s| s["tabs"][&tab]["agent"] == "claude").await;
    until(c, "the full limit", |s| {
        s["usage"][".claude"]["fiveHour"]["utilization"] == 100.0
    })
    .await;
    tab
}

#[tokio::test]
async fn a_prompt_sent_while_the_only_account_is_full_waits_for_the_reset() {
    let mut h = single_account(20);
    h.run();
    let mut c = h.connect().await;
    let tab = full_claude(&h, &mut c).await;
    type_line(&mut c, &tab, "hello").await;
    until(&mut c, "held", |s| s["tabs"][&tab]["held"].is_number()).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!text(&mut c, &tab).await.contains("GOT: hello"));
    expect_text(&mut c, &tab, "GOT: hello").await;
    until(&mut c, "no longer held", |s| {
        s["tabs"][&tab]["held"].is_null()
    })
    .await;
}

#[tokio::test]
async fn a_held_prompt_is_sent_on_request_or_taken_back() {
    let mut h = single_account(3600);
    h.run();
    let mut c = h.connect().await;
    let tab = full_claude(&h, &mut c).await;
    type_line(&mut c, &tab, "hello").await;
    until(&mut c, "held", |s| s["tabs"][&tab]["held"].is_number()).await;

    c.request("term.hold", json!({"tab": tab})).await.unwrap();
    until(&mut c, "taken back", |s| s["tabs"][&tab]["held"].is_null()).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(!text(&mut c, &tab).await.contains("GOT: hello"));

    c.request(
        "term.input",
        json!({"tab": tab, "data": "\r", "user": true}),
    )
    .await
    .unwrap();
    until(&mut c, "held again", |s| {
        s["tabs"][&tab]["held"].is_number()
    })
    .await;
    c.request("term.hold", json!({"tab": tab})).await.unwrap();
    type_line(&mut c, &tab, "again").await;
    until(&mut c, "held a third time", |s| {
        s["tabs"][&tab]["held"].is_number()
    })
    .await;
    c.request("term.hold", json!({"tab": tab, "send": true}))
        .await
        .unwrap();
    expect_text(&mut c, &tab, "GOT: helloagain").await;
    until(&mut c, "sent", |s| s["tabs"][&tab]["held"].is_null()).await;

    type_line(&mut c, &tab, "last").await;
    until(&mut c, "held a fourth time", |s| {
        s["tabs"][&tab]["held"].is_number()
    })
    .await;
    c.request(
        "term.input",
        json!({"tab": tab, "data": "\u{3}", "user": true}),
    )
    .await
    .unwrap();
    until(&mut c, "cleared by ctrl+c", |s| {
        s["tabs"][&tab]["held"].is_null()
    })
    .await;
}

#[tokio::test]
async fn a_prompt_is_not_held_while_another_account_has_room() {
    let mut h = single_account(3600);
    h.claude_account(".claude2");
    h.run();
    let mut c = h.connect().await;
    let tab = full_claude(&h, &mut c).await;
    type_line(&mut c, &tab, "hello").await;
    expect_text(&mut c, &tab, "GOT: hello").await;
    assert!(state(&mut c).await["tabs"][&tab]["held"].is_null());
}
