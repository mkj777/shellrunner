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

fn details(h: &Host, tab: &str) -> Value {
    let answers = h.desktop(&[json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "agent_details", "arguments": {"agent": tab}}})]);
    let text = answers[0]["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or("{}");
    serde_json::from_str(text).unwrap_or_else(|_| panic!("{answers:?}"))
}

#[tokio::test]
async fn the_details_of_an_agent_say_branch_and_unsaved_work() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    let work = h.work();
    let git = |args: &[&str]| {
        assert!(std::process::Command::new("git")
            .arg("-C")
            .arg(&work)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .output()
            .unwrap()
            .status
            .success());
    };
    git(&["init", "-q", "-b", "feature"]);
    std::fs::write(std::path::Path::new(&work).join("a.txt"), "a").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "first"]);
    std::fs::write(std::path::Path::new(&work).join("b.txt"), "b").unwrap();
    std::fs::write(std::path::Path::new(&work).join("a.txt"), "changed").unwrap();
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, tab) = workspace(&h, &mut c).await;
    type_line(&mut c, &tab, "claude").await;
    expect_text(&mut c, &tab, "FAKE CLAUDE READY").await;
    type_line(&mut c, &tab, "build the thing").await;
    agent_is(&h, &tab, "the prompt", |a| {
        a["last_prompt"] == "build the thing"
    })
    .await;

    let d = details(&h, &tab);
    assert_eq!(d["branch"], "feature");
    assert_eq!(d["uncommitted_files"], 2);
    assert!(
        d["unpushed_commits"].is_null(),
        "no upstream: unknown, not 0"
    );
    assert!(d["open_pull_request"].is_null());
    assert!(d["last_prompt"].is_string());
}

fn control(h: &Host, from_tab: &str, agent: &str, args: Value) -> String {
    let mut arguments = json!({"agent": agent});
    for (k, v) in args.as_object().unwrap() {
        arguments[k] = v.clone();
    }
    h.tool(from_tab, "control_agent", arguments)
}

#[tokio::test]
async fn an_agent_stops_renames_and_asks_to_close_another_one() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (ws_a, a) = workspace(&h, &mut c).await;
    type_line(&mut c, &a, "claude").await;
    expect_text(&mut c, &a, "FAKE CLAUDE READY").await;
    let (_, b) = workspace(&h, &mut c).await;
    type_line(&mut c, &b, "claude").await;
    expect_text(&mut c, &b, "FAKE CLAUDE READY").await;
    until(&mut c, "both known", |s| {
        s["tabs"][&a]["agent"] == "claude" && s["tabs"][&b]["agent"] == "claude"
    })
    .await;

    let out = control(&h, &a, &b, json!({"action": "rename", "name": "Reviewer"}));
    assert!(!out.contains("rror"), "{out}");
    until(&mut c, "the new name", |s| {
        s["workspaces"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["name"] == "Reviewer")
    })
    .await;
    let out = control(
        &h,
        &a,
        &b,
        json!({"action": "rename", "name": "Tab two", "scope": "tab"}),
    );
    assert!(!out.contains("rror"), "{out}");
    let out = control(&h, &a, &b, json!({"action": "rename", "name": " "}));
    assert!(out.contains("empty"), "{out}");

    let out = control(&h, &a, &b, json!({"action": "stop"}));
    assert!(out.contains("Escape"), "{out}");

    let out = control(&h, &a, &b, json!({"action": "close"}));
    assert!(out.contains("confirm"), "{out}");
    until(&mut c, "the question", |s| {
        s["tabs"][&b]["closeAsked"].is_number()
    })
    .await;
    assert!(
        state(&mut c).await["tabs"].get(&b).is_some(),
        "not closed without the user"
    );

    c.request("term.closeask", json!({"tab": b})).await.unwrap();
    until(&mut c, "kept", |s| s["tabs"][&b]["closeAsked"].is_null()).await;
    assert!(state(&mut c).await["tabs"].get(&b).is_some());

    control(&h, &a, &b, json!({"action": "close"}));
    until(&mut c, "the question again", |s| {
        s["tabs"][&b]["closeAsked"].is_number()
    })
    .await;
    c.request("term.closeask", json!({"tab": b, "close": true}))
        .await
        .unwrap();
    until(&mut c, "closed", |s| s["tabs"].get(&b).is_none()).await;
    let _ = ws_a;

    let out = control(&h, &a, &a, json!({"action": "stop"}));
    assert!(out.contains("No agent"), "{out}");
    let out = control(&h, &a, "Nobody", json!({"action": "stop"}));
    assert!(out.contains("No agent"), "{out}");
}

fn subscribe(h: &Host, from_tab: &str, agent: &str, extra: Value) -> String {
    let mut arguments = json!({"agent": agent});
    for (k, v) in extra.as_object().unwrap() {
        arguments[k] = v.clone();
    }
    h.tool(from_tab, "subscribe", arguments)
}

async fn two_claudes() -> (Host, shellrunner_lib::proto::Client, String, String) {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let mut tabs = Vec::new();
    for _ in 0..2 {
        let (_, tab) = workspace(&h, &mut c).await;
        type_line(&mut c, &tab, "claude").await;
        expect_text(&mut c, &tab, "FAKE CLAUDE READY").await;
        tabs.push(tab);
    }
    let (a, b) = (tabs[0].clone(), tabs[1].clone());
    until(&mut c, "both known", |s| {
        s["tabs"][&a]["agent"] == "claude" && s["tabs"][&b]["agent"] == "claude"
    })
    .await;
    (h, c, a, b)
}

fn inbox(h: &Host, _tab: &str) -> String {
    h.prompt_context()
}

#[tokio::test]
async fn an_agent_is_woken_once_when_another_one_finishes() {
    let (h, mut c, a, b) = two_claudes().await;
    let out = subscribe(&h, &a, &b, json!({}));
    assert!(out.contains("events"), "{out}");
    type_line(&mut c, &b, "work one").await;
    expect_text(&mut c, &b, "GOT: work one").await;
    let mut seen = String::new();
    for _ in 0..60 {
        seen = inbox(&h, &a);
        if seen.contains("finished its turn") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert!(seen.contains("Subscription:"), "{seen}");
    assert!(seen.contains(&b), "{seen}");

    type_line(&mut c, &b, "work two").await;
    expect_text(&mut c, &b, "GOT: work two").await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(
        inbox(&h, &a).matches("finished its turn").count(),
        1,
        "a subscription is once unless repeat is set"
    );
}

#[tokio::test]
async fn a_repeating_subscription_hears_a_question_and_can_be_cancelled() {
    let (h, mut c, a, b) = two_claudes().await;
    subscribe(&h, &a, &b, json!({"repeat": true, "events": ["asking"]}));
    type_line(&mut c, &b, "permission").await;
    let mut seen = String::new();
    for _ in 0..60 {
        seen = inbox(&h, &a);
        if seen.contains("permission prompt") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert!(seen.contains("stuck on a permission prompt"), "{seen}");

    c.request("term.input", json!({"tab": b, "data": "\r", "user": true}))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    type_line(&mut c, &b, "question").await;
    let mut seen = String::new();
    for _ in 0..60 {
        seen = inbox(&h, &a);
        if seen.contains("question for the user") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert!(seen.contains("has a question for the user"), "{seen}");

    let out = subscribe(&h, &a, &b, json!({"cancel": true}));
    assert!(out.contains("Unsubscribed"), "{out}");
    let bad = subscribe(&h, &a, &b, json!({"events": ["nonsense"]}));
    assert!(bad.contains("Unknown event"), "{bad}");
    let own = subscribe(&h, &a, &a, json!({}));
    assert!(own.contains("No agent"), "{own}");
}

#[tokio::test]
async fn two_agents_that_watch_each_other_do_not_wake_each_other_forever() {
    let (h, mut c, a, b) = two_claudes().await;
    subscribe(&h, &a, &b, json!({"repeat": true, "events": ["finished"]}));
    subscribe(&h, &b, &a, json!({"repeat": true, "events": ["finished"]}));
    type_line(&mut c, &b, "work start").await;
    expect_text(&mut c, &b, "GOT: work start").await;
    for _ in 0..60 {
        if inbox(&h, &a).contains("finished its turn") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    tokio::time::sleep(Duration::from_secs(4)).await;
    let all = inbox(&h, &b);
    assert_eq!(
        all.matches("finished its turn").count(),
        1,
        "the turn a notice caused is not reported back: {all}"
    );
}
