#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use std::path::Path;

fn git(repo: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}");
}

fn repo(h: &Host) -> std::path::PathBuf {
    let repo = h.work().join("app");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "a").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    repo
}

async fn claude(h: &Host, c: &mut shellrunner_lib::proto::Client) -> String {
    let (_, tab) = workspace(h, c).await;
    type_line(c, &tab, "claude").await;
    expect_text(c, &tab, "FAKE CLAUDE READY").await;
    until(c, "agent known", |s| s["tabs"][&tab]["agent"] == "claude").await;
    tab
}

fn start(h: &Host, by: &str, args: Value) -> String {
    let out = h.tool(by, "start_agent", args);
    let new: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    new["id"].as_str().unwrap().to_string()
}

fn args_of(h: &Host, tab: &str) -> Vec<String> {
    h.claude_calls()
        .into_iter()
        .filter(|c| c["pane"] == tab)
        .flat_map(|c| serde_json::from_value::<Vec<String>>(c["args"].clone()).unwrap_or_default())
        .collect()
}

fn approvals(s: &Value) -> Vec<Value> {
    s["chef"]["approvals"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn state_of(s: &Value, id: &str) -> String {
    approvals(s)
        .iter()
        .find(|a| a["id"] == id)
        .map(|a| a["state"].as_str().unwrap_or("").to_string())
        .unwrap_or_default()
}

#[tokio::test]
async fn the_chefs_agents_ask_the_user_before_anything_leaves_the_computer() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    let repo = repo(&h);
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let chef = claude(&h, &mut c).await;

    c.request("chef.set", json!({"tab": chef, "on": true}))
        .await
        .unwrap();
    let worker = start(
        &h,
        &chef,
        json!({"task": "build it", "folder": repo, "name": "worker"}),
    );
    until(&mut c, "the worker", |s| {
        s["tabs"][&worker]["agent"] == "claude"
    })
    .await;
    assert_eq!(state(&mut c).await["tabs"][&worker]["level"], 2);
    let args = args_of(&h, &worker);
    assert!(
        args.contains(&"--settings".to_string()),
        "{args:?} {:?}",
        h.claude_calls()
    );
    let file = &args[args.iter().position(|a| a == "--settings").unwrap() + 1];
    let rules = std::fs::read_to_string(file).unwrap();
    assert!(
        rules.contains("agent gate") && rules.contains("$defaults"),
        "{rules}"
    );
    assert!(!rules.contains("bypass"), "{rules}");
    assert!(std::fs::read_to_string(h.context_log_path())
        .unwrap()
        .contains("level 2"));

    type_line(&mut c, &worker, "run git status").await;
    expect_text(&mut c, &worker, "RAN: git status").await;
    type_line(&mut c, &worker, "run git push origin main").await;
    expect_text(&mut c, &worker, "BLOCKED: git push origin main").await;
    let s = until(&mut c, "the request", |s| state_of(s, "A1") == "open").await;
    assert_eq!(
        approvals(&s)[0]["commands"],
        json!(["git push origin main"])
    );
    assert!(h
        .tool(&chef, "read_messages", json!({}))
        .contains("approval"));

    let listed = h.tool(&chef, "approvals", json!({}));
    assert!(
        listed.contains("A1") && listed.contains("git push origin main"),
        "{listed}"
    );
    assert!(h.tool(&worker, "approvals", json!({})).contains("Only"));
    let forged = h.tool(
        &worker,
        "approve",
        json!({"approvals": {"A1": ["git push origin main"]}}),
    );
    assert!(forged.contains("Only"), "{forged}");
    let by_chef = h.tool(
        &chef,
        "approve",
        json!({"approvals": {"A1": ["git push origin main"]}}),
    );
    assert!(by_chef.contains("Nothing was approved"), "{by_chef}");
    let say = |name: &str, args: Value| -> String {
        let reply = h.desktop(&[json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": name, "arguments": args}})]);
        reply[0]["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .to_string()
    };
    let before = say("approve", json!({"approvals": {"A1": "000000"}}));
    assert!(before.contains("Only the user says yes"), "{before}");
    assert!(say("approvals", json!({})).contains("may not"));
    c.request("setup.consent", json!({"desktop": true}))
        .await
        .unwrap();
    assert!(say("approvals", json!({})).contains("A1"));
    let transcript = h.work().join("chef.jsonl");
    let hook = json!({"hook_event_name": "Notification", "session_id": "chef",
        "transcript_path": transcript});
    h.helper(&["hook"], &chef, &hook.to_string());
    let yes_of_chef = |from: &str| -> String {
        let listed: Value = serde_json::from_str(&h.tool(&chef, "approvals", json!({}))).unwrap();
        let given = json!({"A1": listed["open"][0]["check"]});
        let lines = [
            json!({"type": "user", "origin": {"kind": from}, "message": {"content": "approve A1"}}),
            json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "t1",
                "name": "mcp__shellrunner__approve", "input": {"approvals": given}}]}}),
        ];
        std::fs::write(&transcript, lines.map(|l| l.to_string()).join("\n")).unwrap();
        h.tool(&chef, "approve", json!({"approvals": given}))
    };
    let by_agent = yes_of_chef("peer");
    assert!(by_agent.contains("not started by"), "{by_agent}");
    assert_eq!(state_of(&state(&mut c).await, "A1"), "open");

    let check = || -> String {
        let listed: Value = serde_json::from_str(&say("approvals", json!({}))).unwrap();
        assert!(listed["open"][0]["say"]
            .as_str()
            .unwrap()
            .contains("git push origin main"));
        listed["open"][0]["check"].as_str().unwrap().to_string()
    };
    let stale = check();
    std::fs::write(repo.join("a.txt"), "moved").unwrap();
    git(&repo, &["commit", "-q", "-am", "moved on"]);
    let wrong = say("approve", json!({"approvals": {"A1": stale}}));
    assert!(wrong.contains("does not fit"), "{wrong}");
    assert_eq!(state_of(&state(&mut c).await, "A1"), "open");

    let yes = say("approve", json!({"approvals": {"A1": check()}}));
    assert!(yes.contains("A1"), "{yes}");
    let s = until(&mut c, "who said yes", |s| state_of(s, "A1") == "approved").await;
    assert_eq!(
        approvals(&s)[0]["by"],
        "user through the Claude desktop app"
    );
    let asked = h.tool(
        &worker,
        "request_approval",
        json!({"action": "Tag it", "commands": ["git tag v9.0.0"], "reason": "done"}),
    );
    assert!(asked.contains("A2"), "{asked}");
    let listed: Value = serde_json::from_str(&h.tool(&chef, "approvals", json!({}))).unwrap();
    let given = json!({"A2": listed["open"][0]["check"]});
    h.tool(&chef, "read_messages", json!({}));
    let words =
        json!({"type": "user", "origin": {"kind": "human"}, "message": {"content": "approve A2"}});
    let call = json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "t2",
        "name": "mcp__shellrunner__approve", "input": {"approvals": given}}]}});
    // The woken chef's own hooks name its transcript again, so ours is named until it holds.
    let approve = || -> String {
        std::fs::write(&transcript, format!("{words}\n")).unwrap();
        h.helper(&["hook"], &chef, &hook.to_string());
        let (file, late) = (transcript.clone(), format!("{words}\n{call}\n"));
        let writer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1200));
            std::fs::write(file, late).unwrap();
        });
        let said = h.tool(&chef, "approve", json!({"approvals": given}));
        writer.join().unwrap();
        said
    };
    let mut forged = String::new();
    for _ in 0..5 {
        forged = approve();
        if forged.contains("did not see") {
            break;
        }
    }
    assert!(forged.contains("did not see"), "{forged}");
    assert_eq!(state_of(&state(&mut c).await, "A2"), "open");
    let mut typed = String::new();
    for _ in 0..5 {
        type_line(&mut c, &chef, "approve A2").await;
        expect_text(&mut c, &chef, "GOT: approve A2").await;
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        typed = approve();
        if !typed.contains("Nothing was approved") {
            break;
        }
    }
    assert!(typed.contains("A2"), "{typed}");
    let s = until(&mut c, "the chef passed it on", |s| {
        state_of(s, "A2") == "approved"
    })
    .await;
    assert!(approvals(&s)
        .iter()
        .any(|a| a["by"] == "user through the chef session"));
    assert!(h
        .tool(&worker, "read_messages", json!({}))
        .contains("granted by the user"));
    std::fs::write(repo.join("a.txt"), "b").unwrap();
    git(&repo, &["commit", "-q", "-am", "second"]);
    type_line(&mut c, &worker, "run git push origin feat/x").await;
    expect_text(&mut c, &worker, "RAN: git push origin feat/x").await;
    type_line(&mut c, &worker, "run git push origin main").await;
    expect_text(&mut c, &worker, "RAN: git push origin main").await;
    until(&mut c, "the approval kept after a new commit", |s| {
        state_of(s, "A1") == "done"
    })
    .await;

    type_line(&mut c, &worker, "run git push").await;
    expect_text(&mut c, &worker, "BLOCKED: git push").await;
    until(&mut c, "a bare push on main", |s| {
        state_of(s, "A3") == "open"
    })
    .await;
    c.request("approvals.decide", json!({"ids": ["A3"], "approve": false}))
        .await
        .unwrap();
    type_line(&mut c, &worker, "run git push --tags").await;
    until(&mut c, "a tag", |s| state_of(s, "A4") == "open").await;
    c.request("approvals.decide", json!({"ids": ["A4"], "approve": false}))
        .await
        .unwrap();

    type_line(&mut c, &worker, "run gh pr create --fill").await;
    expect_text(&mut c, &worker, "RAN: gh pr create --fill").await;
    type_line(
        &mut c,
        &worker,
        "run gh pr create --fill && gh pr merge 5 --auto",
    )
    .await;
    until(&mut c, "a merge in a chain", |s| {
        state_of(s, "A5") == "open"
    })
    .await;
    c.request("approvals.decide", json!({"ids": ["A5"], "approve": false}))
        .await
        .unwrap();

    type_line(&mut c, &worker, "run gh pr merge 5 --squash").await;
    until(&mut c, "a new request", |s| state_of(s, "A6") == "open").await;
    c.request("approvals.decide", json!({"ids": ["A6"], "approve": true}))
        .await
        .unwrap();
    type_line(&mut c, &worker, "run gh pr merge 5 --squash").await;
    expect_text(&mut c, &worker, "RAN: gh pr merge 5 --squash").await;
    until(&mut c, "used once", |s| state_of(s, "A6") == "done").await;
    type_line(&mut c, &worker, "run gh pr merge 5 --squash").await;
    until(&mut c, "asked again", |s| state_of(s, "A7") == "open").await;
    c.request(
        "approvals.decide",
        json!({"ids": ["A7"], "approve": false, "note": "not today"}),
    )
    .await
    .unwrap();
    assert!(h
        .tool(&worker, "read_messages", json!({}))
        .contains("not today"));

    let asked = h.tool(
        &worker,
        "request_approval",
        json!({"action": "Merge and release", "commands": ["gh pr merge 1 --squash", "gh release create v1"], "reason": "done", "ci": "green"}),
    );
    assert!(asked.contains("A8"), "{asked}");
    let own = h.tool(
        &chef,
        "request_approval",
        json!({"action": "Merge the pull request", "commands": ["gh pr merge 2 --squash"], "reason": "done"}),
    );
    assert!(own.contains("A9"), "{own}");
    let mine = || -> Value {
        let listed: Value = serde_json::from_str(&h.tool(&chef, "approvals", json!({}))).unwrap();
        listed["own"][0].clone()
    };
    assert_eq!(mine()["state"], "open");
    let by_itself = h.tool(&chef, "approve", json!({"approvals": {"A9": "000000"}}));
    assert!(by_itself.contains("Nothing was approved"), "{by_itself}");
    c.request("approvals.decide", json!({"ids": ["A9"], "approve": true}))
        .await
        .unwrap();
    assert_eq!(mine()["state"], "approved");
    assert_eq!(mine()["by"], "user in the window");
    assert!(mine()["decided_minutes_ago"].is_u64());
    let ask = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
    let told = h.helper(&["mcp"], &worker, &format!("{ask}\n"));
    assert!(told.contains("CHEF SESSION"), "{told}");
    let to_chef = h.helper(&["mcp"], &chef, &format!("{ask}\n"));
    assert!(!to_chef.contains("CHEF SESSION"), "{to_chef}");
    h.tool(
        &chef,
        "send_message",
        json!({"to": worker, "message": "hello"}),
    );
    let got = h.tool(&worker, "read_messages", json!({}));
    assert!(got.contains("CHEF SESSION"), "{got}");
    let reader = start(
        &h,
        &chef,
        json!({"task": "read", "folder": repo, "level": 1}),
    );
    until(&mut c, "the reader", |s| {
        s["tabs"][&reader]["level"] == 1 && s["tabs"][&reader]["agent"] == "claude"
    })
    .await;
    let args = args_of(&h, &reader);
    let file = &args[args.iter().position(|a| a == "--settings").unwrap() + 1];
    assert!(std::fs::read_to_string(file).unwrap().contains("\"Edit\""));

    h.kill();
    h.run();
    let mut c = h.connect().await;
    let s = until(&mut c, "approvals kept", |s| state_of(s, "A8") == "open").await;
    assert_eq!(state_of(&s, "A7"), "denied");
    assert!(s["chef"]["record"].as_array().unwrap().len() > 5);
}

#[tokio::test]
async fn an_agent_started_while_the_chefs_own_agent_restarts_is_still_steered() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    let repo = repo(&h);
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let chef = claude(&h, &mut c).await;
    c.request("chef.set", json!({"tab": chef, "on": true}))
        .await
        .unwrap();
    type_line(&mut c, &chef, "/exit").await;
    until(&mut c, "the chef's agent gone", |s| {
        s["tabs"][&chef]["agent"].is_null()
    })
    .await;
    let worker = start(&h, &chef, json!({"task": "build it", "folder": repo}));
    until(&mut c, "the worker", |s| {
        s["tabs"][&worker]["agent"] == "claude"
    })
    .await;
    assert_eq!(state(&mut c).await["tabs"][&worker]["level"], 2);
    assert!(args_of(&h, &worker).contains(&"--settings".to_string()));
}

#[tokio::test]
async fn a_steered_agent_that_ended_comes_back_with_the_level_it_had() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    let repo = repo(&h);
    h.run();
    let (reader, helper) = {
        let mut c = h.connect().await;
        c.request("setup.consent", json!({"allowTools": false}))
            .await
            .unwrap();
        let chef = claude(&h, &mut c).await;
        c.request("chef.set", json!({"tab": chef, "on": true}))
            .await
            .unwrap();
        let reader = start(
            &h,
            &chef,
            json!({"task": "read it", "folder": repo, "level": 1}),
        );
        let builder = start(&h, &chef, json!({"task": "build it", "folder": repo}));
        until(&mut c, "the builder", |s| {
            s["tabs"][&builder]["agent"] == "claude"
        })
        .await;
        let helper = start(&h, &builder, json!({"task": "help", "folder": repo}));
        for tab in [&reader, &helper] {
            until(&mut c, "the agent idle", |s| {
                s["tabs"][tab]["agent"] == "claude" && s["tabs"][tab]["status"] == "idle"
            })
            .await;
            type_line(&mut c, tab, "/exit").await;
            until(&mut c, "the agent gone", |s| {
                s["tabs"][tab]["agent"].is_null() && s["tabs"][tab]["level"].is_null()
            })
            .await;
            type_line(&mut c, tab, "claude").await;
            until(&mut c, "the agent back", |s| {
                s["tabs"][tab]["agent"] == "claude" && s["tabs"][tab]["status"] == "idle"
            })
            .await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        (reader, helper)
    };
    h.reboot();
    h.run();
    let mut c = h.connect().await;
    for (tab, level) in [(&reader, 1), (&helper, 2)] {
        c.request("term.attach", json!({"tab": tab})).await.unwrap();
        until(&mut c, "the agent resumed", |s| {
            s["tabs"][tab]["status"] == "idle"
        })
        .await;
        assert_eq!(state(&mut c).await["tabs"][tab]["level"], level);
    }
}
