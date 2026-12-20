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

fn task(title: &str, kind: &str, repo: &Path) -> Value {
    json!({"title": title, "task": "Do it and show that it works.", "kind": kind,
        "project": repo})
}

fn finish(h: &Host, tab: &str, summary: &str, verified: &str) -> String {
    h.tool(
        tab,
        "finish_task",
        json!({"summary": summary, "decided": "Tomorrow means 8:00.", "verified": verified}),
    )
}

/// Hands in twice, as a `feature` agent must verify on high in between.
async fn finish_verified(
    h: &Host,
    c: &mut Client,
    tab: &str,
    summary: &str,
    verified: &str,
) -> String {
    let refused = finish(h, tab, summary, verified);
    let _turn = verifies(h, c, tab, &refused).await;
    finish(h, tab, summary, verified)
}

/// What the gate of the account says to a command run in `cwd`.
fn gate(h: &Host, tab: &str, cwd: &str, command: &str) -> String {
    let call = json!({"hook_event_name": "PreToolUse", "cwd": cwd, "tool_name": "Bash",
        "tool_input": {"command": command}});
    h.helper(&["gate"], tab, &call.to_string())
}

fn commit(worktree: &Path, file: &str) -> String {
    std::fs::write(worktree.join(file), file).unwrap();
    git(worktree, &["add", "."]);
    git(worktree, &["commit", "-q", "-m", file]);
    git(worktree, &["rev-parse", "HEAD"])
}

/// Writes one answer of the stand-in for gh.
fn says(h: &Host, file: &str, answer: &Value) {
    std::fs::write(h.bin().join(file), answer.to_string()).unwrap();
}

#[tokio::test]
async fn a_release_is_ordered_on_its_own_and_only_it_tags_and_publishes() {
    let (h, mut c, repo) = host_with(&[
        ("SHELLRUNNER_WATCH_SECS", "0.5"),
        ("GIT_ALLOW_PROTOCOL", "file"),
    ])
    .await;
    git(&repo, &["tag", "v1.0.0"]);
    commit(&repo, "snooze mails");
    git(&repo, &["push", "-q", "origin", "main", "v1.0.0"]);
    // From here on the remote is GitHub's own address, which the gate reads.
    let rewrite = git(&repo, &["config", "--name-only", "--get-regexp", "^url"]);
    git(&repo, &["config", "--unset", &rewrite]);
    let mut release = task("Release app", "feature", &repo);
    release["release"] = json!(true);

    let said = heard(&h, "start_task", release.clone());
    for part in ["Nothing was handed out", "app", "v1.0.0", "snooze mails"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(tasks(&mut c).await.is_empty());

    release["news"] = json!("Mails can be snoozed.");
    let mut looked = release.clone();
    looked["kind"] = json!("lookup");
    assert!(refused(&h, "start_task", looked).contains("not a lookup"));
    let said = heard(&h, "start_task", release.clone());
    assert!(
        said.contains("The release \"Release app\" is starting"),
        "{said}"
    );
    let (tab, t) = agent_of(&mut c, "Release app").await;
    assert_eq!(t["release"], true);
    assert_eq!(t["carries_yes"], true);
    let mut second = release.clone();
    second["title"] = json!("Release again");
    assert!(refused(&h, "start_task", second.clone()).contains("running already"));
    second.as_object_mut().unwrap().remove("news");
    assert!(refused(&h, "start_task", second).contains("running already"));
    let started = std::fs::read_to_string(h.context_log_path()).unwrap();
    for part in [
        "Release this repository",
        "gh release edit <version tag> --draft=false",
        "seen live",
        "Mails can be snoozed.",
    ] {
        assert!(started.contains(part), "{part}: {started}");
    }

    let worktree = t["worktree"].as_str().unwrap().to_string();
    let push = "git push origin v1.1.0";
    let publish = "gh release edit v1.1.0 --draft=false";
    for command in [push, publish] {
        let said = gate(&h, &tab, &worktree, command);
        assert!(said.contains("\"deny\""), "before the merge: {said}");
    }

    idle(&mut c, &tab).await;
    let said = finish(&h, &tab, "Snoozing is out.", "");
    assert!(said.contains("saw the new version live"), "{said}");

    let head = commit(Path::new(&worktree), "version");
    let version = json!([{"number": 3, "url": "https://github.com/o/app/pull/3"}]);
    says(&h, "gh-pr.json", &version);
    says(&h, "gh-seen.json", &merged(&head));
    let said = finish(&h, &tab, "The version is raised.", "");
    assert!(said.contains("Handed in with your pull request"), "{said}");
    let woken = || {
        h.prompt_context()
            .contains("merged your version pull request")
    };
    assert!(eventually(30, woken).await, "{}", h.prompt_context());
    std::fs::remove_file(h.bin().join("gh-pr.json")).unwrap();
    says(&h, "gh-merged-list.json", &version);
    idle(&mut c, &tab).await;

    for command in [push, publish] {
        type_line(&mut c, &tab, &format!("run {command}")).await;
        expect_text(&mut c, &tab, &format!("RAN: {command}")).await;
    }
    let said = gate(&h, &tab, &worktree, push);
    assert!(said.contains("\"allow\""), "{said}");
    for command in [
        "git push origin v1.2.0",
        "gh release edit v1.0.0 --draft=false",
    ] {
        let said = gate(&h, &tab, &worktree, command);
        assert!(said.contains("\"deny\""), "one version only: {said}");
    }
    let said = gate(&h, &tab, &repo.to_string_lossy(), push);
    assert!(said.contains("\"deny\""), "outside its worktree: {said}");
    git(
        &repo,
        &["remote", "add", "other", "https://github.com/x/other.git"],
    );
    let said = gate(&h, &tab, &worktree, push);
    assert!(said.contains("\"deny\""), "a second repository: {said}");
    git(&repo, &["remote", "remove", "other"]);
    // The gate keeps only the start of a long line; what hangs behind it must not ride along.
    let padded = format!("{push}{}; echo more", " ".repeat(2_500));
    let said = gate(&h, &tab, &worktree, &padded);
    assert!(said.contains("\"deny\""), "a long line: {said}");

    heard(&h, "start_task", task("Ordinary", "feature", &repo));
    let (ordinary, _) = agent_of(&mut c, "Ordinary").await;
    type_line(&mut c, &ordinary, &format!("run {push}")).await;
    expect_text(&mut c, &ordinary, &format!("BLOCKED: {push}")).await;
    for command in [
        "gh pr merge 3 --squash",
        "git push origin main",
        "gh release create v1.1.0",
    ] {
        type_line(&mut c, &tab, &format!("run {command}")).await;
        expect_text(&mut c, &tab, &format!("BLOCKED: {command}")).await;
    }

    let published = |draft: bool| json!([{"tagName": "v1.1.0", "isDraft": draft}]);
    let live = "The release page shows 1.1.0.";
    says(&h, "gh-release.json", &published(true));
    idle(&mut c, &tab).await;
    let said = finish(&h, &tab, "Snoozing is out.", live);
    assert!(said.contains("still a draft"), "{said}");
    says(&h, "gh-release.json", &published(false));
    let said = finish(&h, &tab, "Snoozing is out.", live);
    assert!(said.contains("done"), "{said}");
    let t = task_until(&mut c, "Release app", "done", |t| t["state"] == "done").await;
    assert_eq!(t["pull_request"]["number"], 3);
    let notes = t["result"]["notes"].to_string();
    assert!(notes.contains("merged into main"), "{notes}");
}

#[tokio::test]
async fn a_release_without_the_yes_answered_merge_is_only_merged() {
    let (h, mut c, repo) = host_with(&[("SHELLRUNNER_WATCH_SECS", "0.5")]).await;
    let (_, mine) = workspace(&h, &mut c).await;
    let mut args = task("Snooze mails", "feature", &repo);
    args["release"] = json!(true);
    args["news"] = json!("Mails can be snoozed.");
    c.request(
        "tasks.start",
        json!({"pane": mine, "args": args, "settle": true}),
    )
    .await
    .unwrap();
    let (tab, t) = agent_of(&mut c, "Snooze mails").await;
    let worktree = t["worktree"].as_str().unwrap().to_string();
    let head = commit(Path::new(&worktree), "version");
    let open = json!([{"number": 7, "url": "https://github.com/o/app/pull/7"}]);
    says(&h, "gh-pr.json", &open);
    says(&h, "gh-seen.json", &clean(&head));
    says(&h, "gh-merged.json", &merged(&head));
    finish(&h, &tab, "The version is raised.", "");
    task_until(&mut c, "Snooze mails", "the question", |t| {
        t["state"] == "needs you"
    })
    .await;
    let said = heard(
        &h,
        "answer_task",
        json!({"task": "Snooze mails", "answer": "merge"}),
    );
    assert!(said.contains("still wait for your own yes"), "{said}");
    let woken = || {
        h.prompt_context()
            .contains("merged your version pull request")
    };
    assert!(eventually(30, woken).await, "{}", h.prompt_context());
    let rewrite = git(&repo, &["config", "--name-only", "--get-regexp", "^url"]);
    git(&repo, &["config", "--unset", &rewrite]);
    let said = gate(&h, &tab, &worktree, "git push origin v1.1.0");
    assert!(said.contains("\"deny\""), "{said}");
}

#[tokio::test]
async fn a_task_without_the_yes_is_merged_once_the_user_answers_merge() {
    let (h, mut c, repo) = host_with(&[("SHELLRUNNER_WATCH_SECS", "0.5")]).await;
    let (_, mine) = workspace(&h, &mut c).await;
    let args = task("Snooze mails", "feature", &repo);
    c.request(
        "tasks.start",
        json!({"pane": mine, "args": args, "settle": true}),
    )
    .await
    .unwrap();
    let (tab, t) = agent_of(&mut c, "Snooze mails").await;
    assert_eq!(t["carries_yes"], false);
    let head = commit(Path::new(t["worktree"].as_str().unwrap()), "b.txt");
    let open = json!([{"number": 7, "url": "https://github.com/o/app/pull/7"}]);
    says(&h, "gh-pr.json", &open);
    says(&h, "gh-seen.json", &clean(&head));
    says(&h, "gh-merged.json", &merged(&head));
    let said = finish_verified(&h, &mut c, &tab, "Mails can be snoozed.", "Ran it.").await;
    assert!(said.contains("Handed in"), "{said}");
    let t = task_until(&mut c, "Snooze mails", "the question", |t| {
        t["state"] == "needs you"
    })
    .await;
    assert!(
        t["question"]["text"]
            .as_str()
            .unwrap()
            .contains("answer merge"),
        "{t}"
    );

    let merge = json!({"task": "Snooze mails", "answer": "Merge it."});
    let said = h.tool(&mine, "answer_task", merge.clone());
    assert!(said.contains("Only the user does this"), "{said}");
    let said = heard(&h, "answer_task", merge);
    assert!(said.contains("merged as soon as"), "{said}");
    let t = task_until(&mut c, "Snooze mails", "done", |t| t["state"] == "done").await;
    assert_eq!(t["pull_request"]["number"], 7);
    let calls = std::fs::read_to_string(h.bin().join("gh-calls.log")).unwrap();
    assert!(calls.contains("pr merge 7"), "{calls}");
}

#[tokio::test]
async fn a_finished_agent_closes_its_merged_worktree_goes_and_its_conversation_stays() {
    let (h, mut c, repo) = host().await;
    let (_, mine) = workspace(&h, &mut c).await;
    heard(&h, "start_task", task("Snooze", "feature", &repo));
    let (tab, t) = agent_of(&mut c, "Snooze").await;
    let worktree = PathBuf::from(t["worktree"].as_str().unwrap());
    assert!(worktree.is_dir());
    let said = finish_verified(&h, &mut c, &tab, "Nothing had to change.", "Read the code.").await;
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

    heard(&h, "start_task", task("Half done", "feature", &repo));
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
    heard(&h, "start_task", task("Which inbox", "lookup", &repo));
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
    let said = h.tool(&mine, "answer_task", answer.clone());
    assert!(said.contains("Only the user does this"), "{said}");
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

    let mut next = task("Answer the mails", "feature", &repo);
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
    let said = h.tool(&mine, "stop_task", stop.clone());
    assert!(said.contains("Only the user does this"), "{said}");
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
