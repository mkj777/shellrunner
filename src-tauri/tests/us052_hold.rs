#![cfg(windows)]

mod common;

use common::*;
use serde_json::json;
use std::time::Duration;

fn full_until(h: &Host, account: &str, seconds: u64) {
    both_full(h, account, seconds, 20);
}

fn both_full(h: &Host, account: &str, five_hour: u64, weekly_used: u64) {
    let weekly_resets = if weekly_used >= 100 { 3600 } else { 86_400 };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    std::fs::write(
        h.home().join(account).join("shellrunner-limits.json"),
        json!({"at": now, "rate_limits": {
            "five_hour": {"used_percentage": 100, "resets_at": now + five_hour},
            "seven_day": {"used_percentage": weekly_used, "resets_at": now + weekly_resets}}})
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

async fn full_for(
    h: &Host,
    c: &mut shellrunner_lib::proto::Client,
    five_hour: u64,
    weekly_used: u64,
) {
    let before = state(c).await["usage"][".claude"]["fiveHour"]["resetsAt"].clone();
    both_full(h, ".claude", five_hour, weekly_used);
    until(c, "the new limit", |s| {
        s["usage"][".claude"]["fiveHour"]["resetsAt"] != before
    })
    .await;
}

async fn full_claude(h: &Host, c: &mut shellrunner_lib::proto::Client) -> String {
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, tab) = workspace(h, c).await;
    type_line(c, &tab, "claude").await;
    expect_text(c, &tab, "FAKE CLAUDE READY").await;
    expect_box_after(c, &tab, "FAKE CLAUDE READY").await;
    until(c, "agent known", |s| s["tabs"][&tab]["agent"] == "claude").await;
    until(c, "the full limit", |s| {
        let usage = &s["usage"][".claude"];
        usage["fiveHour"]["utilization"] == 100.0 || usage["sevenDay"]["utilization"] == 100.0
    })
    .await;
    tab
}

#[tokio::test]
async fn a_prompt_sent_while_the_only_account_is_full_waits_for_the_reset() {
    let mut h = single_account(3600);
    h.run();
    let mut c = h.connect().await;
    let tab = full_claude(&h, &mut c).await;
    full_for(&h, &mut c, 20, 20).await;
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
    expect_box_after(&mut c, &tab, "GOT: helloagain").await;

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

#[tokio::test]
async fn a_prompt_from_the_phone_is_held_too() {
    let mut h = single_account(3600);
    h.run();
    let mut c = h.connect().await;
    let tab = full_claude(&h, &mut c).await;
    c.request("term.send", json!({"tab": tab, "text": "from the phone"}))
        .await
        .unwrap();
    until(&mut c, "held", |s| s["tabs"][&tab]["held"].is_number()).await;
    expect_text(&mut c, &tab, "from the phone").await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(!text(&mut c, &tab).await.contains("GOT: from the phone"));
    c.request("term.hold", json!({"tab": tab, "send": true}))
        .await
        .unwrap();
    expect_text(&mut c, &tab, "GOT: from the phone").await;
}

#[tokio::test]
async fn nothing_is_held_while_the_limits_are_not_known_to_be_full() {
    let mut h = Host::dirs().env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage");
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
    type_line(&mut c, &tab, "hello").await;
    expect_text(&mut c, &tab, "GOT: hello").await;
    assert!(state(&mut c).await["tabs"][&tab]["held"].is_null());
}

#[tokio::test]
async fn nothing_is_held_in_a_plain_shell() {
    let mut h = single_account(3600);
    h.run();
    let mut c = h.connect().await;
    let tab = full_claude(&h, &mut c).await;
    let (_, shell) = workspace(&h, &mut c).await;
    type_line(&mut c, &shell, "'plain' + 'shell'").await;
    expect_text(&mut c, &shell, "plainshell").await;
    assert!(state(&mut c).await["tabs"][&shell]["held"].is_null());
    assert!(state(&mut c).await["tabs"][&tab]["held"].is_null());
}

#[tokio::test]
async fn the_wait_goes_on_while_the_weekly_limit_is_still_full() {
    let mut h = single_account(3600);
    h.run();
    let mut c = h.connect().await;
    let tab = full_claude(&h, &mut c).await;
    full_for(&h, &mut c, 20, 100).await;
    type_line(&mut c, &tab, "hello").await;
    let first = until(&mut c, "held", |s| s["tabs"][&tab]["held"].is_number()).await["tabs"][&tab]
        ["held"]
        .as_f64()
        .unwrap();
    let longer = until(&mut c, "held until the weekly reset", |s| {
        s["tabs"][&tab]["held"]
            .as_f64()
            .is_some_and(|until| until > first + 1800.0)
    })
    .await;
    assert!(longer["tabs"][&tab]["held"].is_number());
    assert!(!text(&mut c, &tab).await.contains("GOT: hello"));
}

#[tokio::test]
async fn an_enter_in_a_menu_is_never_held() {
    let mut h = Host::dirs()
        .env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage")
        .env("SHELLRUNNER_HOLD_MARGIN", "1");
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
    type_line(&mut c, &tab, "menu").await;
    expect_text(&mut c, &tab, "Select model").await;
    full_until(&h, ".claude", 3600);
    until(&mut c, "the full limit", |s| {
        s["usage"][".claude"]["fiveHour"]["utilization"] == 100.0
    })
    .await;
    c.request(
        "term.input",
        json!({"tab": tab, "data": "\u{1b}[B", "user": true}),
    )
    .await
    .unwrap();
    c.request(
        "term.input",
        json!({"tab": tab, "data": "\r", "user": true}),
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(state(&mut c).await["tabs"][&tab]["held"].is_null());
}

#[tokio::test]
async fn an_enter_on_an_empty_input_is_not_held() {
    let mut h = single_account(3600);
    h.run();
    let mut c = h.connect().await;
    let tab = full_claude(&h, &mut c).await;
    c.request(
        "term.input",
        json!({"tab": tab, "data": "\r", "user": true}),
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(state(&mut c).await["tabs"][&tab]["held"].is_null());
}

#[tokio::test]
async fn a_held_enter_is_dropped_when_the_agent_asks_something_meanwhile() {
    let mut h = single_account(3600);
    h.run();
    let mut c = h.connect().await;
    let tab = full_claude(&h, &mut c).await;
    full_for(&h, &mut c, 20, 20).await;
    type_line(&mut c, &tab, "hello").await;
    until(&mut c, "held", |s| s["tabs"][&tab]["held"].is_number()).await;

    let file = h
        .data()
        .join("bus-dev")
        .join("panes")
        .join(format!("{tab}.json"));
    let mut pane: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    pane["status"] = json!("asking");
    pane["asks"] = json!("permission");
    pane["at"] = json!(pane["at"].as_f64().unwrap() + 1000.0);
    std::fs::write(&file, pane.to_string()).unwrap();

    until(&mut c, "no longer held", |s| {
        s["tabs"][&tab]["held"].is_null()
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(
        !text(&mut c, &tab).await.contains("GOT: hello"),
        "the Enter must not answer the question"
    );
}
