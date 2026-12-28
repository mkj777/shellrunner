#![cfg(windows)]

use crate::common::*;
use serde_json::{json, Value};

fn usage(h: &Host, account: &str, five_hour: u64, weekly: u64) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    std::fs::write(
        h.home().join(account).join("shellrunner-limits.json"),
        json!({"at": now, "rate_limits": {
            "five_hour": {"used_percentage": five_hour, "resets_at": now + 6000},
            "seven_day": {"used_percentage": weekly, "resets_at": now + 90_000}}})
        .to_string(),
    )
    .unwrap();
}

fn two_accounts() -> Host {
    let h = Host::dirs().env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage");
    h.claude_account(".claude");
    h.claude_account(".claude2");
    h.fake_claude();
    h
}

async fn start(h: &Host, c: &mut shellrunner_lib::proto::Client) -> String {
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    c.request("settings.set", json!({"mainAccount": ".claude"}))
        .await
        .unwrap();
    let (_, tab) = workspace(h, c).await;
    type_line(c, &tab, "claude").await;
    expect_text(c, &tab, "FAKE CLAUDE READY").await;
    until(c, "agent known", |s| s["tabs"][&tab]["agent"] == "claude").await;
    tab
}

async fn new_task_account(h: &Host, from: &str) -> String {
    let before = h.claude_calls().len();
    let out = h.tool(
        from,
        "start_agent",
        json!({"task": "x", "folder": h.work()}),
    );
    assert!(out.contains("\"id\""), "{out}");
    let call = new_start(h, before).await;
    call["config"].as_str().unwrap_or("").to_string()
}

#[tokio::test]
async fn new_tasks_go_to_the_other_accounts_before_the_main_one() {
    let mut h = two_accounts();
    usage(&h, ".claude", 10, 10);
    usage(&h, ".claude2", 40, 40);
    h.run();
    let mut c = h.connect().await;
    let tab = start(&h, &mut c).await;
    until(&mut c, "limits", |s| {
        s["usage"][".claude2"]["fiveHour"]["utilization"] == 40.0
    })
    .await;
    assert!(
        new_task_account(&h, &tab).await.ends_with(".claude2"),
        "main stays free although it has more room"
    );
}

#[tokio::test]
async fn the_main_account_is_used_once_the_others_are_full_but_keeps_its_reserve() {
    let mut h = two_accounts();
    usage(&h, ".claude", 10, 10);
    usage(&h, ".claude2", 100, 40);
    h.run();
    let mut c = h.connect().await;
    let tab = start(&h, &mut c).await;
    until(&mut c, "limits", |s| {
        s["usage"][".claude2"]["fiveHour"]["utilization"] == 100.0
    })
    .await;
    assert!(
        new_task_account(&h, &tab).await.ends_with(".claude"),
        "main has room"
    );

    usage(&h, ".claude", 80, 10);
    until(&mut c, "limits", |s| {
        s["usage"][".claude"]["fiveHour"]["utilization"] == 80.0
    })
    .await;
    assert!(
        new_task_account(&h, &tab).await.ends_with(".claude2"),
        "at 80% the main account's 25% reserve is touched"
    );

    c.request("settings.set", json!({"reserve": 10}))
        .await
        .unwrap();
    assert!(
        new_task_account(&h, &tab).await.ends_with(".claude"),
        "with a 10% reserve 80% is fine"
    );
}

#[tokio::test]
async fn the_settings_reject_an_unknown_main_account_and_keep_the_choice() {
    let mut h = two_accounts();
    h.run();
    let mut c = h.connect().await;
    assert!(c
        .request("settings.set", json!({"mainAccount": ".nobody"}))
        .await
        .is_err());
    c.request(
        "settings.set",
        json!({"mainAccount": ".claude2", "reserve": 40}),
    )
    .await
    .unwrap();
    let s: Value = c.request("state", json!({})).await.unwrap();
    assert_eq!(s["settings"]["mainAccount"], ".claude2");
    assert_eq!(s["settings"]["reserve"], 40);
}

async fn last_start_args(h: &Host, before: usize) -> Vec<String> {
    let call = new_start(h, before).await;
    serde_json::from_value(call["args"].clone()).unwrap()
}

#[tokio::test]
async fn new_agents_get_sonnet_and_medium_unless_told_otherwise() {
    let mut h = two_accounts();
    h.run();
    let mut c = h.connect().await;
    let tab = start(&h, &mut c).await;

    let before = h.claude_calls().len();
    h.tool(
        &tab,
        "start_agent",
        json!({"task": "x", "folder": h.work()}),
    );
    let args = last_start_args(&h, before).await;
    assert_eq!(&args[1..5], ["--model", "sonnet", "--effort", "medium"]);

    let before = h.claude_calls().len();
    h.tool(
        &tab,
        "start_agent",
        json!({"task": "y", "folder": h.work(), "model": "haiku", "effort": "low"}),
    );
    let args = last_start_args(&h, before).await;
    assert_eq!(&args[1..5], ["--model", "haiku", "--effort", "low"]);

    for bad in [
        json!({"task": "z", "folder": h.work(), "model": "--dangerous"}),
        json!({"task": "z", "folder": h.work(), "effort": "turbo"}),
    ] {
        let out = h.tool(&tab, "start_agent", bad);
        assert!(
            out.contains("not a model") || out.contains("not an effort"),
            "{out}"
        );
    }
}
