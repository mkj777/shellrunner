#![cfg(windows)]

mod common;

use common::tasks::*;
use common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What the desktop app hears from a call that must work.
fn heard(h: &Host, name: &str, args: Value) -> String {
    let (said, error) = from_desktop(h, name, args);
    assert!(!error, "{name}: {said}");
    said
}

/// What the desktop app hears from a call that must be refused.
fn refused(h: &Host, name: &str, args: Value) -> String {
    let (said, error) = from_desktop(h, name, args);
    assert!(error, "{name}: {said}");
    said
}

async fn gone(c: &mut Client, tab: &str) {
    until(c, "the agent's terminal is closed", |s| {
        s["tabs"].get(tab).is_none()
    })
    .await;
}

/// The agent of the task, once it is idle.
async fn agent_of(c: &mut Client, title: &str) -> (String, Value) {
    let t = task_until(c, title, "an agent", |t| t["agent"].is_string()).await;
    let tab = t["agent"].as_str().unwrap().to_string();
    idle(c, &tab).await;
    (tab, t)
}

fn task(title: &str, repo: &Path) -> Value {
    json!({"title": title, "task": "Do it and show that it works.", "project": repo})
}

fn finish(h: &Host, tab: &str, summary: &str, verified: &str) -> String {
    h.tool(
        tab,
        "finish_task",
        json!({"summary": summary, "decided": "Tomorrow means 8:00.", "verified": verified}),
    )
}

#[tokio::test]
async fn a_finished_agent_closes_its_merged_worktree_goes_and_its_conversation_stays() {
    let (h, mut c, repo) = host().await;
    let (_, mine) = workspace(&h, &mut c).await;
    heard(&h, "start_task", task("Snooze", &repo));
    let (tab, t) = agent_of(&mut c, "Snooze").await;
    let worktree = PathBuf::from(t["worktree"].as_str().unwrap());
    assert!(worktree.is_dir());
    let said = finish(&h, &tab, "Nothing had to change.", "Read the code.");
    assert!(said.contains("done"), "{said}");
    gone(&mut c, &tab).await;
    let end = std::time::Instant::now() + Duration::from_secs(30);
    while worktree.exists() {
        assert!(std::time::Instant::now() < end, "the worktree stayed");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(!git(&repo, &["branch", "--list", "task/snooze-t1"]).is_empty());
    task_until(&mut c, "Snooze", "closed", |t| t["closed"] == true).await;
    assert!(state(&mut c).await["tabs"].get(&mine).is_some());

    let opened = c
        .request("tasks.open", json!({"task": "Snooze"}))
        .await
        .unwrap();
    let again = opened["tab"].as_str().unwrap().to_string();
    idle(&mut c, &again).await;
    let calls = h.claude_calls();
    let resumed = calls.iter().rfind(|c| c["pane"] == again.as_str()).unwrap();
    assert!(
        resumed["args"].to_string().contains("--resume"),
        "{resumed}"
    );
    assert!(worktree.is_dir());

    heard(&h, "start_task", task("Half done", &repo));
    let (tab, t) = agent_of(&mut c, "Half done").await;
    let worktree = PathBuf::from(t["worktree"].as_str().unwrap());
    std::fs::write(worktree.join("new.txt"), "n").unwrap();
    c.request("tab.close", json!({"tab": tab})).await.unwrap();
    let t = task_until(&mut c, "Half done", "kept", |t| {
        t["note"]
            .as_str()
            .is_some_and(|n| n.contains("Its worktree stays"))
    })
    .await;
    assert!(
        t["note"].as_str().unwrap().contains("uncommitted files"),
        "{t}"
    );
    assert!(worktree.join("new.txt").exists());
}

#[tokio::test]
async fn the_chat_hears_what_happened_answers_adds_follows_and_stops() {
    let (h, mut c, repo) = host().await;
    let (_, mine) = workspace(&h, &mut c).await;
    heard(&h, "start_task", task("Which inbox", &repo));
    let (tab, _) = agent_of(&mut c, "Which inbox").await;
    h.tool(
        &tab,
        "ask_user",
        json!({"question": "Work or home inbox?", "options": ["work", "home"]}),
    );
    let said = heard(&h, "tasks", json!({}));
    for part in [
        "1 task needs you.",
        "\"Which inbox\" in app",
        "Work or home inbox?",
        "work or home.",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(!said.contains("T1") && !said.contains(":\\"), "{said}");

    let answer = json!({"task": "Which inbox", "answer": "work"});
    let said = h.tool(&tab, "answer_task", answer.clone());
    assert!(said.contains("not for a task agent"), "{said}");
    assert_eq!(
        task_until(&mut c, "Which inbox", "", |_| true).await["state"],
        "needs you"
    );

    idle(&mut c, &tab).await;
    c.request("term.sleepask", json!({"tab": tab, "sleep": true}))
        .await
        .unwrap();
    let end = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        let list = h.tool(&mine, "list_agents", json!({}));
        if list.contains("\"asleep\"") {
            break;
        }
        assert!(std::time::Instant::now() < end, "never asleep: {list}");
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    let said = heard(&h, "answer_task", answer.clone());
    assert!(said.contains("has your answer"), "{said}");
    let told = || {
        h.prompt_context()
            .contains("The user answers your question")
    };
    assert!(eventually(30, told).await, "{}", h.prompt_context());
    let said = refused(&h, "answer_task", answer);
    assert!(said.contains("does not wait"), "{said}");

    idle(&mut c, &tab).await;
    let said = heard(
        &h,
        "add_note",
        json!({"task": "Which inbox", "note": "Only the newest mails."}),
    );
    assert!(said.contains("next step"), "{said}");
    let added = || h.prompt_context().contains("Only the newest mails.");
    assert!(eventually(30, added).await, "{}", h.prompt_context());

    idle(&mut c, &tab).await;
    finish(&h, &tab, "It is the work inbox.", "Read the config.");
    gone(&mut c, &tab).await;
    let said = heard(&h, "tasks", json!({}));
    for part in ["Finished since you last asked:", "It is the work inbox."] {
        assert!(said.contains(part), "{part}: {said}");
    }
    let said = heard(&h, "tasks", json!({}));
    assert_eq!(said, "Nothing needs you, nothing is new and nothing runs.");
    let said = heard(&h, "tasks", json!({"task": "Which inbox"}));
    assert!(said.contains("It was checked like this"), "{said}");

    let mut next = task("Answer the mails", &repo);
    next["follows"] = json!("Nothing like it");
    assert!(refused(&h, "start_task", next.clone()).contains("no task called"));
    next["follows"] = json!("Which inbox");
    heard(&h, "start_task", next);
    let (tab, t) = agent_of(&mut c, "Answer the mails").await;
    assert_eq!(t["follows"], "Which inbox");
    let started = std::fs::read_to_string(h.context_log_path()).unwrap();
    for part in [
        "This follows the earlier task",
        "Its result: It is the work inbox.",
        "Tomorrow means 8:00.",
    ] {
        assert!(started.contains(part), "{part}: {started}");
    }

    let stop = json!({"task": "Answer the mails"});
    let said = heard(&h, "stop_task", stop.clone());
    assert!(said.contains("is stopped"), "{said}");
    gone(&mut c, &tab).await;
    let t = task_until(&mut c, "Answer the mails", "stopped", |t| {
        t["state"] == "stopped" && t["closed"] == true
    })
    .await;
    assert_eq!(t["note"], "The user stopped it.");
    assert!(Path::new(t["worktree"].as_str().unwrap()).is_dir());
    assert!(!git(&repo, &["branch", "--list", "task/answer-the-mails-t2"]).is_empty());
    let note = json!({"task": "Answer the mails", "note": "x"});
    assert!(refused(&h, "add_note", note).contains("not being worked on"));
    assert!(refused(&h, "stop_task", stop).contains("over already"));
}
