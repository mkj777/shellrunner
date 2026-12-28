#![cfg(windows)]

use crate::common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;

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

fn start(h: &Host, by: &str, args: Value) -> Value {
    let out = h.tool(by, "start_agent", args);
    serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"))
}

fn tools(h: &Host, tab: &str) -> Vec<String> {
    let ask = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}});
    let out: Value = serde_json::from_str(h.helper(&["mcp"], tab, &format!("{ask}\n")).trim())
        .unwrap_or_default();
    out["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t["name"].as_str().map(str::to_owned))
        .collect()
}

fn instructions(h: &Host, tab: &str) -> String {
    let ask = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
    h.helper(&["mcp"], tab, &format!("{ask}\n"))
}

#[tokio::test]
async fn a_former_chef_goes_on_as_a_session_the_user_opened() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    consent(&mut c).await;
    let former = own(&h, &mut c).await;
    let worker = start(&h, &former, json!({"task": "build it", "folder": h.work()}));
    let worker = worker["id"].as_str().unwrap().to_string();
    idle(&mut c, &worker).await;
    h.saved("its session", |l| {
        l["tabs"][&worker]["agent"]["session"].is_string()
    })
    .await;

    h.kill();
    let state_dir = h.data().join("state-dev");
    let file = state_dir.join("layout.json");
    let mut layout: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let noted = layout["tabs"][&worker].as_object_mut().unwrap();
    for key in ["grant", "last_level", "started_by", "started"] {
        noted.remove(key);
    }
    noted.insert("by_chef".into(), json!(true));
    std::fs::write(&file, layout.to_string()).unwrap();
    let settings = state_dir.join("settings.json");
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
    saved["chef"] = json!({"on": true, "tab": former, "session": "s-former"});
    std::fs::write(&settings, saved.to_string()).unwrap();

    h.run();
    let mut c = h.connect().await;
    let s = state(&mut c).await;
    assert!(s.get("chef").is_none(), "{}", s["chef"]);
    assert!(s["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .all(|w| w.get("chef").is_none()));
    let saved: Value = serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
    assert!(saved.get("chef").is_none(), "{saved}");
    assert_eq!(saved["consented"], true);

    idle(&mut c, &worker).await;

    let offered = tools(&h, &former);
    for has in [
        "start_task",
        "tasks",
        "send_message",
        "list_agents",
        "read_agent_transcript",
    ] {
        assert!(offered.contains(&has.to_string()), "{has} {offered:?}");
    }
    for lacks in [
        "subscribe",
        "start_agent",
        "finish_task",
        "approvals",
        "approve",
    ] {
        assert!(!offered.contains(&lacks.to_string()), "{lacks} {offered:?}");
    }
    let started = tools(&h, &worker);
    for lacks in ["subscribe", "approvals", "start_task"] {
        assert!(!started.contains(&lacks.to_string()), "{lacks} {started:?}");
    }
    for tab in [&former, &worker] {
        let told = instructions(&h, tab);
        assert!(!told.to_lowercase().contains("chef"), "{told}");
    }
    let gone = h.tool(&former, "subscribe", json!({"agent": worker}));
    assert!(!gone.contains("events"), "{gone}");
}

#[tokio::test]
async fn between_computers_every_session_talks_without_a_chef() {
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
    let bid = state(&mut a).await["peers"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mine = own(&ha, &mut a).await;
    let theirs = own(&hb, &mut b).await;

    let sent = ha.tool(
        &mine,
        "send_message",
        json!({"to": format!("@{bid}/{theirs}"), "message": "are you there"}),
    );
    assert!(sent.contains("Sent to"), "{sent}");
    assert!(
        eventually(|| {
            hb.tool(&theirs, "read_messages", json!({}))
                .contains("are you there")
                || hb.prompt_context().contains("are you there")
        })
        .await
    );

    let listed = ha.tool(&mine, "list_agents", json!({}));
    let listed: Value = serde_json::from_str(&listed).unwrap_or_else(|_| panic!("{listed}"));
    assert!(listed.get("across").is_none(), "{listed}");
    assert!(listed["computers"][0].get("chef").is_none(), "{listed}");
    assert!(listed["computers"][0].get("note").is_none(), "{listed}");
    assert!(listed["others"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["id"] == format!("@{bid}/{theirs}")));

    let task = json!({"task": "build", "computer": "Beta", "folder": hb.work()});
    let started = start(&ha, &mine, task);
    assert!(started.get("forwarded").is_none(), "{started}");
    let tab = started["id"].as_str().unwrap().split_once('/').unwrap().1;
    idle(&mut b, tab).await;
}

#[tokio::test]
async fn close_requests_of_one_caller_are_one_question_and_only_a_resting_agent_closes_at_once() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    consent(&mut c).await;
    let mine = own(&h, &mut c).await;
    let mut started = Vec::new();
    for _ in 0..3 {
        let id = start(&h, &mine, json!({"task": "look", "folder": h.work()}));
        let id = id["id"].as_str().unwrap().to_string();
        idle(&mut c, &id).await;
        started.push(id);
    }

    c.request(
        "term.input",
        json!({"tab": started[0], "data": "my draft", "user": true}),
    )
    .await
    .unwrap();
    expect_text(&mut c, &started[0], "my draft").await;
    let drafted = h.tool(
        &mine,
        "control_agent",
        json!({"agent": started[0], "action": "close"}),
    );
    assert!(drafted.contains("asked"), "{drafted}");
    c.request("term.closeask", json!({"tab": started[0]}))
        .await
        .unwrap();

    for tab in [&started[1], &started[2], &mine] {
        let asked = h.tool(
            &started[0],
            "control_agent",
            json!({"agent": tab, "action": "close"}),
        );
        assert!(asked.contains("asked"), "{asked}");
    }
    let s = until(&mut c, "one question for all", |s| {
        s["tabs"][&started[1]]["closeWith"]
            .as_array()
            .is_some_and(|w| w.len() == 2)
    })
    .await;
    assert!(s["tabs"][&started[1]]["closeWith"]
        .to_string()
        .contains(&mine));
    c.request("term.closeask", json!({"tab": started[1], "all": true}))
        .await
        .unwrap();
    let s = until(&mut c, "Keep answered them all", |s| {
        [&started[1], &started[2], &mine]
            .iter()
            .all(|t| s["tabs"][t]["closeAsked"].is_null())
    })
    .await;
    assert!(s["tabs"].get(&mine).is_some());

    let closed = h.tool(
        &mine,
        "control_agent",
        json!({"agent": started[2], "action": "close"}),
    );
    assert!(closed.contains("are closed"), "{closed}");
    until(&mut c, "the resting agent is gone", |s| {
        s["tabs"].get(&started[2]).is_none()
    })
    .await;
}

#[tokio::test]
async fn a_session_the_user_opened_closes_resting_agents_of_other_sessions() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    consent(&mut c).await;
    let gone = own(&h, &mut c).await;
    let mine = own(&h, &mut c).await;
    let users = own(&h, &mut c).await;
    let mut started = Vec::new();
    for _ in 0..4 {
        let id = start(&h, &gone, json!({"task": "look", "folder": h.work()}));
        let id = id["id"].as_str().unwrap().to_string();
        idle(&mut c, &id).await;
        started.push(id);
    }
    let [one, two, three, busy] = &started[..] else {
        unreachable!()
    };
    leave(&mut c, &gone).await;
    let act = |h: &Host, by: &str, agent: &str, action: &str| {
        h.tool(
            by,
            "control_agent",
            json!({"agent": agent, "action": action}),
        )
    };

    for action in ["close", "sleep"] {
        for (by, agent) in [(one, two), (one, &mine), (&mine, &users)] {
            let said = act(&h, by, agent, action);
            assert!(said.contains("was asked"), "{by} {action} {agent}: {said}");
        }
    }
    let claims = json!({"agent": two, "action": "close", "caller": mine, "started_by": one});
    let said = h.tool(one, "control_agent", claims);
    assert!(said.contains("was asked"), "a claim counts nothing: {said}");

    c.request(
        "term.input",
        json!({"tab": one, "data": "my draft", "user": true}),
    )
    .await
    .unwrap();
    expect_text(&mut c, one, "my draft").await;
    let prompt = json!({"hook_event_name": "UserPromptSubmit", "session_id": "11111111-2222-3333-4444-555555555555", "cwd": h.work()});
    h.helper(&["hook"], busy, &prompt.to_string());
    until(&mut c, "it works", |s| {
        s["tabs"][busy]["status"] == "working"
    })
    .await;
    for agent in [one, busy] {
        let said = act(&h, &mine, agent, "close");
        assert!(said.contains("was asked"), "{said}");
    }

    let said = act(&h, &mine, two, "sleep");
    assert!(said.contains("sleeps"), "{said}");
    let said = act(&h, &mine, two, "close");
    assert!(said.contains("are closed"), "{said}");

    h.saved("the closed one and the transcript", |l| {
        l["tabs"].get(two).is_none() && l["tabs"][&users]["agent"]["transcript"].is_string()
    })
    .await;
    h.kill();
    let file = h.data().join("state-dev").join("layout.json");
    let layout: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let transcript = layout["tabs"][&users]["agent"]["transcript"]
        .as_str()
        .unwrap();
    let task = json!({"type": "user", "message": {"content": "[shellrunner] New task from lead."}});
    std::fs::write(transcript, task.to_string()).unwrap();
    h.run();
    let mut c = h.connect().await;
    idle(&mut c, one).await;
    idle(&mut c, three).await;
    for by in [one, &users] {
        let said = act(&h, by, three, "close");
        assert!(said.contains("was asked"), "after a restart: {said}");
    }
    let s = state(&mut c).await;
    let workspace = s["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["root"].to_string().contains(&format!("\"{three}\"")))
        .unwrap()["id"]
        .clone();
    for pinned in [true, false] {
        let pin = json!({"workspace": workspace, "pinned": pinned});
        c.request("workspace.pin", pin).await.unwrap();
        if pinned {
            let said = act(&h, &mine, three, "close");
            assert!(said.contains("was asked"), "pinned: {said}");
        }
    }
    let said = act(&h, &mine, three, "close");
    assert!(said.contains("are closed"), "after a restart: {said}");
    let s = until(&mut c, "closed", |s| s["tabs"].get(three).is_none()).await;
    for tab in [one, busy, &mine, &users] {
        assert!(s["tabs"].get(tab).is_some(), "{tab}");
    }
}
