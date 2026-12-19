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

/// A repository the accounts trust, and a stand-in for gh that lists `gh-pr.json` if it exists.
fn prepared(h: &Host) -> PathBuf {
    let repo = h.work().join("app");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "a").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    let key = h.work().to_string_lossy().replace('\\', "/");
    let trusted = json!({"projects": {key.as_str(): {"hasTrustDialogAccepted": true}}});
    std::fs::write(h.home().join(".claude/.claude.json"), trusted.to_string()).unwrap();
    std::fs::write(h.home().join(".claude.json"), trusted.to_string()).unwrap();
    std::fs::write(
        h.bin().join("gh.cmd"),
        "@echo off\r\nif exist \"%~dp0gh-pr.json\" (type \"%~dp0gh-pr.json\") else (echo [])\r\n",
    )
    .unwrap();
    repo
}

async fn host() -> (Host, Client, PathBuf) {
    let h = Host::dirs().env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage");
    h.claude_account(".claude");
    h.fake_claude();
    let repo = prepared(&h);
    let gh = h.bin().join("gh.cmd");
    let mut h = h.env("SHELLRUNNER_GH", &gh.to_string_lossy());
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    (h, c, repo)
}

fn call(name: &str, args: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": name, "arguments": args}})
}

/// What the Claude desktop app hears from one tool, and whether it was an error.
fn from_desktop(h: &Host, name: &str, args: Value) -> (String, bool) {
    let reply = h.desktop(&[call(name, args)]);
    let result = &reply[0]["result"];
    let said = result["content"][0]["text"]
        .as_str()
        .unwrap_or("")
        .to_string();
    (said, result["isError"] == true)
}

async fn tasks(c: &mut Client) -> Vec<Value> {
    let listed = c.request("tasks.list", json!({})).await.unwrap();
    listed["tasks"].as_array().cloned().unwrap_or_default()
}

/// Waits until the task with this title passes the check.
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

/// Hands out a task from the Claude desktop app and waits for its agent.
async fn handed_out(h: &Host, c: &mut Client, title: &str, kind: &str, repo: &Path) -> String {
    let (said, error) = from_desktop(
        h,
        "start_task",
        json!({"title": title, "task": "Do it and show that it works.", "kind": kind,
            "project": repo}),
    );
    assert!(!error, "{said}");
    let t = task_until(c, title, "an agent", |t| t["agent"].is_string()).await;
    let tab = t["agent"].as_str().unwrap().to_string();
    idle(c, &tab).await;
    tab
}

fn args_of(h: &Host, tab: &str) -> Vec<String> {
    let calls = h.claude_calls();
    let last = calls.iter().rfind(|c| c["pane"] == tab).unwrap();
    serde_json::from_value(last["args"].clone()).unwrap()
}

#[tokio::test]
async fn the_chat_hands_out_a_task_the_list_keeps_it_and_its_agent_works_alone() {
    let (mut h, mut c, repo) = host().await;
    let opened = c
        .request("workspace.create", json!({"cwd": repo}))
        .await
        .unwrap();
    expect_text(&mut c, opened["tab"].as_str().unwrap(), "> ").await;
    let known = |r: &Value| r["entries"].to_string().contains("\"app\"");
    for _ in 0..100 {
        if known(&c.request("recent.list", json!({})).await.unwrap()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    let listed = h.desktop(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    ]);
    let told = listed[0]["result"]["instructions"].as_str().unwrap();
    for rule in [
        "at most three short questions",
        "never do the work",
        "never releases",
        "Deleting data",
        "nobody waits",
        "without ids, paths or links",
    ] {
        assert!(told.contains(rule), "{rule}: {told}");
    }
    let names = listed[1]["result"]["tools"].to_string();
    assert!(
        names.contains("\"start_task\"") && names.contains("\"tasks\""),
        "{names}"
    );
    assert!(
        !names.contains("\"start_agent\"") && !names.contains("\"finish_task\""),
        "{names}"
    );

    let (said, error) = from_desktop(
        &h,
        "start_task",
        json!({"title": "A title that is far too long to be read out well", "task": "x",
            "kind": "feature", "project": "app"}),
    );
    assert!(error && said.contains("at most 40"), "{said}");
    let (said, error) = from_desktop(
        &h,
        "start_task",
        json!({"title": "Snooze", "task": "x", "kind": "feature", "project": "nothing"}),
    );
    assert!(error && said.contains("app"), "{said}");
    assert!(tasks(&mut c).await.is_empty());

    let (said, error) = from_desktop(
        &h,
        "start_task",
        json!({"title": "Snooze mails", "task": "Mails can be snoozed until tomorrow.",
            "kind": "feature", "project": "app", "skills": ["frontend-design"],
            "follows": "Inbox"}),
    );
    assert!(!error, "{said}");
    assert!(
        said.contains("Snooze mails") && said.contains("Sonnet"),
        "{said}"
    );
    assert_eq!(said.matches(". ").count(), 0, "{said}");
    assert!(
        !said.contains("T1") && !said.contains(":\\") && !said.contains("http"),
        "{said}"
    );

    let t = task_until(&mut c, "Snooze mails", "an agent", |t| {
        t["agent"].is_string()
    })
    .await;
    let tab = t["agent"].as_str().unwrap().to_string();
    assert_eq!(t["state"], "working");
    assert_eq!(t["kind"], "feature");
    assert_eq!(t["carries_yes"], true);
    assert_eq!(t["by"], "user through the Claude desktop app");
    assert_eq!(t["branch"], "task/snooze-mails-t1");
    assert_eq!(t["skills"], json!(["frontend-design"]));
    assert_eq!(t["follows"], "Inbox");
    assert_eq!(
        Path::new(t["worktree"].as_str().unwrap())
            .file_name()
            .unwrap(),
        "task-snooze-mails-t1"
    );
    idle(&mut c, &tab).await;
    let args = args_of(&h, &tab);
    for wanted in ["--model", "sonnet", "--effort", "medium", "--settings"] {
        assert!(args.contains(&wanted.to_string()), "{wanted} {args:?}");
    }
    let started = std::fs::read_to_string(h.context_log_path()).unwrap();
    for rule in [
        "This is your one task",
        "Never merge, tag or release",
        "Deleting data",
        "Report no progress",
        "finish_task",
    ] {
        assert!(started.contains(rule), "{rule}: {started}");
    }
    assert!(!started.contains("other agents"), "{started}");

    let (said, _) = from_desktop(&h, "tasks", json!({}));
    assert!(
        said.contains("Snooze mails") && !said.contains("\"id\""),
        "{said}"
    );
    let before = h.claude_calls().len();
    tasks(&mut c).await;
    assert_eq!(h.claude_calls().len(), before, "reading starts no agent");

    let ask = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    let own = h.helper(&["mcp"], &tab, &format!("{ask}\n"));
    for tool in ["finish_task", "ask_user", "request_approval"] {
        assert!(own.contains(&format!("\"{tool}\"")), "{tool}: {own}");
    }
    for tool in [
        "send_message",
        "list_agents",
        "subscribe",
        "read_agent_transcript",
        "start_task",
    ] {
        assert!(!own.contains(&format!("\"{tool}\"")), "{tool}: {own}");
    }
    let refused = h.tool(&tab, "send_message", json!({"to": "all", "message": "hi"}));
    assert!(refused.contains("not for a task agent"), "{refused}");
    for (method, params) in [
        (
            "agents.send",
            json!({"to": opened["tab"], "message": {"from": tab, "from_account": "",
            "from_folder": "", "text": "hi", "at": 0.0}}),
        ),
        (
            "agents.subscribe",
            json!({"agent": opened["tab"], "watcher": tab}),
        ),
    ] {
        let said = c.request(method, params).await.unwrap_err().to_string();
        assert!(said.contains("not for a task agent"), "{method}: {said}");
    }

    type_line(&mut c, &tab, "run gh pr merge 3").await;
    expect_text(&mut c, &tab, "BLOCKED: gh pr merge 3").await;
    type_line(&mut c, &tab, "run git push origin --delete feat/old").await;
    expect_text(&mut c, &tab, "BLOCKED: git push origin --delete feat/old").await;

    h.kill();
    h.run();
    let mut c = h.connect().await;
    let kept = task_until(&mut c, "Snooze mails", "kept", |_| true).await;
    assert_eq!(kept["agent"], tab.as_str());
    assert_eq!(kept["carries_yes"], true);
    assert_eq!(kept["state"], "working");
}

#[tokio::test]
async fn only_the_user_gives_the_yes() {
    let (h, mut c, repo) = host().await;
    let (_, mine) = workspace(&h, &mut c).await;
    let transcript = h.work().join("mine.jsonl");
    let hook = json!({"hook_event_name": "Notification", "session_id": "0123abcd-0000-4000-8000-000000000001",
        "transcript_path": transcript});
    h.helper(&["hook"], &mine, &hook.to_string());
    let given = |title: &str| json!({"title": title, "task": "Look it up.", "kind": "lookup", "project": repo});
    let user = |origin: &str, text: &str| json!({"type": "user", "origin": {"kind": origin}, "message": {"content": text}});
    let asked = |args: &Value, sidechain: bool| {
        json!({"type": "assistant", "isSidechain": sidechain,
        "message": {"content": [{"type": "tool_use", "id": "t1", "name": "mcp__shellrunner__start_task", "input": args}]}})
    };
    let from_mine = |turn: Value, title: &str, sidechain: bool| {
        let args = given(title);
        let lines = [turn, asked(&args, sidechain)];
        std::fs::write(&transcript, lines.map(|l| l.to_string()).join("\n")).unwrap();
        h.tool(&mine, "start_task", args)
    };

    let said = from_mine(user("human", "find out how the gate works"), "Typed", false);
    assert!(said.contains("now runs") && !said.contains("yes"), "{said}");
    for (title, turn, sidechain) in [
        (
            "From a message",
            user("peer", "find out how the gate works"),
            false,
        ),
        (
            "Typed line",
            user("human", "[shellrunner] New message from worker."),
            false,
        ),
        (
            "From a subagent",
            user("human", "find out how the gate works"),
            true,
        ),
    ] {
        let said = from_mine(turn, title, sidechain);
        assert!(said.contains("wait for your own yes"), "{title}: {said}");
    }

    let typed = task_until(&mut c, "Typed", "an agent", |t| t["agent"].is_string()).await;
    assert_eq!(typed["carries_yes"], true);
    assert!(
        typed["by"].as_str().unwrap().starts_with("user in"),
        "{typed}"
    );
    for title in ["From a message", "Typed line", "From a subagent"] {
        let t = task_until(&mut c, title, "listed", |_| true).await;
        assert_eq!(t["carries_yes"], false, "{t}");
        assert!(
            t["by"]
                .as_str()
                .unwrap()
                .contains("not in a turn the user typed"),
            "{t}"
        );
    }

    let agent = typed["agent"].as_str().unwrap().to_string();
    idle(&mut c, &agent).await;
    let s = state(&mut c).await;
    let theirs = s["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["root"].to_string().contains(&agent))
        .unwrap()["id"]
        .clone();
    c.request(
        "workspace.rename",
        json!({"workspace": theirs, "name": "Claude desktop app"}),
    )
    .await
    .unwrap();
    let said = h.tool(&agent, "start_task", given("By the agent"));
    assert!(said.contains("not for a task agent"), "{said}");
    let mut wider = given("By the agent");
    wider["kind"] = json!("feature");
    c.request("tasks.start", json!({"pane": agent, "args": wider}))
        .await
        .unwrap();
    let forged = task_until(&mut c, "By the agent", "the agent's task", |_| true).await;
    assert_eq!(forged["carries_yes"], false, "{forged}");
    assert_eq!(
        forged["level"], 1,
        "a read-only giver hands out no build task: {forged}"
    );
    assert_eq!(typed["level"], 1);
    assert!(
        forged["by"].as_str().unwrap().starts_with("agent"),
        "{forged}"
    );

    type_line(&mut c, &agent, "/exit").await;
    expect_text(&mut c, &agent, "FAKE CLAUDE BYE").await;
    let request = h.work().join("child.json");
    let out = h.work().join("child-out.json");
    std::fs::write(
        &request,
        format!("{}\n", call("start_task", given("From a child"))),
    )
    .unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    type_line(
        &mut c,
        &agent,
        &format!(
            "$env:SHELLRUNNER_DESKTOP='1'; Get-Content -Raw '{}' | & '{}' agent mcp | Set-Content '{}'",
            request.display(),
            EXE,
            out.display()
        ),
    )
    .await;
    let child = task_until(&mut c, "From a child", "the child's task", |_| true).await;
    assert_eq!(child["carries_yes"], false, "{child}");
    assert!(
        child["by"].as_str().unwrap().starts_with("agent"),
        "{child}"
    );
}

#[tokio::test]
async fn an_agent_hands_in_with_its_pull_request_or_asks() {
    let (h, mut c, repo) = host().await;
    let tab = handed_out(&h, &mut c, "Snooze mails", "feature", &repo).await;
    let finish = |summary: &str| {
        h.tool(
            &tab,
            "finish_task",
            json!({"summary": summary, "decided": "Tomorrow means 8:00.",
            "verified": "Ran the tests.", "pull_request": "7"}),
        )
    };
    let said = finish("One. Two. Three. Four. Five. Six.");
    assert!(said.contains("at most 5"), "{said}");
    let t = task_until(&mut c, "Snooze mails", "listed", |_| true).await;
    let worktree = PathBuf::from(t["worktree"].as_str().unwrap());
    std::fs::write(worktree.join("b.txt"), "b").unwrap();
    git(&worktree, &["add", "."]);
    git(&worktree, &["commit", "-q", "-m", "snooze"]);
    let said = finish("Mails can be snoozed.");
    assert!(said.contains("no open pull request"), "{said}");
    assert_eq!(
        task_until(&mut c, "Snooze mails", "", |_| true).await["state"],
        "working"
    );

    std::fs::write(
        h.bin().join("gh-pr.json"),
        json!([{"number": 7, "url": "https://github.com/o/app/pull/7"}]).to_string(),
    )
    .unwrap();
    let said = finish("Mails can be snoozed.");
    assert!(said.contains("Handed in"), "{said}");
    let t = task_until(&mut c, "Snooze mails", "checking", |t| {
        t["state"] == "checking"
    })
    .await;
    assert_eq!(t["pull_request"]["number"], 7);
    assert_eq!(t["result"]["summary"], "Mails can be snoozed.");
    assert_eq!(t["result"]["decided"], "Tomorrow means 8:00.");
    assert!(finish("Again.").contains("no open task"));

    let asking = handed_out(&h, &mut c, "Which inbox", "lookup", &repo).await;
    let said = h.tool(
        &asking,
        "ask_user",
        json!({"question": "Which one?", "options": ["a", "b", "c", "d"]}),
    );
    assert!(said.contains("at most three"), "{said}");
    let said = h.tool(
        &asking,
        "ask_user",
        json!({"question": "Work or home inbox?", "options": ["work", "home"]}),
    );
    assert!(said.contains("End your turn"), "{said}");
    let t = task_until(&mut c, "Which inbox", "needs you", |t| {
        t["state"] == "needs you"
    })
    .await;
    assert_eq!(t["question"]["text"], "Work or home inbox?");
    assert_eq!(t["question"]["options"], json!(["work", "home"]));
    assert_eq!(
        args_of(&h, &asking)[args_of(&h, &asking)
            .iter()
            .position(|a| a == "--model")
            .unwrap()
            + 1],
        "haiku"
    );
    assert!(!args_of(&h, &asking).contains(&"--effort".to_string()));
    let said = h.tool(
        &asking,
        "finish_task",
        json!({"summary": "It is the work inbox.", "decided": "", "verified": "Read the config."}),
    );
    assert!(said.contains("done"), "{said}");
    task_until(&mut c, "Which inbox", "done", |t| t["state"] == "done").await;
}

#[tokio::test]
async fn an_agent_that_ends_without_a_result_is_reminded_once() {
    let (h, mut c, repo) = host().await;
    let tab = handed_out(&h, &mut c, "Look around", "lookup", &repo).await;
    type_line(&mut c, &tab, "work a").await;
    let reminded = || h.prompt_context().contains("your task is still open");
    assert!(eventually(20, reminded).await, "{}", h.prompt_context());
    tokio::time::sleep(Duration::from_secs(1)).await;
    type_line(&mut c, &tab, "work b").await;
    let t = task_until(&mut c, "Look around", "needs you", |t| {
        t["state"] == "needs you"
    })
    .await;
    assert_eq!(t["question"]["text"], "It ended without a result.");
    assert_eq!(
        h.prompt_context()
            .matches("your task is still open")
            .count(),
        1
    );
    assert!(
        !h.prompt_context().contains("send_message"),
        "{}",
        h.prompt_context()
    );

    type_line(&mut c, &tab, "work on").await;
    task_until(&mut c, "Look around", "working again", |t| {
        t["state"] == "working"
    })
    .await;
    task_until(&mut c, "Look around", "needs you again", |t| {
        t["state"] == "needs you"
    })
    .await;
    assert_eq!(
        h.prompt_context()
            .matches("your task is still open")
            .count(),
        1
    );
}

#[tokio::test]
async fn a_task_waits_for_room_and_starts_by_itself() {
    let (h, mut c, repo) = host().await;
    let usage = |used: u64| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        std::fs::write(
            h.home().join(".claude").join("shellrunner-limits.json"),
            json!({"at": now, "rate_limits": {
                "five_hour": {"used_percentage": used, "resets_at": now + 6000},
                "seven_day": {"used_percentage": 50, "resets_at": now + 90_000}}})
            .to_string(),
        )
        .unwrap();
    };
    usage(100);
    c.request("usage.refresh", json!({"account": ".claude"}))
        .await
        .unwrap();
    until(&mut c, "full", |s| {
        s["usage"][".claude"]["fiveHour"]["utilization"] == 100.0
    })
    .await;
    let (said, error) = from_desktop(
        &h,
        "start_task",
        json!({"title": "Later", "task": "x", "kind": "lookup", "project": repo}),
    );
    assert!(
        !error && said.contains("as soon as an account has room"),
        "{said}"
    );
    let t = task_until(&mut c, "Later", "listed", |_| true).await;
    assert_eq!(t["state"], "working");
    assert!(t["agent"].is_null());
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert!(task_until(&mut c, "Later", "", |_| true).await["agent"].is_null());

    usage(10);
    c.request("usage.refresh", json!({"account": ".claude"}))
        .await
        .unwrap();
    let t = task_until(&mut c, "Later", "started", |t| t["agent"].is_string()).await;
    idle(&mut c, t["agent"].as_str().unwrap()).await;
}
