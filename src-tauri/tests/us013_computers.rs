#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;

struct Two {
    ha: Host,
    hb: Host,
    a: Client,
    b: Client,
    /// The pane of an idle agent on each computer.
    pa: String,
    pb: String,
}

/// A terminal whose hooks say that Claude runs in it.
async fn agent(h: &Host, c: &mut Client, said: &str) -> String {
    let (_, tab) = workspace(h, c).await;
    let transcript = h.work().join(format!("{tab}.jsonl"));
    std::fs::write(
        &transcript,
        json!({"type": "assistant", "message": {"content": [{"type": "text", "text": said}]}})
            .to_string(),
    )
    .unwrap();
    h.helper(
        &["hook"],
        &tab,
        &json!({"hook_event_name": "SessionStart", "session_id": "1f0c2a9e-1111-4222-8333-444455556666",
            "cwd": h.work(), "transcript_path": transcript})
        .to_string(),
    );
    until(c, "an idle agent", |s| s["tabs"][&tab]["status"] == "idle").await;
    let rule = "Write-Host (\"$([char]0x2500)\" * 20)";
    let input = format!("{rule}; Write-Host \"$([char]0x276F) \"; {rule}");
    type_line(c, &tab, &input).await;
    expect_text(c, &tab, "\u{2500}\u{2500}\u{2500}").await;
    tab
}

async fn two_agents() -> Two {
    let [ha, hb]: [Host; 2] = computers(2, |h| {
        h.claude_account(".claude");
    })
    .try_into()
    .ok()
    .unwrap();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    join(&mut a, &mut b).await;
    until(&mut b, "a is online", |s| s["peers"][0]["online"] == true).await;
    let pa = agent(&ha, &mut a, "said-on-a").await;
    let pb = agent(&hb, &mut b, "said-on-b").await;
    Two {
        ha,
        hb,
        a,
        b,
        pa,
        pb,
    }
}

fn list(h: &Host, pane: &str) -> Value {
    let out = h.tool(pane, "list_agents", json!({}));
    serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"))
}

fn remote(list: &Value) -> Value {
    list["others"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"].as_str().unwrap().starts_with('@'))
        .unwrap_or_else(|| panic!("no agent of another computer in {list}"))
        .clone()
}

#[tokio::test]
async fn agents_of_the_group_are_listed_with_their_computer_and_system() {
    let t = two_agents().await;
    let l = list(&t.ha, &t.pa);
    assert_eq!(l["you"]["system"], "Windows");
    assert!(!l["you"]["computer"].as_str().unwrap().is_empty());
    let there = remote(&l);
    assert!(there["id"].as_str().unwrap().ends_with(&t.pb));
    assert_eq!(there["system"], "Windows");
    assert!(!there["computer"].as_str().unwrap().is_empty());
    assert_eq!(there["status"], "idle");
    assert_eq!(l["computers"][0]["reachable"], true);
    assert_eq!(l["computers"][0]["takes_messages"], true);
}

#[tokio::test]
async fn a_message_reaches_an_agent_on_another_computer_and_is_answered() {
    let mut t = two_agents().await;
    let there = remote(&list(&t.ha, &t.pa))["id"]
        .as_str()
        .unwrap()
        .to_string();
    let sent = t.ha.tool(
        &t.pa,
        "send_message",
        json!({"to": there, "message": "ping-91"}),
    );
    assert!(sent.starts_with("Sent"), "{sent}");
    expect_text(&mut t.b, &t.pb, "New message from").await;
    let got = t.hb.tool(&t.pb, "read_messages", json!({}));
    assert!(got.contains("ping-91") && got.contains("Windows"), "{got}");

    let back = got
        .split("- from ")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_string();
    assert!(back.starts_with('@') && back.ends_with(&t.pa), "{got}");
    let answered = t.hb.tool(
        &t.pb,
        "send_message",
        json!({"to": back, "message": "pong-91"}),
    );
    assert!(answered.starts_with("Sent"), "{answered}");
    expect_text(&mut t.a, &t.pa, "New message from").await;
    assert!(t
        .ha
        .tool(&t.pa, "read_messages", json!({}))
        .contains("pong-91"));
}

#[tokio::test]
async fn the_transcript_of_an_agent_on_another_computer_can_be_read() {
    let t = two_agents().await;
    let there = remote(&list(&t.ha, &t.pa))["id"].clone();
    let read =
        t.ha.tool(&t.pa, "read_agent_transcript", json!({"agent": there}));
    assert!(read.contains("said-on-b"), "{read}");
}

#[tokio::test]
async fn a_computer_can_shut_out_the_agents_of_others() {
    let mut t = two_agents().await;
    assert_eq!(state(&mut t.b).await["settings"]["agentsFromOthers"], true);
    let there = remote(&list(&t.ha, &t.pa))["id"].clone();
    t.b.request("agents.allow", json!({"on": false}))
        .await
        .unwrap();

    let l = list(&t.ha, &t.pa);
    assert_eq!(l["computers"][0]["takes_messages"], false);
    assert_eq!(remote(&l)["takes_messages"], false);
    let sent =
        t.ha.tool(&t.pa, "send_message", json!({"to": there, "message": "no"}));
    assert!(sent.contains("does not take messages"), "{sent}");
    let read =
        t.ha.tool(&t.pa, "read_agent_transcript", json!({"agent": there}));
    assert!(!read.contains("said-on-b"), "{read}");
    assert!(t
        .hb
        .tool(&t.pb, "read_messages", json!({}))
        .contains("No new messages"));
}

#[tokio::test]
async fn an_unreachable_computer_is_named_and_gets_nothing() {
    let mut t = two_agents().await;
    let there = remote(&list(&t.ha, &t.pa))["id"].clone();
    drop(t.b);
    t.hb.kill();
    until(&mut t.a, "offline", |s| s["peers"][0]["online"] == false).await;

    let l = list(&t.ha, &t.pa);
    assert_eq!(l["computers"][0]["reachable"], false);
    assert!(!l["computers"][0]["name"].as_str().unwrap().is_empty());
    let sent = t.ha.tool(
        &t.pa,
        "send_message",
        json!({"to": there, "message": "lost"}),
    );
    assert!(sent.contains("not reachable"), "{sent}");
}

#[tokio::test]
async fn the_tools_say_that_a_mac_can_build_and_test() {
    let t = two_agents().await;
    let ask = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
    let out = t.ha.helper(&["mcp"], &t.pa, &format!("{ask}\n"));
    assert!(out.contains("macOS") && out.contains("iOS"), "{out}");
}

#[tokio::test]
async fn the_own_computer_can_be_renamed_and_the_others_see_it() {
    let mut t = two_agents().await;
    t.a.request("computer.rename", json!({"name": "Desk tower"}))
        .await
        .unwrap();
    until(&mut t.a, "own name", |s| s["computer"] == "Desk tower").await;
    until(&mut t.b, "name over there", |s| {
        s["peers"][0]["name"] == "Desk tower"
    })
    .await;
    assert_eq!(remote(&list(&t.hb, &t.pb))["computer"], "Desk tower");
}

#[tokio::test]
async fn sharing_setups_has_no_switch() {
    let mut t = two_agents().await;
    assert!(t
        .a
        .request("sync.enable", json!({"on": false}))
        .await
        .is_err());
    assert_eq!(state(&mut t.a).await["sync"]["auto"], false);
}

#[tokio::test]
async fn an_agent_is_started_on_another_computer_unless_it_takes_none() {
    let mut t = two_agents().await;
    t.hb.fake_claude();
    t.b.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    t.b.request("computer.rename", json!({"name": "Mac in the study"}))
        .await
        .unwrap();
    until(&mut t.a, "name over there", |s| {
        s["peers"][0]["name"] == "Mac in the study"
    })
    .await;
    let there = "Mac in the study";
    let out = t.ha.tool(
        &t.pa,
        "start_agent",
        json!({"computer": there, "folder": t.hb.work(), "task": "build the app", "subscribe": true}),
    );
    let new: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    let id = new["id"].as_str().unwrap();
    assert!(id.starts_with('@'), "{out}");
    let tab = id.split_once('/').unwrap().1.to_string();
    until(&mut t.b, "the new agent", |s| {
        s["tabs"][&tab]["agent"] == "claude"
    })
    .await;

    t.b.request("agents.allow", json!({"on": false}))
        .await
        .unwrap();
    let before = state(&mut t.b).await["workspaces"]
        .as_array()
        .unwrap()
        .len();
    let refused = t.ha.tool(
        &t.pa,
        "start_agent",
        json!({"computer": there, "folder": t.hb.work(), "task": "no"}),
    );
    assert!(refused.contains("does not take messages"), "{refused}");
    let after = state(&mut t.b).await["workspaces"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(before, after);
}

#[tokio::test]
async fn an_agent_on_another_computer_can_be_watched_controlled_and_asked_for_details() {
    let mut t = two_agents().await;
    let there = remote(&list(&t.ha, &t.pa))["id"]
        .as_str()
        .unwrap()
        .to_string();

    let details: Value =
        serde_json::from_str(&t.ha.tool(&t.pa, "agent_details", json!({"agent": there}))).unwrap();
    assert!(
        details["last_answer"]
            .as_str()
            .is_some_and(|a| a.contains("said-on-b")),
        "{details}"
    );

    let watching =
        t.ha.tool(&t.pa, "subscribe", json!({"agent": there, "repeat": true}));
    assert!(watching.contains("repeat"), "{watching}");
    let bad = t.ha.tool(
        &t.pa,
        "subscribe",
        json!({"agent": there, "events": ["sleeping"]}),
    );
    assert!(bad.contains("Unknown event"), "{bad}");
    let cancelled =
        t.ha.tool(&t.pa, "subscribe", json!({"agent": there, "cancel": true}));
    assert!(cancelled.contains("Unsubscribed"), "{cancelled}");

    let renamed = t.ha.tool(
        &t.pa,
        "control_agent",
        json!({"agent": there, "action": "rename", "name": "remote-renamed"}),
    );
    assert!(!renamed.contains("No such"), "{renamed}");
    until(&mut t.b, "the new name", |s| {
        s["workspaces"]
            .as_array()
            .is_some_and(|w| w.iter().any(|w| w["name"] == "remote-renamed"))
    })
    .await;
}
