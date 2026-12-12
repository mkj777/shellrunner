#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use std::time::Duration;

async fn consent(c: &mut shellrunner_lib::proto::Client) {
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
}

async fn claude_in(h: &Host, c: &mut shellrunner_lib::proto::Client) -> (String, String) {
    let (ws, tab) = workspace(h, c).await;
    type_line(c, &tab, "claude").await;
    expect_text(c, &tab, "FAKE CLAUDE READY").await;
    until(c, "agent known", |s| s["tabs"][&tab]["agent"] == "claude").await;
    (ws, tab)
}

fn two_accounts() -> Host {
    let h = Host::dirs();
    h.claude_account(".claude");
    h.claude_account(".claude2");
    h.fake_claude();
    h
}

#[tokio::test]
async fn at_a_limit_the_session_continues_on_the_other_account_with_the_window_closed() {
    let mut h = two_accounts();
    h.run();
    let tab = {
        let mut c = h.connect().await;
        consent(&mut c).await;
        let (_, tab) = claude_in(&h, &mut c).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        type_line(&mut c, &tab, "limit").await;
        tab
    };
    let end = std::time::Instant::now() + Duration::from_secs(90);
    while h.claude_calls().len() < 2 {
        assert!(std::time::Instant::now() < end, "no handover\n{}", h.log());
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    let calls = h.claude_calls();
    let first_session = calls[0]["args"].to_string();
    assert!(!first_session.contains("--resume"));
    assert_eq!(calls[1]["args"][0], "--resume");
    assert!(calls[1]["config"].as_str().unwrap().ends_with(".claude2"));
    assert_eq!(calls[1]["pane"], tab.as_str(), "same terminal");
}

#[tokio::test]
async fn a_handover_waits_for_unsent_input_and_never_sends_it() {
    let mut h = two_accounts();
    h.run();
    let mut c = h.connect().await;
    consent(&mut c).await;
    let (_, tab) = claude_in(&h, &mut c).await;
    type_line(&mut c, &tab, "limit").await;
    expect_text(&mut c, &tab, "LIMIT HIT").await;
    c.request(
        "term.input",
        json!({"tab": tab, "data": "half a thought", "user": true}),
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(h.claude_calls().len(), 1, "waits while the draft is there");
    assert!(!text(&mut c, &tab).await.contains("/exit"));
}

#[tokio::test]
async fn an_account_that_may_not_take_over_is_left_out() {
    let mut h = two_accounts();
    h.codex_account(".codex");
    h.run();
    let mut c = h.connect().await;
    consent(&mut c).await;
    c.request(
        "account.set",
        json!({"account": ".claude2", "takesOver": false}),
    )
    .await
    .unwrap();
    let (_, tab) = claude_in(&h, &mut c).await;
    type_line(&mut c, &tab, "limit").await;
    assert!(
        c.wait(Duration::from_secs(20), |c| c
            .events
            .iter()
            .any(
                |e| e["event"] == "notify" && e["data"]["title"] == "No account left"
            ))
        .await
    );
    assert_eq!(h.claude_calls().len(), 1);
}

#[tokio::test]
async fn agents_find_each_other_and_an_idle_one_is_woken() {
    let mut h = two_accounts();
    h.run();
    let mut c = h.connect().await;
    consent(&mut c).await;
    let (ws_a, a) = claude_in(&h, &mut c).await;
    c.request(
        "workspace.rename",
        json!({"workspace": ws_a, "name": "api"}),
    )
    .await
    .unwrap();
    let (_, b) = claude_in(&h, &mut c).await;
    until(&mut c, "idle", |s| s["tabs"][&b]["status"] == "idle").await;

    let list: Value = serde_json::from_str(&h.tool(&b, "list_agents", json!({}))).unwrap();
    assert_eq!(list["others"][0]["id"], a.as_str());
    assert_eq!(list["others"][0]["workspace"], "api");
    assert_eq!(list["others"][0]["status"], "idle");

    let sent = h.tool(&a, "send_message", json!({"to": b, "message": "ping-42"}));
    assert!(sent.starts_with("Sent to"), "{sent}");
    expect_text(&mut c, &b, "New message from api").await;
    assert!(c
        .events
        .iter()
        .any(|e| e["event"] == "message" && e["data"]["text"] == "ping-42"));

    let transcript = h.tool(&b, "read_agent_transcript", json!({"agent": a}));
    assert!(transcript.contains("hello from the fake"), "{transcript}");
}

#[tokio::test]
async fn a_message_waits_while_the_user_is_typing() {
    let mut h = two_accounts();
    h.run();
    let mut c = h.connect().await;
    consent(&mut c).await;
    let (_, a) = claude_in(&h, &mut c).await;
    let (_, b) = claude_in(&h, &mut c).await;
    until(&mut c, "idle", |s| s["tabs"][&b]["status"] == "idle").await;
    c.request(
        "term.input",
        json!({"tab": b, "data": "my draft", "user": true}),
    )
    .await
    .unwrap();
    h.tool(&a, "send_message", json!({"to": b, "message": "later"}));
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!text(&mut c, &b).await.contains("New message"));
    assert!(h.tool(&b, "read_messages", json!({})).contains("later"));
}

#[tokio::test]
async fn everything_comes_back_after_a_restart_and_waits_for_the_user() {
    let mut h = two_accounts();
    h.run();
    let (tab, session) = {
        let mut c = h.connect().await;
        consent(&mut c).await;
        let made = c
            .request(
                "workspace.create",
                json!({"cwd": h.work(), "account": ".claude2"}),
            )
            .await
            .unwrap();
        let tab = made["tab"].as_str().unwrap().to_string();
        expect_text(&mut c, &tab, "> ").await;
        type_line(&mut c, &tab, "claude").await;
        let out = expect_text(&mut c, &tab, "FAKE CLAUDE READY").await;
        let session = out
            .split("FAKE CLAUDE READY ")
            .nth(1)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .to_string();
        until(&mut c, "agent saved", |s| {
            s["tabs"][&tab]["agent"] == "claude"
        })
        .await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        (tab, session)
    };
    h.reboot();
    h.run();
    let end = std::time::Instant::now() + Duration::from_secs(60);
    while h.claude_calls().len() < 2 {
        assert!(std::time::Instant::now() < end, "not resumed\n{}", h.log());
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    let call = h.claude_calls()[1].clone();
    assert_eq!(call["args"], json!(["--resume", session]), "no prompt");
    assert_eq!(call["pane"], tab.as_str());
    assert!(call["config"].as_str().unwrap().ends_with(".claude2"));
}

#[tokio::test]
async fn a_session_that_cannot_be_resumed_leaves_a_shell_and_says_why() {
    let mut h = two_accounts();
    h.run();
    let tab = {
        let mut c = h.connect().await;
        consent(&mut c).await;
        let (_, tab) = claude_in(&h, &mut c).await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        tab
    };
    h.reboot();
    std::fs::remove_dir_all(h.home().join(".claude/projects")).unwrap();
    h.run();
    let mut c = h.connect().await;
    expect_text(&mut c, &tab, "could not resume").await;
    expect_text(&mut c, &tab, "> ").await;
    assert_eq!(h.claude_calls().len(), 1);
}

#[tokio::test]
async fn a_session_without_a_conversation_does_not_replace_the_last_one() {
    let mut h = two_accounts();
    h.run();
    let tab = {
        let mut c = h.connect().await;
        consent(&mut c).await;
        let (_, tab) = claude_in(&h, &mut c).await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        type_line(&mut c, &tab, "picker").await;
        expect_text(&mut c, &tab, "PICKER OPEN").await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        tab
    };
    let first = first_session(&h);
    h.reboot();
    h.run();
    let mut c = h.connect().await;
    expect_text(&mut c, &tab, "FAKE CLAUDE READY").await;
    assert_eq!(h.claude_calls()[1]["args"], json!(["--resume", first]));
    assert!(!text(&mut c, &tab).await.contains("could not resume"));
}

#[tokio::test]
async fn a_claude_that_never_had_a_conversation_starts_anew() {
    let mut h = two_accounts();
    std::fs::write(h.home().join("fake-claude-unwritten"), "").unwrap();
    h.run();
    let tab = {
        let mut c = h.connect().await;
        consent(&mut c).await;
        let (_, tab) = claude_in(&h, &mut c).await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        tab
    };
    h.reboot();
    h.run();
    let mut c = h.connect().await;
    expect_text(&mut c, &tab, "FAKE CLAUDE READY").await;
    assert_eq!(h.claude_calls()[1]["args"], json!([]));
    assert!(!text(&mut c, &tab).await.contains("could not resume"));
}

fn first_session(h: &Host) -> String {
    let projects = h.home().join(".claude/projects");
    let folder = std::fs::read_dir(projects)
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    let file = std::fs::read_dir(folder.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    file.path()
        .file_stem()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

#[tokio::test]
async fn an_agent_the_user_ended_is_not_resumed() {
    let mut h = two_accounts();
    h.run();
    let tab = {
        let mut c = h.connect().await;
        consent(&mut c).await;
        let (_, tab) = claude_in(&h, &mut c).await;
        type_line(&mut c, &tab, "/exit").await;
        until(&mut c, "ended", |s| s["tabs"][&tab]["agent"].is_null()).await;
        tokio::time::sleep(Duration::from_secs(5)).await;
        tab
    };
    h.reboot();
    h.run();
    let mut c = h.connect().await;
    expect_text(&mut c, &tab, "> ").await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(h.claude_calls().len(), 1);
}

#[tokio::test]
async fn claude_gives_codex_a_task_and_is_told_when_it_ends() {
    use std::io::Write;
    let h = Host::start();
    h.fake_codex();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    let folder = h.work().to_string_lossy().into_owned();

    let mut server = h.mcp(&tab);
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "codex_start", "arguments": {"task": "draw a cat", "folder": folder}}});
    writeln!(server.stdin.as_mut().unwrap(), "{call}").unwrap();
    let told = |c: &shellrunner_lib::proto::Client| {
        c.events.iter().any(|e| {
            e["event"] == "message"
                && e["data"]["text"]
                    .as_str()
                    .is_some_and(|t| t.contains("is done"))
        })
    };
    assert!(c.wait(Duration::from_secs(30), told).await);
    let text = c
        .events
        .iter()
        .find_map(|e| {
            e["data"]["text"]
                .as_str()
                .filter(|t| t.contains("Codex job"))
        })
        .unwrap()
        .to_string();
    let _ = server.kill();
    let _ = server.wait();

    let job = text.split_whitespace().nth(2).unwrap();
    let result = h.tool(&tab, "codex_result", json!({"job": job, "wait": 10}));
    assert!(result.contains("Done: draw a cat"), "{result}");
    assert!(result.contains("cat.png"), "{result}");
}

#[tokio::test]
async fn a_codex_task_whose_process_dies_counts_as_finished_with_a_reason() {
    let h = Host::start();
    h.fake_codex();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    let folder = h.work().to_string_lossy().into_owned();

    let started = h.tool(
        &tab,
        "codex_start",
        json!({"task": "crash", "folder": folder}),
    );
    let job = started.split_whitespace().nth(2).unwrap();
    let result = h.tool(&tab, "codex_result", json!({"job": job, "wait": 30}));
    assert!(!result.contains("still running"), "{result}");
    assert!(result.contains("without a final message"), "{result}");
    assert!(result.contains("not reachable"), "{result}");
}
