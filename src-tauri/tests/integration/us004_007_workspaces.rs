#![cfg(windows)]

use crate::common::*;
use serde_json::json;

#[tokio::test]
async fn workspaces_are_created_renamed_pinned_and_closed() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (first, _) = workspace(&h, &mut c).await;
    let (second, _) = workspace(&h, &mut c).await;

    c.request(
        "workspace.rename",
        json!({"workspace": second, "name": "release"}),
    )
    .await
    .unwrap();
    c.request(
        "workspace.pin",
        json!({"workspace": second, "pinned": true}),
    )
    .await
    .unwrap();
    let s = state(&mut c).await;
    assert_eq!(s["workspaces"][0]["id"], second.as_str(), "pinned first");
    assert_eq!(ws(&s, &second)["name"], "release");
    assert_eq!(ws(&s, &first)["name"], "work", "named after the folder");
    assert_eq!(ws(&s, &second)["renamed"], true);
    c.request(
        "workspace.rename",
        json!({"workspace": first, "name": "work"}),
    )
    .await
    .unwrap();
    let s = state(&mut c).await;
    assert_eq!(ws(&s, &first)["renamed"], false, "the name was kept");

    c.request("workspace.close", json!({"workspace": second}))
        .await
        .unwrap();
    let s = state(&mut c).await;
    assert_eq!(s["workspaces"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_workspace_can_open_on_top_below_the_pinned_ones() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (pinned, _) = workspace(&h, &mut c).await;
    let (old, _) = workspace(&h, &mut c).await;
    c.request(
        "workspace.pin",
        json!({"workspace": pinned, "pinned": true}),
    )
    .await
    .unwrap();
    let made = c
        .request("workspace.create", json!({"cwd": h.work(), "top": true}))
        .await
        .unwrap();
    let new = made["workspace"].as_str().unwrap();
    let (last, _) = workspace(&h, &mut c).await;
    let s = state(&mut c).await;
    let order: Vec<_> = s["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["id"].as_str().unwrap())
        .collect();
    assert_eq!(order, [&pinned, new, &old, &last]);
}

#[tokio::test]
async fn the_name_stays_once_a_second_tab_opens() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (id, tab) = workspace(&h, &mut c).await;
    std::fs::create_dir_all(h.work().join("alpha")).unwrap();
    type_line(&mut c, &tab, "cd alpha").await;
    until(&mut c, "name follows the first terminal", |s| {
        ws(s, &id)["name"] == "alpha"
    })
    .await;
    c.request("tab.new", json!({"workspace": id, "kind": "term"}))
        .await
        .unwrap();
    type_line(&mut c, &tab, "cd ..").await;
    until(&mut c, "folder followed", |s| {
        s["tabs"][&tab]["cwd"]
            .as_str()
            .is_some_and(|d| d.ends_with("work"))
    })
    .await;
    assert_eq!(ws(&state(&mut c).await, &id)["name"], "alpha");
}

#[tokio::test]
async fn closing_a_working_agent_asks_first() {
    let h = Host::start();
    h.claude_account(".claude");
    h.fake_claude();
    let mut c = h.connect().await;
    let (id, tab) = workspace(&h, &mut c).await;
    type_line(&mut c, &tab, "claude").await;
    until(&mut c, "agent known", |s| {
        s["tabs"][&tab]["agent"] == "claude"
    })
    .await;

    h.helper(
        &["hook"],
        &tab,
        &json!({"hook_event_name": "UserPromptSubmit", "session_id": "11111111-2222-3333-4444-555555555555", "cwd": h.work()}).to_string(),
    );
    until(&mut c, "working", |s| s["tabs"][&tab]["busy"] == true).await;

    let err = c
        .request("tab.close", json!({"tab": tab}))
        .await
        .unwrap_err();
    assert!(err.starts_with("agent_running"), "{err}");
    let err = c
        .request("workspace.close", json!({"workspace": id}))
        .await
        .unwrap_err();
    assert!(err.starts_with("agent_running"), "{err}");
    c.request("workspace.close", json!({"workspace": id, "force": true}))
        .await
        .unwrap();
}

#[tokio::test]
async fn an_agent_that_waits_for_input_closes_without_asking() {
    let h = Host::start();
    h.claude_account(".claude");
    h.fake_claude();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    let (_, _other) = workspace(&h, &mut c).await;
    type_line(&mut c, &tab, "claude").await;
    until(&mut c, "agent known", |s| {
        s["tabs"][&tab]["agent"] == "claude"
    })
    .await;
    c.request("tab.close", json!({"tab": tab})).await.unwrap();
}

#[tokio::test]
async fn an_interrupted_agent_no_longer_counts_as_working() {
    let h = Host::start();
    h.claude_account(".claude");
    h.fake_claude();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    let (_, _other) = workspace(&h, &mut c).await;
    type_line(&mut c, &tab, "claude").await;
    expect_text(&mut c, &tab, "FAKE CLAUDE READY").await;
    let turn = h.hold_turns();
    type_line(&mut c, &tab, "interrupted").await;
    until(&mut c, "working", |s| s["tabs"][&tab]["busy"] == true).await;
    drop(turn);
    until(&mut c, "stopped", |s| s["tabs"][&tab]["busy"] == false).await;
    c.request("tab.close", json!({"tab": tab})).await.unwrap();
}

#[tokio::test]
async fn panes_split_hold_tabs_and_close_with_their_last_one() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (id, tab) = workspace(&h, &mut c).await;
    let right = c
        .request("tab.split", json!({"tab": tab, "dir": "row"}))
        .await
        .unwrap()["tab"]
        .as_str()
        .unwrap()
        .to_string();
    let s = state(&mut c).await;
    let root = &ws(&s, &id)["root"];
    assert_eq!(root["type"], "split");
    assert_eq!(root["dir"], "row");
    assert_eq!(panes(root).len(), 2);

    c.request(
        "split.ratio",
        json!({"workspace": id, "split": root["id"], "ratio": 0.95}),
    )
    .await
    .unwrap();
    let s = state(&mut c).await;
    assert_eq!(ws(&s, &id)["root"]["ratio"], 0.85, "never closed by drag");

    c.request("tab.close", json!({"tab": right})).await.unwrap();
    let s = state(&mut c).await;
    assert_eq!(ws(&s, &id)["root"]["type"], "pane");
}

#[tokio::test]
async fn a_detached_tab_keeps_running_and_shows_in_any_pane() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    let (other, other_tab) = workspace(&h, &mut c).await;
    type_line(&mut c, &tab, "$global:kept = 'detached-value'").await;
    c.request("tab.detach", json!({"tab": tab})).await.unwrap();
    let s = state(&mut c).await;
    assert_eq!(s["detached"][0], tab.as_str());
    assert_eq!(s["workspaces"].as_array().unwrap().len(), 1);

    let pane = panes(&ws(&s, &other)["root"])[0]["id"].clone();
    c.request("tab.show", json!({"tab": tab, "pane": pane}))
        .await
        .unwrap();
    let s = state(&mut c).await;
    assert_eq!(s["detached"].as_array().unwrap().len(), 0);
    assert_eq!(
        panes(&ws(&s, &other)["root"])[0]["tabs"],
        json!([other_tab, tab])
    );
    type_line(&mut c, &tab, "$kept").await;
    expect_text(&mut c, &tab, "detached-value").await;
}

#[tokio::test]
async fn layout_folders_and_names_are_restored() {
    let mut h = Host::dirs();
    h.run();
    let (id, tab, right) = {
        let mut c = h.connect().await;
        let (id, tab) = workspace(&h, &mut c).await;
        let right = c
            .request("tab.split", json!({"tab": tab, "dir": "col"}))
            .await
            .unwrap()["tab"]
            .as_str()
            .unwrap()
            .to_string();
        c.request("tab.rename", json!({"tab": right, "name": "logs"}))
            .await
            .unwrap();
        c.request(
            "tab.new",
            json!({"workspace": id, "kind": "browser", "url": "http://localhost:3000/"}),
        )
        .await
        .unwrap();
        std::fs::create_dir_all(h.work().join("kept")).unwrap();
        type_line(&mut c, &tab, "cd kept").await;
        until(&mut c, "folder followed", |s| {
            s["tabs"][&tab]["cwd"]
                .as_str()
                .is_some_and(|d| d.ends_with("kept"))
        })
        .await;
        h.saved("the folder", |l| {
            let cwd = l["tabs"][&tab]["cwd"].as_str();
            cwd.is_some_and(|d| d.ends_with("kept"))
        })
        .await;
        (id, tab, right)
    };
    h.kill();
    h.run();
    let mut c = h.connect().await;
    let s = state(&mut c).await;
    let all = panes(&ws(&s, &id)["root"]);
    assert_eq!(ws(&s, &id)["root"]["dir"], "col");
    assert_eq!(all.len(), 2);
    assert_eq!(s["tabs"][&right]["name"], "logs");
    assert!(s["tabs"]
        .as_object()
        .unwrap()
        .values()
        .any(|t| t["url"] == "http://localhost:3000/"));
    expect_text(&mut c, &tab, "kept> ").await;
}

#[tokio::test]
async fn a_link_opens_in_the_browser_tab_or_a_new_pane() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (id, tab) = workspace(&h, &mut c).await;
    c.request(
        "tab.link",
        json!({"tab": tab, "url": "http://localhost:1/a"}),
    )
    .await
    .unwrap();
    c.request(
        "tab.link",
        json!({"tab": tab, "url": "http://localhost:1/b"}),
    )
    .await
    .unwrap();
    let s = state(&mut c).await;
    let all = panes(&ws(&s, &id)["root"]);
    assert_eq!(all.len(), 2, "one new pane, then reused");
    let browser = all[1]["tabs"][0].as_str().unwrap();
    assert_eq!(all[1]["tabs"].as_array().unwrap().len(), 1);
    assert_eq!(s["tabs"][browser]["url"], "http://localhost:1/b");
    let late = json!({"tab": browser, "url": "http://localhost:1/a", "title": "A"});
    c.request("tab.url", late).await.unwrap();
    let to = json!({"tab": browser, "url": "http://localhost:1/b"});
    let told = |c: &shellrunner_lib::proto::Client| {
        let mut all = c.events.iter();
        all.any(|e| e["event"] == "navigate" && e["data"] == to)
    };
    assert!(
        c.wait(PATIENCE, told).await,
        "a late report of the page before takes the link away"
    );
    let err = c
        .request(
            "tab.link",
            json!({"tab": tab, "url": "javascript:alert(1)"}),
        )
        .await
        .unwrap_err();
    assert!(err.contains("address"), "{err}");
}

#[tokio::test]
async fn a_waiting_terminal_is_marked_until_it_is_looked_at() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (id, tab) = workspace(&h, &mut c).await;
    let (_, _other) = workspace(&h, &mut c).await;
    type_line(
        &mut c,
        &tab,
        "Start-Sleep 1; Write-Host -NoNewline \"$([char]7)\"",
    )
    .await;
    until(&mut c, "marked", |s| ws(s, &id)["waiting"] == 1).await;
    assert!(
        c.wait(PATIENCE, |c| c.events.iter().any(|e| e["event"]
            == "notify"
            && e["data"]["tab"] == tab.as_str()))
            .await,
        "the window is asked to notify"
    );
    c.request("focus", json!({"tab": tab})).await.unwrap();
    until(&mut c, "mark cleared", |s| ws(s, &id)["waiting"] == 0).await;
}

#[tokio::test]
async fn the_terminal_being_looked_at_is_not_marked() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (id, tab) = workspace(&h, &mut c).await;
    c.request("focus", json!({"tab": tab})).await.unwrap();
    type_line(&mut c, &tab, "Write-Host -NoNewline \"$([char]7)\"; 'rang'").await;
    expect_text(&mut c, &tab, "rang").await;
    assert_eq!(ws(&state(&mut c).await, &id)["waiting"], 0);
}

#[tokio::test]
async fn a_working_agent_is_shown_and_marked_when_done() {
    let h = Host::start();
    h.claude_account(".claude");
    let mut c = h.connect().await;
    let (id, tab) = workspace(&h, &mut c).await;
    let (_, _other) = workspace(&h, &mut c).await;
    let hook = |name: &str| {
        h.helper(
            &["hook"],
            &tab,
            &json!({"hook_event_name": name, "session_id": "11111111-2222-3333-4444-555555555555", "cwd": h.work()}).to_string(),
        )
    };
    hook("UserPromptSubmit");
    until(&mut c, "working", |s| {
        s["tabs"][&tab]["busy"] == true && ws(s, &id)["busy"] == true
    })
    .await;
    hook("Stop");
    until(&mut c, "done and marked", |s| {
        s["tabs"][&tab]["busy"] == false && ws(s, &id)["waiting"] == 1
    })
    .await;
}
