#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::path::Path;
use std::time::Duration;

async fn host() -> (Host, Client) {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.claude_account(".claude2");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    consent(&mut c).await;
    (h, c)
}

async fn consent(c: &mut Client) {
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
}

/// A session the user opened.
async fn own(h: &Host, c: &mut Client) -> String {
    let (_, tab) = workspace(h, c).await;
    type_line(c, &tab, "claude").await;
    expect_text(c, &tab, "FAKE CLAUDE READY").await;
    idle(c, &tab).await;
    tab
}

async fn idle(c: &mut Client, tab: &str) {
    until(c, "the agent is idle", |s| {
        s["tabs"][tab]["agent"] == "claude" && s["tabs"][tab]["status"] == "idle"
    })
    .await;
}

fn new_id(out: &str) -> String {
    let new: Value = serde_json::from_str(out).unwrap_or_else(|_| panic!("{out}"));
    new["id"].as_str().unwrap().to_string()
}

async fn start(h: &Host, c: &mut Client, by: &str, level: Value) -> String {
    let task = json!({"task": "build it", "folder": h.work(), "level": level,
        "account": ".claude"});
    let id = new_id(&h.tool(by, "start_agent", task));
    idle(c, &id).await;
    id
}

/// The arguments of the last Claude that started in a terminal.
fn last_args(h: &Host, tab: &str) -> Vec<String> {
    let calls = h.claude_calls();
    let last = calls.iter().rfind(|c| c["pane"] == tab).unwrap();
    serde_json::from_value(last["args"].clone()).unwrap()
}

fn has_rules(h: &Host, tab: &str) -> bool {
    last_args(h, tab).contains(&"--settings".to_string())
}

async fn blocked(c: &mut Client, tab: &str, pr: u32) {
    type_line(c, tab, &format!("run gh pr merge {pr}")).await;
    expect_text(c, tab, &format!("BLOCKED: gh pr merge {pr}")).await;
}

async fn runs(c: &mut Client, tab: &str, command: &str) {
    type_line(c, tab, &format!("run {command}")).await;
    expect_text(c, tab, &format!("RAN: {command}")).await;
}

async fn resumed(c: &mut Client, tab: &str) {
    c.request("term.attach", json!({"tab": tab})).await.unwrap();
    idle(c, tab).await;
}

/// Changes what the host noted about a terminal, while the host is not running.
fn edit_noted(h: &Host, tab: &str, edit: impl Fn(&mut serde_json::Map<String, Value>)) {
    let file = h.data().join("state-dev/layout.json");
    let mut layout: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    edit(layout["tabs"][tab].as_object_mut().unwrap());
    std::fs::write(file, layout.to_string()).unwrap();
}

#[tokio::test]
async fn every_agent_another_one_started_is_gated_without_a_chef() {
    let (h, mut c) = host().await;
    let mine = own(&h, &mut c).await;
    let builder = start(&h, &mut c, &mine, Value::Null).await;
    let helper = start(&h, &mut c, &builder, Value::Null).await;
    let reader = start(&h, &mut c, &mine, json!(1)).await;
    let of_reader = start(&h, &mut c, &reader, json!(2)).await;
    let reply = h.desktop(&[json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "start_agent", "arguments": {"task": "x", "folder": h.work()}}})]);
    let of_chat = new_id(reply[0]["result"]["content"][0]["text"].as_str().unwrap());
    idle(&mut c, &of_chat).await;

    let s = state(&mut c).await;
    assert!(s["chef"]["active"] == false, "{}", s["chef"]);
    for (nth, (tab, level)) in [
        (&builder, 2),
        (&helper, 2),
        (&reader, 1),
        (&of_reader, 1),
        (&of_chat, 2),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(s["tabs"][tab]["level"], level, "{nth}");
        assert!(has_rules(&h, tab), "{nth}");
        blocked(&mut c, tab, 10 + nth as u32).await;
        runs(&mut c, tab, "git push origin feat/x").await;
    }

    assert!(s["tabs"][&mine]["level"].is_null());
    assert!(!has_rules(&h, &mine));
    runs(&mut c, &mine, "gh pr merge 99").await;
}

#[tokio::test]
async fn the_host_judges_the_whole_command_and_the_tool_it_came_from() {
    let (h, mut c) = host().await;
    let mine = own(&h, &mut c).await;
    let agent = start(&h, &mut c, &mine, Value::Null).await;
    let work = h.work();
    let mut ask = async |command: &str, tool: &str| {
        let asked = json!({"pane": agent, "command": command, "cwd": work, "tool": tool});
        c.request("approvals.gate", asked).await.unwrap()
    };
    let long = format!("echo {}; gh pr merge 5", "a".repeat(5000));
    let said = ask(&long, "Bash").await;
    assert_eq!(said["decision"], "deny", "{said}");
    let reason = said["reason"].as_str().unwrap();
    assert!(reason.contains("Never get it done another way"), "{reason}");
    assert_eq!(ask("gh\tpr\tmerge 5", "Bash").await["decision"], "deny");
    let s = state(&mut c).await;
    let id = s["chef"]["approvals"].as_array().unwrap()[0]["id"].clone();
    c.request("approvals.decide", json!({"ids": [id], "approve": true}))
        .await
        .unwrap();
    let mut ask = async |command: &str, tool: &str| {
        let asked = json!({"pane": agent, "command": command, "cwd": work, "tool": tool});
        c.request("approvals.gate", asked).await.unwrap()
    };
    let other = long.replace("merge 5", "merge 6");
    assert_eq!(ask(&other, "Bash").await["decision"], "deny");
    let other = long.replacen("aaa", "aab", 1);
    assert_eq!(ask(&other, "Bash").await["decision"], "deny");
    assert_eq!(ask(&long, "Bash").await["decision"], "allow");
    assert_eq!(ask(&long, "Bash").await["decision"], "deny");
    let text = "cat > a.md <<'EOF'\nthe user\ngh pr merge 5\nEOF";
    assert_eq!(ask(text, "Bash").await["decision"], "none");
    assert_eq!(ask(text, "PowerShell").await["decision"], "deny");
}

#[tokio::test]
async fn an_agent_that_builds_answers_review_comments_and_one_that_reads_does_not() {
    let (h, mut c) = host().await;
    let mine = own(&h, &mut c).await;
    for args in [
        &["init", "-q"][..],
        &["remote", "add", "origin", "https://github.com/o/r.git"],
    ] {
        let done = std::process::Command::new("git")
            .args(args)
            .current_dir(h.work())
            .status()
            .unwrap();
        assert!(done.success(), "{args:?}");
    }
    let builder = start(&h, &mut c, &mine, Value::Null).await;
    let reader = start(&h, &mut c, &mine, json!(1)).await;
    let reply = "gh api repos/o/r/pulls/7/comments/9/replies -f body=\"Fixed before the merge, the tag waits\"";
    for (tab, command, decision) in [
        (&builder, reply.to_string(), "none"),
        (&builder, reply.replace("/o/r/", "/o/other/"), "deny"),
        (&reader, reply.to_string(), "deny"),
    ] {
        let asked = json!({"pane": tab, "command": command, "cwd": h.work(), "tool": "Bash"});
        let said = c.request("approvals.gate", asked).await.unwrap();
        assert_eq!(said["decision"], decision, "{command}: {said}");
    }
}

#[tokio::test]
async fn a_yes_holds_once_although_two_hooks_ask_about_the_call() {
    let (h, mut c) = host().await;
    let mine = own(&h, &mut c).await;
    let agent = start(&h, &mut c, &mine, Value::Null).await;
    blocked(&mut c, &agent, 7).await;
    let list = |s: &Value| s["chef"]["approvals"].as_array().cloned().unwrap();
    assert_eq!(list(&state(&mut c).await).len(), 1);
    c.request("approvals.decide", json!({"ids": ["A1"], "approve": true}))
        .await
        .unwrap();
    runs(&mut c, &agent, "gh pr merge 7").await;
    until(&mut c, "the yes is used up", |s| {
        list(s)[0]["state"] == "done"
    })
    .await;
    type_line(&mut c, &agent, "run gh pr merge 7").await;
    until(&mut c, "asked again", |s| {
        list(s).iter().filter(|a| a["state"] == "open").count() == 1
    })
    .await;
}

#[tokio::test]
async fn the_gate_stays_whichever_way_an_agent_comes_back() {
    let (mut h, mut c) = host().await;
    let mine = own(&h, &mut c).await;
    let agent = start(&h, &mut c, &mine, json!(1)).await;

    let slept = h.tool(
        &mine,
        "control_agent",
        json!({"agent": agent, "action": "sleep"}),
    );
    assert!(slept.contains("sleeps"), "{slept}");
    resumed(&mut c, &agent).await;
    assert_eq!(state(&mut c).await["tabs"][&agent]["level"], 1);
    assert!(has_rules(&h, &agent));
    blocked(&mut c, &agent, 1).await;

    h.tool(&agent, "hand_over", json!({"account": "Claude 2"}));
    until(&mut c, "the other account", |s| {
        s["tabs"][&agent]["account"] == ".claude2" && s["tabs"][&agent]["switching"].is_null()
    })
    .await;
    idle(&mut c, &agent).await;
    assert_eq!(state(&mut c).await["tabs"][&agent]["level"], 1);
    assert!(has_rules(&h, &agent));
    blocked(&mut c, &agent, 2).await;

    h.kill();
    h.run();
    let mut c = h.connect().await;
    idle(&mut c, &agent).await;
    blocked(&mut c, &agent, 3).await;

    type_line(&mut c, &agent, "/exit").await;
    until(&mut c, "the agent ended", |s| {
        s["tabs"][&agent]["agent"].is_null()
    })
    .await;
    type_line(&mut c, &agent, "claude").await;
    idle(&mut c, &agent).await;
    assert!(!has_rules(&h, &agent));
    blocked(&mut c, &agent, 4).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;

    h.reboot();
    h.run();
    let mut c = h.connect().await;
    resumed(&mut c, &agent).await;
    assert_eq!(state(&mut c).await["tabs"][&agent]["level"], 1);
    assert!(has_rules(&h, &agent));
    blocked(&mut c, &agent, 5).await;

    resumed(&mut c, &mine).await;
    assert!(state(&mut c).await["tabs"][&mine]["level"].is_null());
    assert!(!has_rules(&h, &mine));
    runs(&mut c, &mine, "gh pr merge 98").await;
}

#[tokio::test]
async fn an_agent_whose_level_is_not_noted_is_gated() {
    let (mut h, mut c) = host().await;
    let mine = own(&h, &mut c).await;
    let agent = start(&h, &mut c, &mine, Value::Null).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;

    h.kill();
    edit_noted(&h, &agent, |t| {
        for key in ["grant", "last_level", "by_chef"] {
            t.remove(key);
        }
    });
    let _ = std::fs::remove_dir_all(h.data().join("bus-dev/gate"));
    h.run();
    let mut c = h.connect().await;
    idle(&mut c, &agent).await;
    blocked(&mut c, &agent, 1).await;

    h.reboot();
    edit_noted(&h, &agent, |t| {
        for key in ["grant", "last_level", "by_chef", "started_by"] {
            t.remove(key);
        }
    });
    let _ = std::fs::remove_dir_all(h.data().join("bus-dev/gate"));
    h.run();
    let mut c = h.connect().await;
    resumed(&mut c, &agent).await;
    assert_eq!(state(&mut c).await["tabs"][&agent]["level"], 2);
    assert!(has_rules(&h, &agent));
    blocked(&mut c, &agent, 2).await;
}

#[tokio::test]
async fn an_agent_started_from_another_computer_is_gated_with_the_level_of_its_starter() {
    let [ha, hb]: [Host; 2] = computers(2, |h| {
        h.claude_account(".claude");
        h.fake_claude();
    })
    .try_into()
    .ok()
    .unwrap();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    for (c, name) in [(&mut a, "Alpha"), (&mut b, "Beta")] {
        consent(c).await;
        c.request("computer.rename", json!({"name": name}))
            .await
            .unwrap();
    }
    join(&mut b, &mut a).await;
    until(&mut a, "Beta", |s| {
        s["peers"][0]["online"] == true && s["peers"][0]["name"] == "Beta"
    })
    .await;
    let mine = own(&ha, &mut a).await;
    let reader = start(&ha, &mut a, &mine, json!(1)).await;
    for (nth, (by, level)) in [(&mine, 2), (&reader, 1)].into_iter().enumerate() {
        let task = json!({"task": "build", "computer": "Beta", "folder": hb.work()});
        let id = new_id(&ha.tool(by, "start_agent", task));
        let tab = id.split_once('/').unwrap().1;
        idle(&mut b, tab).await;
        assert_eq!(state(&mut b).await["tabs"][tab]["level"], level);
        assert!(has_rules(&hb, tab));
        blocked(&mut b, tab, 1 + nth as u32).await;
    }
}

#[tokio::test]
async fn a_started_agent_is_not_handed_to_codex_and_stays_where_it_is() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.codex_account(".codex");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    consent(&mut c).await;
    let mine = own(&h, &mut c).await;
    let agent = start(&h, &mut c, &mine, Value::Null).await;
    h.tool(&agent, "hand_over", json!({"account": "Codex"}));
    type_line(&mut c, &agent, "limit").await;
    expect_text(&mut c, &agent, "LIMIT HIT").await;
    tokio::time::sleep(Duration::from_secs(6)).await;
    let s = state(&mut c).await;
    assert!(s["tabs"][&agent]["switching"].is_null());
    let shown = text(&mut c, &agent).await;
    assert!(!shown.contains("FAKE CLAUDE BYE"), "{shown}");
    blocked(&mut c, &agent, 1).await;
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-C"])
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {err}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[tokio::test]
async fn a_worktree_starts_at_the_commit_of_the_remote() {
    let (h, mut c) = host().await;
    let other = h.work().join("other");
    std::fs::create_dir_all(&other).unwrap();
    git(
        &h.work(),
        &["init", "-q", "--bare", "-b", "main", "remote.git"],
    );
    git(&other, &["init", "-q", "-b", "main"]);
    git(&other, &["remote", "add", "origin", "../remote.git"]);
    let commit = |text: &str| {
        std::fs::write(other.join("a.txt"), text).unwrap();
        git(&other, &["add", "."]);
        git(&other, &["commit", "-q", "-m", text]);
        git(&other, &["push", "-q", "origin", "main"]);
        git(&other, &["rev-parse", "HEAD"])
    };
    commit("first");
    git(&h.work(), &["clone", "-q", "remote.git", "app"]);
    let newest = commit("second");
    let key = h.work().to_string_lossy().replace('\\', "/");
    for dir in [".claude", ".claude2"] {
        let file = h.home().join(dir).join(".claude.json");
        let mut config: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        config["projects"] = json!({key.as_str(): {"hasTrustDialogAccepted": true}});
        std::fs::write(file, config.to_string()).unwrap();
    }
    std::fs::write(
        h.home().join(".claude.json"),
        json!({"projects": {key.as_str(): {"hasTrustDialogAccepted": true}}}).to_string(),
    )
    .unwrap();

    let mine = own(&h, &mut c).await;
    let out = h.tool(
        &mine,
        "start_agent",
        json!({"task": "x", "folder": h.work().join("app"), "worktree": "feat/x"}),
    );
    let new: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    assert_eq!(new["base"]["commit"], newest.as_str(), "{out}");
    assert_eq!(new["base"]["branch"], "origin/main");
    assert!(new["note"].is_null(), "{out}");
    let made = Path::new(new["worktree"].as_str().unwrap());
    assert_eq!(git(made, &["rev-parse", "HEAD"]), newest);
    idle(&mut c, new["id"].as_str().unwrap()).await;
}
