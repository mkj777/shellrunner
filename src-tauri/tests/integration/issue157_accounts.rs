#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::io::{Read, Write};
use std::time::Duration;

const TWO: [&str; 2] = [".claude", ".claude2"];

fn starts_of(h: &Host, tab: &str) -> Vec<Value> {
    let calls = h.claude_calls();
    calls.into_iter().filter(|c| c["pane"] == tab).collect()
}

fn on(call: &Value, account: &str) -> bool {
    call["config"].as_str().unwrap_or("").ends_with(account)
}

/// A session the user opened, on `.claude`, that has had a prompt.
async fn own(h: &Host, c: &mut Client) -> String {
    let made = c
        .request(
            "workspace.create",
            json!({"cwd": h.work(), "account": ".claude"}),
        )
        .await
        .unwrap();
    let tab = made["tab"].as_str().unwrap().to_string();
    expect_text(c, &tab, "> ").await;
    type_line(c, &tab, "claude").await;
    expect_text(c, &tab, "FAKE CLAUDE READY").await;
    idle(c, &tab).await;
    tab
}

fn moved_to(h: &Host, by: &str, agent: &str, account: &str) -> String {
    let args = json!({"agent": agent, "action": "switch", "account": account});
    h.tool(by, "control_agent", args)
}

/// Waits until the agent runs on its new account, and returns its first and its second start.
async fn moved(h: &Host, c: &mut Client, tab: &str) -> (Value, Value) {
    let there = || starts_of(h, tab).len() > 1;
    assert!(eventually(there).await, "it did not move\n{}", h.log());
    until(c, "moved and idle", |s| {
        s["tabs"][tab]["switching"].is_null() && s["tabs"][tab]["status"] == "idle"
    })
    .await;
    let starts = starts_of(h, tab);
    assert_eq!(starts.len(), 2, "{starts:#?}");
    (starts[0].clone(), starts[1].clone())
}

/// It is the same session with the same options, and nobody told it to go on.
fn same_but_account(first: &Value, second: &Value) {
    assert!(on(first, ".claude") && on(second, ".claude2"), "{second}");
    assert_eq!(first["cwd"], second["cwd"]);
    assert_eq!(second["args"][0], "--resume");
    let args = second["args"].to_string();
    assert!(!args.contains("[shellrunner]"), "{args}");
}

/// A stand-in for the limits: the second account is full.
fn second_is_full() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/usage", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let used = match String::from_utf8_lossy(&buf[..n]).contains("full-token") {
                true => 100.0,
                false => 5.0,
            };
            let body =
                json!({"five_hour": {"utilization": used, "resets_at": "2099-01-01T00:00:00Z"},
                "seven_day": {"utilization": 1.0, "resets_at": "2099-01-05T00:00:00Z"}})
                .to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    url
}

#[tokio::test]
async fn a_task_runs_on_the_account_it_was_given() {
    let (h, mut c, repo) = host_of(&[".claude", ".claude2", ".claude3"], &[]).await;
    c.request(
        "account.set",
        json!({"account": ".claude3", "name": "Team"}),
    )
    .await
    .unwrap();
    for (title, named, folder, name) in [
        ("One", "Claude 1", ".claude", "Claude 1"),
        ("Two", "claude 2", ".claude2", "Claude 2"),
        ("Three", "Team", ".claude3", "Team"),
        ("By folder", "Claude 3", ".claude3", "Team"),
    ] {
        let args = json!({"title": title, "task": "Do it.", "project": repo, "account": named});
        let (said, error) = from_desktop(&h, "start_task", args);
        assert!(
            !error && said.ends_with(&format!("with the account {name}.")),
            "{said}"
        );
        let task = task_until(&mut c, title, "an agent", |t| t["agent"].is_string()).await;
        let tab = task["agent"].as_str().unwrap().to_string();
        idle(&mut c, &tab).await;
        assert!(on(&starts_of(&h, &tab)[0], folder), "{title}");
    }

    let args = json!({"title": "Four", "task": "Do it.", "project": repo, "account": "Claude 9"});
    let (said, error) = from_desktop(&h, "start_task", args);
    assert!(error, "{said}");
    for part in [
        "no Claude account called \"Claude 9\"",
        "Team",
        "Nothing was started",
    ] {
        assert!(said.contains(part), "{said}");
    }
    assert!(tasks(&mut c).await.iter().all(|t| t["title"] != "Four"));

    let args = json!({"title": "Five", "task": "Do it.", "project": repo});
    let (said, error) = from_desktop(&h, "start_task", args);
    let task = task_until(&mut c, "Five", "an agent", |t| t["agent"].is_string()).await;
    let picked = task["account"].as_str().unwrap();
    let picked = format!("with the account {picked}, the Claude account with the most room.");
    assert!(!error && said.ends_with(&picked), "{said}");
    until(&mut c, "each new task on top", |s| {
        let names: Vec<&str> = s["workspaces"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|w| w["name"].as_str())
            .collect();
        names.starts_with(&["Five", "By folder", "Three", "Two", "One"])
    })
    .await;
}

#[tokio::test]
async fn a_full_account_is_refused_and_everybody_stays() {
    let mut h = Host::dirs().env("SHELLRUNNER_USAGE_URL", &second_is_full());
    for account in TWO {
        h.claude_account(account);
    }
    let login = h.home().join(".claude2/.credentials.json");
    let text = std::fs::read_to_string(&login).unwrap();
    std::fs::write(&login, text.replace("test-token", "full-token")).unwrap();
    h.fake_claude();
    let repo = prepared(&h);
    let gh = h.bin().join("gh.cmd");
    h.set_env("SHELLRUNNER_GH", &gh.to_string_lossy());
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    until(&mut c, "the limits", |s| {
        s["usage"][".claude2"]["fiveHour"]["utilization"] == 100.0
    })
    .await;

    let args = json!({"title": "Snooze", "task": "Do it.", "project": repo, "account": "Claude 2"});
    let (said, error) = from_desktop(&h, "start_task", args);
    assert!(
        error && said.contains("Claude 2 is at its usage limit"),
        "{said}"
    );
    assert!(said.contains("Nothing was started"), "{said}");
    assert!(tasks(&mut c).await.is_empty());

    let tab = handed_out(&h, &mut c, "Snooze", &repo).await;
    for said in [
        moved_to(&h, "claude-desktop", &tab, "Claude 2"),
        h.tool(&tab, "hand_over", json!({"account": "Claude 2"})),
        from_desktop(
            &h,
            "control_agent",
            json!({"agent": tab, "action": "switch", "account": "Claude 2"}),
        )
        .0,
    ] {
        assert!(said.contains("Claude 2 is at its usage limit"), "{said}");
        assert!(said.contains("stays on Claude 1"), "{said}");
    }
    let said = h.tool(&tab, "hand_over", json!({"account": "Claude 9"}));
    assert!(said.contains("no account called \"Claude 9\""), "{said}");
    let said = h.tool(&tab, "hand_over", json!({"account": "Claude 1"}));
    assert!(said.contains("already runs on Claude 1"), "{said}");
    let_pass(Duration::from_secs(4)).await;
    assert_eq!(starts_of(&h, &tab).len(), 1);
}

#[tokio::test]
async fn a_resting_agent_moves_and_keeps_all_but_its_account() {
    let (h, mut c, repo) = host_of(&TWO, &[]).await;
    let asked = json!({"model": "opus", "effort": "high", "account": "Claude 1"});
    let tab = handed_out_with(&h, &mut c, "Snooze", &repo, asked).await;
    let args = json!({"agent": tab, "action": "switch", "account": "Claude 2"});
    let (said, error) = from_desktop(&h, "control_agent", args);
    assert!(!error && said.contains("goes on on Claude 2 now"), "{said}");
    let note = json!({"task": "Snooze", "note": "the footer too"});
    let (said, error) = from_desktop(&h, "add_note", note);
    assert!(!error, "{said}");
    let (first, second) = moved(&h, &mut c, &tab).await;
    same_but_account(&first, &second);
    let kept = second["args"].to_string();
    for part in ["\"opus\"", "\"high\"", "--strict-mcp-config", "\"auto\""] {
        assert!(kept.contains(part), "{part}: {kept}");
    }
    let read = || h.prompt_context().contains("the footer too");
    assert!(eventually(read).await, "the note got lost in the move");
}

#[tokio::test]
async fn a_session_without_a_prompt_moves_too() {
    let (h, mut c, _) = host_of(&TWO, &[]).await;
    std::fs::write(h.home().join("fake-claude-unwritten"), "").unwrap();
    let mine = own(&h, &mut c).await;
    let users = own(&h, &mut c).await;
    assert!(moved_to(&h, &mine, &users, "Claude 2").contains("was asked"));
    c.request("term.switchask", json!({"tab": users, "switch": true}))
        .await
        .unwrap();
    let (_, second) = moved(&h, &mut c, &users).await;
    assert!(on(&second, ".claude2"));
    assert!(!second["args"].to_string().contains("--resume"), "{second}");
}

#[tokio::test]
async fn a_working_agent_ends_its_turn_before_it_moves() {
    let (h, mut c, repo) = host_of(&TWO, &[]).await;
    let asked = json!({"account": "Claude 1"});
    let tab = handed_out_with(&h, &mut c, "Snooze", &repo, asked).await;
    let hook = |name: &str| {
        assert_eq!(starts_of(&h, &tab).len(), 1, "it moved within its turn");
        let (session, transcript, cwd) = session_of(&h, &tab);
        let data = json!({"hook_event_name": name, "session_id": session, "transcript_path": transcript,
            "cwd": cwd, "notification_type": "permission_prompt",
            "message": "Claude needs your permission to use Bash"});
        h.helper(&["hook"], &tab, &data.to_string());
    };
    for (event, status) in [("UserPromptSubmit", "working"), ("Notification", "asking")] {
        hook(event);
        until(&mut c, status, |s| s["tabs"][&tab]["status"] == status).await;
        if status == "working" {
            let args = json!({"agent": tab, "action": "switch", "account": "Claude 2"});
            let (said, _) = from_desktop(&h, "control_agent", args);
            assert!(said.contains("once its turn has ended"), "{said}");
        }
        let_pass(Duration::from_secs(4)).await;
        assert!(!text(&mut c, &tab).await.contains("/exit"), "{status}");
    }
    hook("Stop");
    let (first, second) = moved(&h, &mut c, &tab).await;
    same_but_account(&first, &second);
}

/// Session, transcript and folder of the agent in `tab`, as the bus has them.
fn session_of(h: &Host, tab: &str) -> (Value, Value, Value) {
    let file = h.data().join("bus-dev/panes").join(format!("{tab}.json"));
    let pane: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    (
        pane["session_id"].clone(),
        pane["transcript"].clone(),
        pane["cwd"].clone(),
    )
}

#[tokio::test]
async fn a_sleeping_agent_stays_asleep_and_wakes_on_the_named_account() {
    let (h, mut c, repo) = host_of(&TWO, &[]).await;
    let asked = json!({"account": "Claude 1"});
    let tab = handed_out_with(&h, &mut c, "Snooze", &repo, asked).await;
    let control = |action: &str| {
        let args = json!({"agent": tab, "action": action, "account": "Claude 2"});
        from_desktop(&h, "control_agent", args).0
    };
    let said = control("sleep");
    assert!(said.contains("sleeps"), "{said}");
    let said = control("switch");
    assert!(said.contains("wakes on Claude 2"), "{said}");
    let s = until(&mut c, "the account", |s| {
        s["tabs"][&tab]["account"] == ".claude2"
    })
    .await;
    assert!(s["tabs"][&tab]["status"].is_null(), "{}", s["tabs"][&tab]);
    let_pass(Duration::from_secs(2)).await;
    assert_eq!(starts_of(&h, &tab).len(), 1, "it was not started for that");

    c.request("term.attach", json!({"tab": tab, "cols": 120, "rows": 30}))
        .await
        .unwrap();
    let (first, second) = moved(&h, &mut c, &tab).await;
    same_but_account(&first, &second);
}

#[tokio::test]
async fn an_agent_moves_itself_and_goes_on_there() {
    let (h, mut c, _) = host_of(&TWO, &[]).await;
    let mine = own(&h, &mut c).await;
    let asked = json!({"account": "Claude 2", "note": "the footer is open"});
    let said = h.tool(&mine, "hand_over", asked);
    assert!(said.contains("continues on Claude 2"), "{said}");
    let (_, second) = moved(&h, &mut c, &mine).await;
    assert!(on(&second, ".claude2"));
    let args = second["args"].to_string();
    assert!(
        args.contains("Pick up the task") && args.contains("the footer is open"),
        "{args}"
    );
}

#[tokio::test]
async fn a_session_of_the_user_moves_only_after_a_yes() {
    let (h, mut c, _) = host_of(&TWO, &[]).await;
    let mine = own(&h, &mut c).await;
    let users = own(&h, &mut c).await;
    let ask = || moved_to(&h, &mine, &users, "Claude 2");

    assert!(ask().contains("was asked"));
    until(&mut c, "the question", |s| {
        s["tabs"][&users]["switchAsked"] == "Claude 2"
    })
    .await;
    c.request("term.switchask", json!({"tab": users}))
        .await
        .unwrap();
    until(&mut c, "no question", |s| {
        s["tabs"][&users]["switchAsked"].is_null()
    })
    .await;
    let late = c
        .request("term.switchask", json!({"tab": users, "switch": true}))
        .await;
    assert!(late.is_err(), "nobody asks any more");
    let_pass(Duration::from_secs(3)).await;
    assert_eq!(starts_of(&h, &users).len(), 1);

    assert!(ask().contains("was asked"));
    c.request("term.switchask", json!({"tab": users, "switch": true}))
        .await
        .unwrap();
    let (first, second) = moved(&h, &mut c, &users).await;
    same_but_account(&first, &second);
    let s = state(&mut c).await;
    assert!(s["tabs"][&users]["switchAsked"].is_null());
    assert_eq!(starts_of(&h, &mine).len(), 1);
}
