#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::time::{Duration, Instant};

fn two_accounts() -> Host {
    let h = Host::dirs();
    h.claude_account(".claude");
    h.claude_account(".claude2");
    h.fake_claude();
    h
}

async fn claude(h: &Host, c: &mut Client) -> String {
    let consent = json!({"allowTools": false});
    c.request("setup.consent", consent).await.unwrap();
    let (_, tab) = workspace(h, c).await;
    type_line(c, &tab, "claude").await;
    expect_box_after(c, &tab, "FAKE CLAUDE READY").await;
    until(c, "agent known", |s| s["tabs"][&tab]["agent"] == "claude").await;
    tab
}

async fn say(c: &mut Client, tab: &str, line: &str, shown: &str) {
    type_line(c, tab, line).await;
    expect_box_after(c, tab, &format!("{shown}: {line}")).await;
}

/// The arguments of the start that follows the first `before` ones.
async fn started(h: &Host, before: usize) -> Vec<String> {
    let end = Instant::now() + Duration::from_secs(90);
    while h.claude_calls().len() <= before {
        assert!(Instant::now() < end, "no new start\n{}", h.log());
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let args = h.claude_calls()[before]["args"].clone();
    serde_json::from_value(args).unwrap()
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let at = args.iter().position(|a| a == name)?;
    args.get(at + 1).map(String::as_str)
}

#[tokio::test]
async fn what_the_user_set_in_the_chat_goes_to_the_other_account() {
    let mut h = two_accounts();
    h.run();
    let mut c = h.connect().await;
    let tab = claude(&h, &mut c).await;
    say(&mut c, &tab, "set-model claude-fable-5-2", "SET").await;
    say(&mut c, &tab, "set-effort max", "SET").await;
    type_line(&mut c, &tab, "limit").await;
    let args = started(&h, 1).await;
    assert_eq!(flag(&args, "--model"), Some("claude-fable-5-2"), "{args:?}");
    assert_eq!(flag(&args, "--effort"), Some("max"), "{args:?}");
    let listed: Value = serde_json::from_str(&h.tool(&tab, "list_agents", json!({}))).unwrap();
    assert!(
        listed.to_string().contains("\"effort\":\"max\""),
        "{listed}"
    );
}

#[tokio::test]
async fn a_woken_chat_has_its_effort_and_not_the_one_of_a_skill() {
    let mut h = two_accounts();
    h.run();
    let mut c = h.connect().await;
    let tab = claude(&h, &mut c).await;
    say(&mut c, &tab, "turn high go-on", "TURNED").await;
    say(&mut c, &tab, "turn max /deep", "TURNED").await;
    say(&mut c, &tab, "turn xhigh ultrathink-now", "TURNED").await;
    h.reboot();
    h.run();
    let mut c = h.connect().await;
    c.request("term.attach", json!({"tab": tab})).await.unwrap();
    let args = started(&h, 1).await;
    assert_eq!(flag(&args, "--effort"), Some("high"), "{args:?}");
}
