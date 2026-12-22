#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use std::time::Duration;

fn listed(h: &Host, from: &str, id: &str) -> Value {
    let out = h.tool(from, "list_agents", json!({}));
    let all: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    all["others"]
        .as_array()
        .and_then(|o| o.iter().find(|a| a["id"] == id))
        .cloned()
        .unwrap_or(Value::Null)
}

async fn until_listed(h: &Host, from: &str, id: &str, what: &str, ok: impl Fn(&Value) -> bool) {
    for _ in 0..60 {
        if ok(&listed(h, from, id)) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    panic!("{what}: {}", listed(h, from, id));
}

#[tokio::test]
async fn model_and_effort_are_listed_and_set_while_running() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, a) = workspace(&h, &mut c).await;
    type_line(&mut c, &a, "claude").await;
    expect_text(&mut c, &a, "FAKE CLAUDE READY").await;
    until(&mut c, "known", |s| s["tabs"][&a]["agent"] == "claude").await;

    let out = h.tool(&a, "start_agent", json!({"task": "x", "folder": h.work()}));
    let new: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    let id = new["id"].as_str().unwrap().to_string();
    until_listed(&h, &a, &id, "started", |l| {
        l["status"] == "idle" && l["model"] == "sonnet" && l["effort"] == "medium"
    })
    .await;
    assert!(listed(&h, &a, &id)["started_by"].is_string());
    until(&mut c, "marked as started by an agent", |s| {
        s["workspaces"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["startedBy"].is_string())
    })
    .await;

    until(&mut c, "the new agent", |s| {
        s["tabs"][&id]["agent"] == "claude"
    })
    .await;
    let out = h.tool(
        &a,
        "control_agent",
        json!({"agent": id, "action": "set", "model": "haiku", "effort": "low"}),
    );
    assert!(out.contains("Typed"), "{out}");
    expect_text(&mut c, &id, "GOT: /model haiku").await;
    expect_text(&mut c, &id, "GOT: /effort low").await;
    let l = listed(&h, &a, &id);
    assert_eq!(
        (&l["model"], &l["effort"]),
        (&json!("haiku"), &json!("low"))
    );

    for bad in [
        json!({"agent": id, "action": "set"}),
        json!({"agent": id, "action": "set", "model": "-x"}),
        json!({"agent": id, "action": "set", "effort": "turbo"}),
    ] {
        let out = h.tool(&a, "control_agent", bad);
        assert!(
            out.contains("Say a model") || out.contains("not a"),
            "{out}"
        );
    }
}

#[tokio::test]
async fn an_agent_is_closed_only_at_once_when_the_user_said_so() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, a) = workspace(&h, &mut c).await;
    type_line(&mut c, &a, "claude").await;
    expect_text(&mut c, &a, "FAKE CLAUDE READY").await;
    let (_, b) = workspace(&h, &mut c).await;
    type_line(&mut c, &b, "claude").await;
    expect_text(&mut c, &b, "FAKE CLAUDE READY").await;
    until(&mut c, "both known", |s| {
        s["tabs"][&a]["agent"] == "claude" && s["tabs"][&b]["agent"] == "claude"
    })
    .await;

    let asked = h.tool(&a, "control_agent", json!({"agent": b, "action": "close"}));
    assert!(asked.contains("asked"), "{asked}");
    let claimed = h.tool(
        &a,
        "control_agent",
        json!({"agent": b, "action": "close", "by_user": true, "caller": "p-someone"}),
    );
    assert!(
        claimed.contains("asked"),
        "a claim in the arguments is no permission: {claimed}"
    );
    until(&mut c, "the question", |s| s["tabs"].get(&b).is_some()).await;

    let out = h.tool(&a, "start_agent", json!({"task": "x", "folder": h.work()}));
    let own: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    let own = own["id"].as_str().unwrap().to_string();
    until(&mut c, "the sub-session", |s| {
        s["tabs"][&own]["agent"] == "claude"
    })
    .await;
    for caller in ["desktop", b.as_str(), "p-nobody"] {
        let said = c
            .request(
                "agents.control",
                json!({"agent": own, "action": "close", "caller": caller}),
            )
            .await
            .unwrap();
        assert!(
            said["note"].as_str().is_some_and(|n| n.contains("asked")),
            "a claimed caller {caller:?} must not close at once: {said}"
        );
    }
    until(&mut c, "the tab is still there and rests", |s| {
        s["tabs"].get(&own).is_some() && s["tabs"][&own]["status"] == "idle"
    })
    .await;
    let closed = h.tool(
        &a,
        "control_agent",
        json!({"agent": own, "action": "close"}),
    );
    assert!(closed.contains("closed"), "{closed}");
    until(&mut c, "the tab is gone", |s| s["tabs"].get(&own).is_none()).await;
    assert!(c.request("state", json!({})).await.unwrap()["tabs"]
        .get(&b)
        .is_some());
    let ask = h.tool(&a, "control_agent", json!({"agent": b, "action": "sleep"}));
    assert!(ask.contains("asked"), "{ask}");
    until(&mut c, "the sleep question", |s| {
        s["tabs"][&b]["sleepAsked"].is_number()
    })
    .await;
    c.request("term.sleepask", json!({"tab": b})).await.unwrap();
    until(&mut c, "the question is gone", |s| {
        s["tabs"][&b]["sleepAsked"].is_null()
    })
    .await;
    let list: Value = serde_json::from_str(&h.tool(&a, "list_agents", json!({}))).unwrap();
    assert_ne!(list["others"][0]["status"], "asleep");
    c.request("term.sleepask", json!({"tab": b, "sleep": true}))
        .await
        .unwrap();
    until(&mut c, "asleep", |_| {
        let list: Value = serde_json::from_str(&h.tool(&a, "list_agents", json!({}))).unwrap();
        list["others"].as_array().is_some_and(|o| {
            o.iter()
                .any(|x| x["id"] == b.as_str() && x["status"] == "asleep")
        })
    })
    .await;
    let details: Value =
        serde_json::from_str(&h.tool(&a, "agent_details", json!({"agent": b}))).unwrap();
    assert_eq!(details["status"], "asleep", "{details}");
    let renamed = h.tool(
        &a,
        "control_agent",
        json!({"agent": b, "action": "rename", "name": "Dozing"}),
    );
    assert!(!renamed.contains("No such agent"), "{renamed}");
    let stopped = h.tool(&a, "control_agent", json!({"agent": b, "action": "stop"}));
    assert!(stopped.contains("asleep"), "{stopped}");

    let still = h.tool(&a, "control_agent", json!({"agent": b, "action": "sleep"}));
    assert!(still.contains("asleep already"), "{still}");
    let asked = h.tool(&a, "control_agent", json!({"agent": b, "action": "close"}));
    assert!(
        asked.contains("asked") && !asked.contains("wake it"),
        "{asked}"
    );
    until(&mut c, "the close question", |s| {
        s["tabs"][&b]["closeAsked"].is_number()
    })
    .await;
    let calls = h.claude_calls().len();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(listed(&h, &a, &b)["status"], "asleep");
    assert_eq!(h.claude_calls().len(), calls, "the question woke it");
    c.request("term.closeask", json!({"tab": b})).await.unwrap();
    until(&mut c, "the question is gone", |s| {
        s["tabs"][&b]["closeAsked"].is_null()
    })
    .await;
    assert_eq!(listed(&h, &a, &b)["status"], "asleep");
    h.tool(&a, "control_agent", json!({"agent": b, "action": "close"}));
    until(&mut c, "asked again", |s| {
        s["tabs"][&b]["closeAsked"].is_number()
    })
    .await;
    c.request("term.closeask", json!({"tab": b, "close": true}))
        .await
        .unwrap();
    until(&mut c, "closed without waking", |s| {
        s["tabs"].get(&b).is_none()
    })
    .await;
    assert_eq!(h.claude_calls().len(), calls, "closing woke it");
}

#[tokio::test]
async fn an_opened_agent_stays_with_its_session_over_names_and_restarts() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (lead, a) = workspace(&h, &mut c).await;
    type_line(&mut c, &a, "claude").await;
    expect_text(&mut c, &a, "FAKE CLAUDE READY").await;
    until(&mut c, "known", |s| s["tabs"][&a]["agent"] == "claude").await;
    let (own, _) = workspace(&h, &mut c).await;
    let out = h.tool(&a, "start_agent", json!({"task": "x", "folder": h.work()}));
    let new: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    let id = new["id"].as_str().unwrap().to_string();
    let s = until(&mut c, "the opened agent", |s| {
        s["tabs"][&id]["agent"] == "claude"
    })
    .await;
    let opened = s["workspaces"][1]["id"].as_str().unwrap().to_string();
    assert_eq!(ws(&s, &opened)["parent"], lead.as_str());
    assert!(ws(&s, &opened)["starter"].is_null());

    for workspace in [&lead, &own, &opened] {
        c.request(
            "workspace.rename",
            json!({"workspace": workspace, "name": "same"}),
        )
        .await
        .unwrap();
    }
    c.request("workspace.move", json!({"workspace": lead, "before": null}))
        .await
        .unwrap();
    let as_expected = |s: &Value| {
        let order: Vec<&str> = s["workspaces"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|w| w["id"].as_str())
            .collect();
        assert_eq!(order, [&own, &lead, &opened]);
        assert_eq!(ws(s, &opened)["parent"], lead.as_str());
        assert_eq!(ws(s, &opened)["startedBy"], "same");
        assert!(ws(s, &own)["parent"].is_null() && ws(s, &lead)["parent"].is_null());
    };
    as_expected(&state(&mut c).await);
    tokio::time::sleep(Duration::from_millis(1500)).await;

    h.kill();
    let file = h.data().join("state-dev").join("layout.json");
    let mut layout: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let old = layout.as_object_mut().unwrap();
    assert_eq!(old.remove("starters_recalled"), Some(json!(true)));
    for w in layout["workspaces"].as_array_mut().unwrap() {
        w.as_object_mut().unwrap().remove("starter");
    }
    std::fs::write(&file, layout.to_string()).unwrap();
    h.run();
    let mut c = h.connect().await;
    as_expected(&state(&mut c).await);

    c.request("workspace.close", json!({"workspace": lead, "force": true}))
        .await
        .unwrap();
    let s = state(&mut c).await;
    assert_eq!(s["workspaces"].as_array().unwrap().len(), 2);
    assert!(ws(&s, &opened)["parent"].is_null());
    assert!(ws(&s, &opened)["startedBy"].is_string());
}

fn started_with(h: &Host, before: usize) -> Vec<String> {
    for _ in 0..80 {
        let calls = h.claude_calls();
        if let Some(call) = calls.get(before..).and_then(|c| {
            c.iter().find(|c| {
                c["args"][0]
                    .as_str()
                    .is_some_and(|a| a.contains("New task"))
            })
        }) {
            return call["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap_or("").to_string())
                .collect();
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    panic!("no new agent started");
}

#[tokio::test]
async fn a_lite_agent_gets_only_the_servers_it_needs_and_keeps_them_on_takeover() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.claude_account(".claude2");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    for config in [
        h.home().join(".claude.json"),
        h.home().join(".claude2/.claude.json"),
    ] {
        let mut v: Value = std::fs::read_to_string(&config)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_else(|| json!({}));
        v["mcpServers"]["firecrawl"] =
            json!({"type": "stdio", "command": "fc", "args": [], "env": {}});
        v["mcpServers"]["other"] = json!({"type": "stdio", "command": "ot", "args": [], "env": {}});
        std::fs::write(&config, v.to_string()).unwrap();
    }
    let (_, a) = workspace(&h, &mut c).await;
    type_line(&mut c, &a, "claude").await;
    expect_text(&mut c, &a, "FAKE CLAUDE READY").await;
    until(&mut c, "known", |s| s["tabs"][&a]["agent"] == "claude").await;

    let before = h.claude_calls().len();
    let out = h.tool(
        &a,
        "start_agent",
        json!({"task": "x", "folder": h.work(), "account": "Claude 1", "mcp": ["firecrawl"], "tools": ["Read", "Bash(git:*)"]}),
    );
    let new: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    let id = new["id"].as_str().unwrap().to_string();
    let args = started_with(&h, before);
    let at = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .unwrap_or_else(|| panic!("{flag} in {args:?}"))
    };
    assert!(
        args.contains(&"--strict-mcp-config".to_string()),
        "{args:?}"
    );
    let file = &args[at("--mcp-config") + 1];
    assert_eq!(args[at("--tools") + 1], "Read,Bash(git:*)");
    let config: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let mut names: Vec<&str> = config["mcpServers"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["firecrawl", "shellrunner"],
        "no other server, no plugin server"
    );
    until_listed(&h, &a, &id, "lite", |l| {
        l["profile"] == "lite" && l["status"] == "idle"
    })
    .await;
    until(&mut c, "the new agent", |s| {
        s["tabs"][&id]["agent"] == "claude"
    })
    .await;

    let before = h.claude_calls().len();
    let out = h.tool(&id, "hand_over", json!({"account": "Claude 2"}));
    assert!(out.contains("Handover requested"), "{out}");
    for _ in 0..80 {
        if h.claude_calls().len() > before {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let resumed = &h.claude_calls()[before];
    let args: Vec<&str> = resumed["args"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        args.contains(&"--resume") && args.contains(&"--strict-mcp-config"),
        "{args:?}"
    );
    assert!(resumed.get("swallowed").is_none(), "{resumed}");
    let [.., dashes, prompt] = args.as_slice() else {
        panic!("{args:?}")
    };
    assert_eq!(*dashes, "--", "{args:?}");
    assert!(prompt.starts_with("[shellrunner] This session continues"));
    until(&mut c, "the new Claude runs", |s| {
        s["tabs"][&id]["switching"].is_null()
    })
    .await;
    assert!(
        h.claude_calls()
            .iter()
            .all(|c| c.get("swallowed").is_none()),
        "{:?}",
        h.claude_calls()
    );

    let before = h.claude_calls().len();
    h.tool(
        &a,
        "start_agent",
        json!({"task": "y", "folder": h.work(), "profile": "full"}),
    );
    let args = started_with(&h, before);
    assert!(
        !args.contains(&"--strict-mcp-config".to_string()),
        "{args:?}"
    );
    for bad in [
        json!({"task": "z", "folder": h.work(), "mcp": ["nonexistent"]}),
        json!({"task": "z", "folder": h.work(), "profile": "full", "mcp": ["firecrawl"]}),
        json!({"task": "z", "folder": h.work(), "profile": "tiny"}),
        json!({"task": "z", "folder": h.work(), "tools": ["Read; rm"]}),
    ] {
        let out = h.tool(&a, "start_agent", bad);
        assert!(!out.contains("\"id\""), "{out}");
    }
}
