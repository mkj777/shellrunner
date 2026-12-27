#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::time::{Duration, Instant};

async fn claude() -> (Host, Client, String) {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    let consent = json!({"allowTools": false});
    c.request("setup.consent", consent).await.unwrap();
    let (_, tab) = workspace(&h, &mut c).await;
    type_line(&mut c, &tab, "claude").await;
    expect_box_after(&mut c, &tab, "FAKE CLAUDE READY").await;
    shows(&h, &mut c, &tab, "idle").await;
    (h, c, tab)
}

/// The status `list_agents` reads, and whether the sidebar and the iPhone show work.
async fn status(h: &Host, c: &mut Client, tab: &str) -> (String, bool) {
    let pane = h.data().join(format!("bus-dev/panes/{tab}.json"));
    let pane = std::fs::read_to_string(pane).unwrap_or_default();
    let pane: Value = serde_json::from_str(&pane).unwrap_or_default();
    let busy = state(c).await["tabs"][tab]["busy"] == true;
    (pane["status"].as_str().unwrap_or("").to_string(), busy)
}

async fn shows(h: &Host, c: &mut Client, tab: &str, wanted: &str) {
    let wanted = (wanted.to_string(), wanted == "working");
    let end = Instant::now() + PATIENCE;
    loop {
        let now = status(h, c, tab).await;
        if now == wanted {
            return;
        }
        assert!(Instant::now() < end, "{now:?} instead of {wanted:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Waits for work and then watches that it goes on for `secs` seconds.
async fn works_on(h: &Host, c: &mut Client, tab: &str, secs: u64) {
    shows(h, c, tab, "working").await;
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        assert_eq!(status(h, c, tab).await, ("working".into(), true));
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[tokio::test]
async fn a_turn_stopped_before_its_first_word_ends_also_without_a_hook() {
    let (h, mut c, tab) = claude().await;
    type_line(&mut c, &tab, "title stopped").await;
    shows(&h, &mut c, &tab, "working").await;
    expect_text(&mut c, &tab, "SHOWN: title stopped").await;
    shows(&h, &mut c, &tab, "idle").await;
}

#[tokio::test]
async fn a_chat_works_on_while_its_subagent_runs_and_while_its_context_is_summarized() {
    let (h, mut c, tab) = claude().await;
    for line in ["title helper", "title compact"] {
        type_line(&mut c, &tab, line).await;
        works_on(&h, &mut c, &tab, 5).await;
        expect_text(&mut c, &tab, &format!("SHOWN: {line}")).await;
        shows(&h, &mut c, &tab, "idle").await;
    }
}

#[tokio::test]
async fn the_title_tells_of_work_the_hooks_say_is_over() {
    let (h, mut c, tab) = claude().await;
    type_line(&mut c, &tab, "title early").await;
    shows(&h, &mut c, &tab, "working").await;
    let end = Instant::now() + PATIENCE;
    while status(&h, &mut c, &tab).await != ("idle".into(), true) {
        assert!(Instant::now() < end, "its hook never said that it is done");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    works_on(&h, &mut c, &tab, 2).await;
    expect_text(&mut c, &tab, "SHOWN: title early").await;
    shows(&h, &mut c, &tab, "idle").await;
}

#[tokio::test]
async fn a_resting_chat_rests_again_after_it_summarized_its_context() {
    let (mut h, mut c, tab) = claude().await;
    for line in ["idle-compact", "idle-compact stuck"] {
        type_line(&mut c, &tab, line).await;
        shows(&h, &mut c, &tab, "working").await;
        expect_text(&mut c, &tab, &format!("COMPACTED: {line}")).await;
        let since = Instant::now();
        shows(&h, &mut c, &tab, "idle").await;
        assert!(since.elapsed() < Duration::from_secs(5), "{line}");
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(
            status(&h, &mut c, &tab).await,
            ("idle".into(), false),
            "{line}"
        );
        let told = state(&mut c).await["tabs"][&tab]["waiting"] == true;
        assert!(!told, "{line}: nothing ended");
    }
    type_line(&mut c, &tab, "idle-compact").await;
    expect_text(&mut c, &tab, "COMPACTED: idle-compact").await;
    c.request("host.shutdown", json!({})).await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    h.kill();
    h.run();
    let mut c = h.connect().await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    shows(&h, &mut c, &tab, "idle").await;
}

#[tokio::test]
async fn a_claude_that_crashed_is_no_agent_any_more_also_after_a_new_host() {
    let (mut h, mut c, tab) = claude().await;
    type_line(&mut c, &tab, "title crash").await;
    shows(&h, &mut c, &tab, "ended").await;
    until(&mut c, "no agent is left", |s| {
        s["tabs"][&tab]["agent"].is_null()
    })
    .await;

    type_line(&mut c, &tab, "claude").await;
    shows(&h, &mut c, &tab, "idle").await;
    type_line(&mut c, &tab, "title crash").await;
    shows(&h, &mut c, &tab, "working").await;
    c.request("host.shutdown", json!({})).await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    h.kill();
    h.run();
    let mut c = h.connect().await;
    shows(&h, &mut c, &tab, "ended").await;
}
