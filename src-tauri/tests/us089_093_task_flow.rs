#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-C"])
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A trusted repository with a release tag, and a stand-in for gh that lists what the test put
/// into `gh-pr.json`, `gh-merged.json` and `gh-release.json`.
async fn host() -> (Host, Client, PathBuf) {
    let h = Host::dirs()
        .env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage")
        .env("GIT_ALLOW_PROTOCOL", "file");
    h.claude_account(".claude");
    h.fake_claude();
    let repo = h.work().join("app");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    for (file, message) in [("a.txt", "first"), ("b.txt", "snooze mails")] {
        std::fs::write(repo.join(file), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", message]);
        if message == "first" {
            git(&repo, &["tag", "v1.0.0"]);
        }
    }
    let key = h.work().to_string_lossy().replace('\\', "/");
    let trusted = json!({"projects": {key.as_str(): {"hasTrustDialogAccepted": true}}});
    std::fs::write(h.home().join(".claude/.claude.json"), trusted.to_string()).unwrap();
    std::fs::write(h.home().join(".claude.json"), trusted.to_string()).unwrap();
    let listed =
        |file: &str| format!("if exist \"%~dp0{file}\" (type \"%~dp0{file}\") else (echo [])");
    let gh = h.bin().join("gh.cmd");
    std::fs::write(
        &gh,
        format!(
            "@echo off\r\nif \"%1\"==\"release\" (\r\n{}\r\n) else if \"%~6\"==\"merged\" (\r\n{}\r\n) else (\r\n{}\r\n)\r\n",
            listed("gh-release.json"),
            listed("gh-merged.json"),
            listed("gh-pr.json")
        ),
    )
    .unwrap();
    let mut h = h.env("SHELLRUNNER_GH", &gh.to_string_lossy());
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    (h, c, repo)
}

fn from_desktop(h: &Host, name: &str, args: Value) -> (String, bool) {
    let reply = h.desktop(&[json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": name, "arguments": args}})]);
    let result = &reply[0]["result"];
    let said = result["content"][0]["text"]
        .as_str()
        .unwrap_or("")
        .to_string();
    (said, result["isError"] == true)
}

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

async fn tasks(c: &mut Client) -> Vec<Value> {
    let listed = c.request("tasks.list", json!({})).await.unwrap();
    listed["tasks"].as_array().cloned().unwrap_or_default()
}

async fn task_until(
    c: &mut Client,
    title: &str,
    what: &str,
    check: impl Fn(&Value) -> bool,
) -> Value {
    let end = std::time::Instant::now() + Duration::from_secs(40);
    loop {
        let all = tasks(c).await;
        if let Some(t) = all.iter().find(|t| t["title"] == title && check(t)) {
            return t.clone();
        }
        assert!(
            std::time::Instant::now() < end,
            "never happened: {what}\n{all:#?}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

async fn idle(c: &mut Client, tab: &str) {
    until(c, "the agent is idle", |s| {
        s["tabs"][tab]["agent"] == "claude" && s["tabs"][tab]["status"] == "idle"
    })
    .await;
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

/// What the gate of the account says to a command run in `cwd`.
fn gate(h: &Host, tab: &str, cwd: &str, command: &str) -> String {
    let call = json!({"hook_event_name": "PreToolUse", "cwd": cwd, "tool_name": "Bash",
        "tool_input": {"command": command}});
    h.helper(&["gate"], tab, &call.to_string())
}

#[tokio::test]
async fn a_release_is_ordered_on_its_own_and_only_it_tags_and_publishes() {
    let (h, mut c, repo) = host().await;
    git(
        &repo,
        &["remote", "add", "origin", "https://github.com/o/app.git"],
    );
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

    for command in [
        "git push origin v1.1.0",
        "gh release edit v1.1.0 --draft=false",
    ] {
        type_line(&mut c, &tab, &format!("run {command}")).await;
        expect_text(&mut c, &tab, &format!("RAN: {command}")).await;
    }
    let worktree = t["worktree"].as_str().unwrap().to_string();
    let push = "git push origin v1.1.0";
    let said = gate(&h, &tab, &worktree, push);
    assert!(said.contains("\"allow\""), "{said}");
    let said = gate(&h, &tab, &repo.to_string_lossy(), push);
    assert!(said.contains("\"deny\""), "outside its worktree: {said}");
    git(
        &repo,
        &["remote", "add", "other", "https://github.com/x/other.git"],
    );
    let said = gate(&h, &tab, &worktree, push);
    assert!(said.contains("\"deny\""), "a second repository: {said}");
    git(&repo, &["remote", "remove", "other"]);

    heard(&h, "start_task", task("Ordinary", "feature", &repo));
    let (ordinary, _) = agent_of(&mut c, "Ordinary").await;
    type_line(&mut c, &ordinary, "run git push origin v1.1.0").await;
    expect_text(&mut c, &ordinary, "BLOCKED: git push origin v1.1.0").await;
    for command in [
        "gh pr merge 3 --squash",
        "git push origin main",
        "gh release create v1.1.0",
    ] {
        type_line(&mut c, &tab, &format!("run {command}")).await;
        expect_text(&mut c, &tab, &format!("BLOCKED: {command}")).await;
    }

    idle(&mut c, &tab).await;
    let said = finish(&h, &tab, "Snoozing is out.", "");
    assert!(said.contains("saw the new version live"), "{said}");
    let published = |draft: bool| json!([{"tagName": "v1.1.0", "isDraft": draft}]).to_string();
    std::fs::write(h.bin().join("gh-release.json"), published(true)).unwrap();
    let said = finish(
        &h,
        &tab,
        "Snoozing is out.",
        "The release page shows 1.1.0.",
    );
    assert!(said.contains("still a draft"), "{said}");
    std::fs::write(h.bin().join("gh-release.json"), published(false)).unwrap();
    std::fs::write(
        h.bin().join("gh-merged.json"),
        json!([{"number": 3, "url": "https://github.com/o/app/pull/3"}]).to_string(),
    )
    .unwrap();
    let said = finish(
        &h,
        &tab,
        "Snoozing is out.",
        "The release page shows 1.1.0.",
    );
    assert!(said.contains("done"), "{said}");
    let t = task_until(&mut c, "Release app", "done", |t| t["state"] == "done").await;
    assert_eq!(t["pull_request"]["number"], 3);
}

#[tokio::test]
async fn a_finished_agent_closes_its_merged_worktree_goes_and_its_conversation_stays() {
    let (h, mut c, repo) = host().await;
    let (_, mine) = workspace(&h, &mut c).await;
    heard(&h, "start_task", task("Snooze", "feature", &repo));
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
