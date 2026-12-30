#![cfg(windows)]

use crate::common::*;
use serde_json::{json, Value};
use std::time::Duration;

fn seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn full_until(h: &Host, account: &str, reset: u64) {
    std::fs::write(
        h.home().join(account).join("shellrunner-limits.json"),
        json!({"at": seconds(), "rate_limits": {
            "five_hour": {"used_percentage": 100, "resets_at": reset},
            "seven_day": {"used_percentage": 20, "resets_at": reset + 86_400}}})
        .to_string(),
    )
    .unwrap();
}

async fn limited(h: &mut Host, reset: u64) -> String {
    h.claude_account(".claude");
    h.fake_claude();
    full_until(h, ".claude", reset);
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    until(&mut c, "the full limit", |s| {
        s["usage"][".claude"]["fiveHour"]["utilization"] == 100.0
    })
    .await;
    let (_, tab) = workspace(h, &mut c).await;
    type_line(&mut c, &tab, "claude").await;
    expect_box_after(&mut c, &tab, "FAKE CLAUDE READY").await;
    type_line(&mut c, &tab, "limit").await;
    until(&mut c, "it waits", |s| {
        s["tabs"][&tab]["goesOnAt"]
            .as_f64()
            .is_some_and(|at| (at - reset as f64).abs() < 61.0)
    })
    .await;
    tab
}

fn told(h: &Host) -> usize {
    h.prompt_context()
        .matches("Your usage limit has reset")
        .count()
}

fn bus_file(h: &Host, name: &str) -> String {
    std::fs::read_to_string(h.data().join("bus-dev").join(name)).unwrap_or_default()
}

fn host() -> Host {
    Host::dirs()
        .env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage")
        .env("SHELLRUNNER_RESET_SETTLES", "1")
}

#[tokio::test]
async fn an_agent_goes_on_once_after_the_reset() {
    let mut h = host();
    let tab = limited(&mut h, seconds() + 25).await;
    assert_eq!(told(&h), 0);
    assert!(
        within(Duration::from_secs(60), || told(&h) == 1).await,
        "{}",
        h.log()
    );
    let mut c = h.connect().await;
    until(&mut c, "it is done", |s| {
        s["tabs"][&tab]["status"] == "idle" && s["tabs"][&tab]["goesOnAt"].is_null()
    })
    .await;
    assert_eq!(told(&h), 1);
}

#[tokio::test]
async fn a_restart_before_the_reset_loses_no_waiting_agent() {
    let mut h = host();
    let reset = seconds() + 40;
    let tab = limited(&mut h, reset).await;
    h.saved("the agent", |s| s["tabs"][&tab]["agent"].is_object())
        .await;
    h.reboot();
    h.run();
    let mut c = h.connect().await;
    let s = state(&mut c).await;
    assert!(
        s["tabs"][&tab]["goesOnAt"].is_number(),
        "{}",
        s["tabs"][&tab]
    );
    if seconds() < reset {
        assert_eq!(h.claude_calls().len(), 1, "it sleeps until then");
    }
    assert!(
        within(Duration::from_secs(90), || told(&h) == 1).await,
        "calls: {:?}\nwaits: {}\npane: {}\ntab: {}\n{}",
        h.claude_calls(),
        bus_file(&h, "waits.json"),
        bus_file(&h, &format!("panes/{tab}.json")),
        state(&mut c).await["tabs"][&tab],
        h.log()
    );
    let calls: Vec<Value> = h.claude_calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1]["args"][0], "--resume");
}

/// A Codex or Antigravity whose limit was full when the computer was turned off wakes after the
/// reset, with its conversation, and gets one line.
async fn wakes(kind: &str, account: &str, resumed: &[&str]) {
    const SESSION: &str = "01a29dc2-8b3b-7572-a6e9-12fc17e9951b";
    let mut h = host();
    h.claude_account(".claude");
    // With room there, that account would take over.
    full_until(&h, ".claude", seconds() + 86_400);
    let usage = match kind {
        "codex" => h.codex_account(account).join("none.json"),
        _ => h.antigravity_account(json!({})),
    };
    h.set_env("SHELLRUNNER_ANTIGRAVITY_USAGE", &usage.to_string_lossy());
    h.only_own_programs();
    h.fake_agents(&[kind]);
    h.run();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    h.saved("the terminal", |s| s["tabs"][&tab].is_object())
        .await;
    drop(c);
    h.reboot();
    let transcript = h.home().join(format!("rollout-{SESSION}.jsonl"));
    std::fs::write(&transcript, "").unwrap();
    let layout = h.data().join("state-dev/layout.json");
    let mut saved: Value =
        serde_json::from_str(&std::fs::read_to_string(&layout).unwrap()).unwrap();
    saved["tabs"][&tab]["agent"] = json!({"kind": kind, "session": SESSION, "cwd": h.work(),
        "transcript": transcript});
    std::fs::write(&layout, saved.to_string()).unwrap();
    let reset = seconds() + 8;
    std::fs::write(
        h.data().join("bus-dev/waits.json"),
        json!({&tab: {"account": account, "session": SESSION, "full": reset, "until": reset}})
            .to_string(),
    )
    .unwrap();
    h.run();
    let typed = || {
        h.typed_to_agents()
            .matches("Your usage limit has reset")
            .count()
    };
    assert!(
        within(Duration::from_secs(90), || typed() == 1).await,
        "{kind}: {:?}\ntyped: {}\nwaits: {}\npane: {}\n{}",
        h.agent_calls(&tab),
        h.typed_to_agents(),
        bus_file(&h, "waits.json"),
        bus_file(&h, &format!("panes/{tab}.json")),
        h.log()
    );
    assert!(seconds() >= reset, "{kind}");
    let calls = h.agent_calls(&tab);
    assert_eq!(calls.len(), 1, "{kind}: {calls:?}");
    let args = calls[0]["args"].to_string();
    for part in resumed {
        assert!(args.contains(part), "{kind}: {args}");
    }
}

#[tokio::test]
async fn codex_and_antigravity_go_on_after_a_restart_too() {
    tokio::join!(
        wakes("codex", ".codex", &["resume", "01a29dc2"]),
        wakes("antigravity", ".gemini", &["--conversation", "01a29dc2"]),
    );
}
