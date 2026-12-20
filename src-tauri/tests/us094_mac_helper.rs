#![cfg(unix)]

mod common;

use common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const ON_GITHUB: &str = "https://github.com/o/app.git";

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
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

/// A bare remote with one commit, that both computers clone as `o/app`.
fn remote() -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("sr-us094-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (seed, bare) = (root.join("seed"), root.join("remote.git"));
    std::fs::create_dir_all(&seed).unwrap();
    git(&seed, &["init", "-q", "-b", "main"]);
    std::fs::write(seed.join("a.txt"), "a").unwrap();
    git(&seed, &["add", "."]);
    git(&seed, &["commit", "-q", "-m", "first"]);
    git(&root, &["clone", "-q", "--bare", "seed", "remote.git"]);
    bare
}

/// A computer with its own clone of `o/app`, a stand-in for Claude that only waits, and an account.
fn prepare(h: &mut Host, remote: &Path) {
    h.claude_account(".claude");
    let script = h.bin().join("claude");
    std::fs::write(&script, "#!/bin/sh\nexec sleep 3600\n").unwrap();
    Command::new("chmod")
        .arg("+x")
        .arg(&script)
        .output()
        .unwrap();
    git(
        &h.work(),
        &["clone", "-q", &remote.to_string_lossy(), "app"],
    );
    let app = h.work().join("app");
    git(&app, &["remote", "set-url", "origin", ON_GITHUB]);
    let rewrite = format!("url.{}.insteadOf", remote.to_string_lossy());
    git(&app, &["config", &rewrite, ON_GITHUB]);
    let key = h.work().to_string_lossy().into_owned();
    let real = h
        .work()
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let yes = json!({"hasTrustDialogAccepted": true});
    let trusted = json!({"projects": {key.as_str(): yes, real.as_str(): yes}});
    std::fs::write(h.home().join(".claude/.claude.json"), trusted.to_string()).unwrap();
    std::fs::write(h.home().join(".claude.json"), trusted.to_string()).unwrap();
    let known = json!([{"path": app.to_string_lossy(), "name": "app", "kind": "github",
        "repo": "o/app", "lastUsed": 1.0}]);
    std::fs::create_dir_all(h.data().join("state-dev")).unwrap();
    std::fs::write(h.data().join("state-dev/recent.json"), known.to_string()).unwrap();
}

async fn consent(h: &Host, name: &str) -> Client {
    let mut c = h.connect().await;
    c.request("computer.rename", json!({"name": name}))
        .await
        .unwrap();
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    c
}

fn from_desktop(h: &Host, name: &str, args: Value) -> (String, bool) {
    let reply = h.desktop(&[json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": name, "arguments": args}})]);
    let result = &reply[0]["result"];
    let said = result["content"][0]["text"].as_str().unwrap_or("");
    (said.to_string(), result["isError"] == true)
}

/// Brings two computers into one group and waits until each reaches the other.
async fn grouped(a: &mut Client, b: &mut Client) -> String {
    join(a, b).await;
    for c in [&mut *a, &mut *b] {
        until(c, "the other computer is online", |s| {
            s["peers"][0]["online"] == true
        })
        .await;
    }
    state(a).await["peers"][0]["name"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn listed(c: &mut Client) -> Vec<Value> {
    let all = c.request("tasks.list", json!({})).await.unwrap();
    all["tasks"].as_array().cloned().unwrap_or_default()
}

async fn task_until(c: &mut Client, title: &str, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
    let end = std::time::Instant::now() + Duration::from_secs(40);
    loop {
        let all = listed(c).await;
        if let Some(t) = all.iter().find(|t| t["title"] == title && ok(t)) {
            return t.clone();
        }
        assert!(
            std::time::Instant::now() < end,
            "never happened: {what}\n{all:#?}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

fn two() -> [Host; 2] {
    let remote = remote();
    computers(2, |h| prepare(h, &remote))
        .try_into()
        .ok()
        .unwrap()
}

#[tokio::test]
async fn a_task_for_another_computer_runs_there_and_a_wrong_computer_says_so() {
    let [ha, hb] = two();
    let (mut a, mut b) = (
        consent(&ha, "Windows-PC").await,
        consent(&hb, "MacBook").await,
    );
    let name = grouped(&mut a, &mut b).await;

    let (said, error) = from_desktop(
        &ha,
        "start_task",
        json!({"title": "Look at the iOS build", "task": "Say which Xcode is installed.",
            "kind": "lookup", "project": "o/app", "computer": name}),
    );
    assert!(!error, "{said}");
    let theirs = task_until(
        &mut b,
        "Look at the iOS build",
        "the task on the other computer",
        |_| true,
    )
    .await;
    assert_eq!(theirs["carries_yes"], true, "{theirs}");
    assert!(
        theirs["by"]
            .as_str()
            .unwrap()
            .contains("Claude desktop app"),
        "{theirs}"
    );
    assert!(listed(&mut a).await.is_empty());

    let heard = from_desktop(&ha, "tasks", json!({})).0;
    assert!(heard.contains("Look at the iOS build"), "{heard}");

    let (_, tab) = {
        let made = a
            .request("workspace.create", json!({"cwd": ha.work().join("app")}))
            .await
            .unwrap();
        (
            made["workspace"].clone(),
            made["tab"].as_str().unwrap().to_string(),
        )
    };
    let reader = ha.tool(
        &tab,
        "start_agent",
        json!({"task": "Only read.", "folder": ha.work().join("app"), "level": 1}),
    );
    let reader = serde_json::from_str::<Value>(&reader).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let said = ha.tool(
        &reader,
        "start_task",
        json!({"title": "Read-only giver", "task": "Change it.", "kind": "feature",
            "project": "o/app", "computer": name}),
    );
    assert!(!said.contains("not"), "{said}");
    let capped = task_until(&mut b, "Read-only giver", "the capped task", |_| true).await;
    assert_eq!(capped["level"], 1, "{capped}");
    assert_eq!(capped["carries_yes"], false, "{capped}");

    let said = ha.tool(
        &reader,
        "start_task",
        json!({"title": "Read here", "task": "Change it.", "kind": "feature",
            "project": "o/app"}),
    );
    assert!(!said.contains("not"), "{said}");
    let mine = task_until(&mut a, "Read here", "its agent", |t| t["agent"].is_string()).await;
    assert_eq!(mine["level"], 1, "{mine}");
    let said = ha.tool(
        mine["agent"].as_str().unwrap(),
        "start_helper",
        json!({"computer": name, "task": "Change it and push."}),
    );
    assert!(said.contains("may only read"), "{said}");

    let (said, error) = from_desktop(
        &ha,
        "start_task",
        json!({"title": "Nowhere", "task": "Do it.", "kind": "lookup", "project": "o/app",
            "computer": "No such computer"}),
    );
    assert!(error && said.contains("There is no computer"), "{said}");
}

#[tokio::test]
async fn a_task_agent_has_one_helper_on_another_computer_whose_result_wakes_it_once() {
    let [ha, mut hb] = two();
    let (mut a, mut b) = (
        consent(&ha, "Windows-PC").await,
        consent(&hb, "MacBook").await,
    );
    let name = grouped(&mut a, &mut b).await;

    let (said, error) = from_desktop(
        &ha,
        "start_task",
        json!({"title": "Port the build", "task": "Port it.", "kind": "feature",
            "project": "o/app"}),
    );
    assert!(!error, "{said}");
    let mine = task_until(&mut a, "Port the build", "its agent", |t| {
        t["agent"].is_string()
    })
    .await;
    let tab = mine["agent"].as_str().unwrap().to_string();
    let (tree, branch) = (
        PathBuf::from(mine["worktree"].as_str().unwrap()),
        mine["branch"].as_str().unwrap().to_string(),
    );
    let ask = |h: &Host, tab: &str, args: Value| h.tool(tab, "start_helper", args);
    let wanted = json!({"computer": name, "task": "Build it on macOS and push the result."});

    let early = ask(&ha, &tab, wanted.clone());
    assert!(early.contains("push"), "{early}");
    assert!(ask(&ha, &tab, json!({"computer": "Nowhere", "task": "x"}))
        .contains("There is no computer"));
    std::fs::write(tree.join("b.txt"), "b").unwrap();
    git(&tree, &["add", "."]);
    git(&tree, &["commit", "-q", "-m", "work"]);
    let dirty = ask(&ha, &tab, wanted.clone());
    assert!(
        dirty.contains("does not have") || dirty.contains("another commit"),
        "{dirty}"
    );
    git(&tree, &["push", "-q", "origin", &branch]);

    let started = ask(&ha, &tab, wanted.clone());
    assert!(started.contains("Your helper works on"), "{started}");
    assert!(ask(&ha, &tab, wanted).contains("Only one helper at a time"));

    a.request("agents.allow", json!({"on": false}))
        .await
        .unwrap();
    let helper = task_until(&mut b, "Helps: Port the build", "the helper's task", |t| {
        t["agent"].is_string()
    })
    .await;
    assert_eq!(helper["kind"], "helper");
    assert_eq!(helper["level"], 2, "{helper}");
    assert_eq!(helper["branch"], branch.as_str());
    assert_eq!(helper["carries_yes"], false);
    let htab = helper["agent"].as_str().unwrap().to_string();

    for refused in ["start_helper", "start_task", "start_agent", "send_message"] {
        let said = hb.tool(&htab, refused, json!({"computer": "x", "task": "y"}));
        assert!(said.contains("not for a helper"), "{refused}: {said}");
    }
    for command in [
        "gh pr merge 5",
        "git push origin v1.0.0",
        "git push --force origin main",
    ] {
        let asked = json!({"tool_input": {"command": command}, "cwd": helper["worktree"],
            "tool_use_id": format!("u-{command}")});
        let out = hb.helper(&["gate"], &htab, &asked.to_string());
        assert!(
            out.contains("deny") && out.contains("A helper never"),
            "{command}: {out}"
        );
    }
    assert!(hb
        .tool(
            &htab,
            "request_approval",
            json!({"action": "x", "commands": ["y"]})
        )
        .contains("not for a helper"));

    let handed = hb.tool(
        &htab,
        "finish_task",
        json!({"summary": "It builds on macOS.", "decided": "Debug configuration",
            "verified": "swift test passed"}),
    );
    assert!(handed.contains("the task is done"), "{handed}");
    let twice = hb.tool(
        &htab,
        "finish_task",
        json!({"summary": "Again.", "decided": "-", "verified": "-"}),
    );
    assert!(
        twice.contains("no open task") || twice.contains("Only the agent of a task"),
        "{twice}"
    );

    let woke = eventually(30, || {
        ha.tool(&tab, "read_messages", json!({}))
            .contains("It builds on macOS.")
    })
    .await;
    assert!(woke, "the agent was never woken");
    tokio::time::sleep(Duration::from_secs(7)).await;
    let more = ha.tool(&tab, "read_messages", json!({}));
    assert!(more.contains("No new messages"), "{more}");

    drop(b);
    hb.kill();
    until(&mut a, "the other computer is gone", |s| {
        s["peers"][0]["online"] == false
    })
    .await;
    let gone = ask(
        &ha,
        &tab,
        json!({"computer": name, "task": "Build it again."}),
    );
    assert!(
        gone.contains("not reachable") && gone.contains("ask_user"),
        "{gone}"
    );
}
