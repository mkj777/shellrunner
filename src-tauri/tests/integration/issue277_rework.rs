#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::path::{Path, PathBuf};
use std::time::Duration;

const URL: &str = "https://github.com/o/app/pull/7";

/// GitHub has one open pull request, whose newest commit `head` has the check `test`, or a conflict
/// and no result of it if that is its `conclusion`; with `running`, a workflow on it goes on.
fn on_github(h: &Host, draft: bool, head: &str, conclusion: &str, running: bool) {
    behind(h, draft, head, conclusion, running, false);
}

/// The same; with `front`, another one that changes the same file is about to be merged.
fn behind(h: &Host, draft: bool, head: &str, conclusion: &str, running: bool, front: bool) {
    let pr = json!({"number": 7, "url": URL, "state": "OPEN", "isDraft": draft,
        "headRefOid": head, "isCrossRepository": false});
    put(&h.bin().join("gh-pr.json"), &json!([pr]).to_string());
    let (conclusion, mergeable) = match conclusion {
        "CONFLICT" => ("CANCELLED", "CONFLICTING"),
        other => (other, "MERGEABLE"),
    };
    let suite = json!({"status": "IN_PROGRESS", "workflowRun": {"workflow": {"name": "Review"}}});
    let suites: Vec<Value> = running.then_some(suite).into_iter().collect();
    let check = json!({"__typename": "CheckRun", "name": "test", "status": "COMPLETED",
        "conclusion": conclusion, "startedAt": "2026-12-28T17:00:00Z",
        "completedAt": "2026-12-28T17:09:00Z",
        "checkSuite": {"workflowRun": {"workflow": {"name": "CI"}}}});
    let open = json!({"number": 7, "mergeable": mergeable, "baseRefName": "main",
        "commits": {"nodes": [{"commit": {"oid": head, "checkSuites": {"nodes": suites},
            "statusCheckRollup": {"contexts": {"nodes": [check]}}}}]},
        "earlier": {"nodes": []}});
    let listed = |number: u64, mergeable: &str| {
        json!({"number": number, "url": URL.replace('7', &number.to_string()), "isDraft": false,
            "mergeable": mergeable, "headRefOid": head, "baseRefName": "main",
            "labels": {"nodes": [{"name": "auto-merge"}]},
            "files": {"nodes": [{"path": "menu.ts"}]}})
    };
    let mut line = vec![listed(7, mergeable)];
    line.extend(front.then(|| listed(5, "MERGEABLE")));
    let answer = json!({"data": {"r0": {"defaultBranchRef": {"name": "main"},
        "line": {"nodes": line},
        "b0": {"nodes": [pr]}, "o0": {"nodes": [open]}}}});
    put(&h.bin().join("gh-graphql.json"), &answer.to_string());
}

/// With `fresh` seconds as the pause after which a fresh agent goes on.
async fn host_after(fresh: &str) -> (Host, Client, PathBuf) {
    host_with(&[
        ("SHELLRUNNER_PULL_REQUEST_SECS", "1"),
        ("SHELLRUNNER_CHECKS_QUIET_SECS", "1"),
        ("SHELLRUNNER_FRESH_SECS", fresh),
    ])
    .await
}

fn hand_in(h: &Host, tab: &str) {
    let result = json!({"summary": "It works.", "decided": "", "verified": "Ran it."});
    let said = h.tool(tab, "finish_task", result);
    assert!(said.contains("Handed in"), "{said}");
}

fn starts(h: &Host, worktree: &Path) -> Vec<Value> {
    let calls = h.claude_calls().into_iter();
    calls
        .filter(|c| Path::new(c["cwd"].as_str().unwrap()) == worktree)
        .collect()
}

fn resumed(call: &Value) -> bool {
    call["args"].to_string().contains("--resume")
}

/// Waits until a fresh agent works on the task and returns the task.
async fn fresh(h: &Host, c: &mut Client, title: &str, worktree: &Path, nth: usize) -> Value {
    let started = || starts(h, worktree).len() == nth;
    assert!(eventually(started).await, "{:#?}", h.claude_calls());
    assert!(!resumed(&starts(h, worktree)[nth - 1]));
    let t = task_until(c, title, "a fresh agent", |t| {
        t["state"] == "working" && t["agent"].is_string()
    })
    .await;
    idle(c, t["agent"].as_str().unwrap()).await;
    t
}

#[tokio::test]
async fn red_checks_after_a_long_pause_go_to_fresh_agents_until_the_user_is_asked() {
    let (mut h, mut c, repo) = host_after("0").await;
    let tab = handed_out(&h, &mut c, "Redden", &repo).await;
    let t = task_until(&mut c, "Redden", "a worktree", |t| {
        t["worktree"].is_string()
    })
    .await;
    let worktree = PathBuf::from(t["worktree"].as_str().unwrap());
    on_github(&h, true, "aaa", "SUCCESS", false);
    hand_in(&h, &tab);
    std::fs::write(worktree.join("half.txt"), "not pushed").unwrap();

    on_github(&h, true, "bbb", "FAILURE", false);
    let t = fresh(&h, &mut c, "Redden", &worktree, 2).await;
    assert_eq!(t["agent"], tab.as_str(), "it takes the same terminal");
    assert_eq!(
        (&t["id"], &t["branch"]),
        (&json!("T1"), &json!("task/redden-t1"))
    );
    assert!(worktree.join("half.txt").is_file());
    let told = context_with(&h, &["at commit bbb", "You go on with work"]).await;
    for part in ["at commit bbb", URL, "never open a second one"] {
        assert!(told.contains(part), "{part}: {told}");
    }
    assert!(!h.prompt_context().contains("at commit bbb"));
    assert_eq!(tasks(&mut c).await.len(), 1);
    hand_in(&h, &tab);

    drop(c);
    h.reboot();
    h.run();
    let mut c = h.connect().await;
    asked(&h, 2).await;
    let_pass(Duration::from_secs(3)).await;
    assert_eq!(starts(&h, &worktree).len(), 2, "told of a commit twice");

    behind(&h, false, "ccc", "CONFLICT", false, true);
    until(&mut c, "it waits for the merge of another", |s| {
        let mut all = s["workspaces"].as_array().unwrap().iter();
        let front = |w: &Value| w["pullRequest"]["waitsFor"].clone();
        all.any(|w| front(w)["number"] == 5 && front(w)["files"] == json!(["menu.ts"]))
    })
    .await;
    asked(&h, 2).await;
    let_pass(Duration::from_secs(3)).await;
    assert_eq!(starts(&h, &worktree).len(), 2, "it is not its turn");
    on_github(&h, false, "ccc", "CONFLICT", false);
    fresh(&h, &mut c, "Redden", &worktree, 3).await;
    let told = context_with(&h, &["merge conflict with its target branch `main`"]).await;
    assert!(told.contains("merge conflict"), "{told}");
    hand_in(&h, &tab);
    on_github(&h, false, "ddd", "FAILURE", false);
    fresh(&h, &mut c, "Redden", &worktree, 4).await;
    hand_in(&h, &tab);
    on_github(&h, false, "eee", "FAILURE", false);
    let given_up = |c: &Client| {
        c.events.iter().any(|e| {
            let body = e["data"]["body"].as_str().unwrap_or("");
            e["event"] == "notify" && body.contains("after two tries")
        })
    };
    assert!(c.wait(PATIENCE, given_up).await, "the user never heard");
    assert_eq!(starts(&h, &worktree).len(), 4, "a conflict is no attempt");
}

#[tokio::test]
async fn a_change_reaches_a_closed_agents_pull_request_after_a_restart_and_beside_no_fixer() {
    let (mut h, mut c, repo) = host_after("3600").await;
    let tab = handed_out(&h, &mut c, "Snooze", &repo).await;
    let t = task_until(&mut c, "Snooze", "a worktree", |t| {
        t["worktree"].is_string()
    })
    .await;
    let worktree = PathBuf::from(t["worktree"].as_str().unwrap());
    git(
        &worktree,
        &["commit", "-q", "--allow-empty", "-m", "not pushed"],
    );
    let head = git(&worktree, &["rev-parse", "HEAD"]);
    on_github(&h, false, &head, "SUCCESS", true);
    hand_in(&h, &tab);
    c.request("tab.close", json!({ "tab": tab })).await.unwrap();
    until(&mut c, "its terminal is closed", |s| {
        s["tabs"].get(&tab).is_none()
    })
    .await;
    let removed = ["worktree", "remove", "--force", worktree.to_str().unwrap()];
    let gone = || {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(removed)
            .output();
        out.unwrap().status.success() || !worktree.exists()
    };
    assert!(eventually(gone).await);

    let note = json!({"task": "Snooze", "note": "Make the button blue."});
    let (said, error) = from_desktop(&h, "add_note", note);
    assert!(!error && said.contains("A new agent goes on"), "{said}");
    asked(&h, 3).await;
    assert_eq!(starts(&h, &worktree).len(), 1, "beside a fixer");

    drop(c);
    h.kill();
    h.run();
    let mut c = h.connect().await;
    asked(&h, 3).await;
    assert_eq!(starts(&h, &worktree).len(), 1, "beside a fixer");
    on_github(&h, false, &head, "SUCCESS", false);
    let t = fresh(&h, &mut c, "Snooze", &worktree, 2).await;
    assert_ne!(t["agent"], tab.as_str());
    assert_eq!(git(&worktree, &["rev-parse", "HEAD"]), head);
    let told = context_with(&h, &["Make the button blue."]).await;
    assert_eq!(told.matches("Make the button blue.").count(), 1, "{told}");

    let again = t["agent"].as_str().unwrap();
    hand_in(&h, again);
    let note = json!({"task": "Snooze", "note": "And larger."});
    let (said, error) = from_desktop(&h, "add_note", note);
    assert!(!error && said.contains("next step"), "{said}");
    let told = || h.prompt_context().contains("And larger.");
    assert!(eventually(told).await, "{}", h.prompt_context());
    assert!(starts(&h, &worktree)[2..].iter().all(resumed));
}

#[tokio::test]
async fn an_answer_goes_to_a_fresh_agent_once_the_one_that_asked_is_closed() {
    let (h, mut c, repo) = host_after("3600").await;
    issue(&h, 12, "OPEN", &["autopilot"]);
    let tab = handed_out_with(&h, &mut c, "Inbox", &repo, json!({"issues": [12]})).await;
    let there = "https://github.com/o/app/issues/12#issuecomment-5";
    let question = json!({"question": "Work or home?", "options": [], "comment": there});
    let said = h.tool(&tab, "ask_user", question);
    assert!(said.contains("Work or home?"), "{said}");
    let t = task_until(&mut c, "Inbox", "its question", |t| {
        t["state"] == "needs you"
    })
    .await;
    let worktree = PathBuf::from(t["worktree"].as_str().unwrap());
    c.request("tab.close", json!({ "tab": tab })).await.unwrap();
    task_until(&mut c, "Inbox", "closed", |t| t["closed"] == true).await;

    let answer = json!({"task": "Inbox", "answer": "home"});
    let (said, error) = from_desktop(&h, "answer_task", answer.clone());
    assert!(!error && said.contains("A new agent"), "{said}");
    fresh(&h, &mut c, "Inbox", &worktree, 2).await;
    let parts = ["The user answers: home", "Closes #12", "gh pr ready"];
    let told = context_with(&h, &parts).await;
    assert!(parts.iter().all(|p| told.contains(p)), "{told}");
    let (said, error) = from_desktop(&h, "answer_task", answer);
    assert!(error && said.contains("does not wait"), "{said}");
}
