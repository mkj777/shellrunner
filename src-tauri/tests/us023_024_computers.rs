#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;

/// Computers of one tailnet with one Claude account each.
fn tailnet(n: usize) -> Vec<Host> {
    computers(n, |h| {
        h.claude_account(".claude");
    })
}

fn three() -> [Host; 3] {
    tailnet(3).try_into().ok().unwrap()
}

fn two() -> [Host; 2] {
    tailnet(2).try_into().ok().unwrap()
}

fn count(s: &Value, key: &str) -> usize {
    s[key].as_array().unwrap().len()
}

fn all_online(s: &Value, n: usize) -> bool {
    count(s, "peers") == n
        && s["peers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["online"] == true)
}

fn first_tab(s: &Value) -> String {
    s["peers"][0]["workspaces"][0]["root"]["active"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn computers_of_a_group_show_whether_they_are_active() {
    let [ha, mut hb] = two();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;

    join(&mut a, &mut b).await;
    let s = state(&mut a).await;
    assert!(!s["peers"][0]["name"].as_str().unwrap().is_empty());
    let s = until(&mut b, "seen by b", |s| s["members"][0]["online"] == true).await;
    assert_eq!(s["members"][0]["kind"], "computer");

    drop(b);
    let gone = std::time::Instant::now();
    hb.kill();
    let s = until(&mut a, "offline", |s| s["peers"][0]["online"] == false).await;
    assert!(gone.elapsed().as_secs() <= 6, "{:?}", gone.elapsed());
    assert!(s["peers"][0]["lastSeen"].as_f64().unwrap() > 0.0);
    assert!(s["peers"][0]["workspaces"].as_array().unwrap().is_empty());

    hb.run();
    until(&mut a, "back by itself", |s| {
        s["peers"][0]["online"] == true
    })
    .await;
}

#[tokio::test]
async fn one_code_joins_both_computers() {
    let [ha, hb] = two();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    a.request("workspace.create", json!({"cwd": ha.work()}))
        .await
        .unwrap();
    join(&mut a, &mut b).await;
    let s = until(&mut b, "the workspaces of a", |s| {
        !s["peers"][0]["workspaces"][0].is_null()
    })
    .await;
    assert_eq!(count(&s, "members"), 1);
    let named = |events: &std::collections::VecDeque<Value>, name: &str| {
        events.iter().any(|e| e["event"] == name)
    };
    assert!(named(&b.events, "paired"), "the code shower hears of it");
    assert!(named(&b.events, "linked"));
    assert!(named(&a.events, "linked"));
    for c in [&mut a, &mut b] {
        let sync = state(c).await["sync"].clone();
        assert_eq!(sync["auto"], false);
    }
}

#[tokio::test]
async fn every_member_reaches_every_computer() {
    let [ha, hb, hc] = three();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    let mut c = hc.connect().await;
    join(&mut b, &mut a).await;
    join(&mut c, &mut b).await;
    for x in [&mut a, &mut b, &mut c] {
        let s = until(x, "all linked", |s| all_online(s, 2)).await;
        assert_eq!(count(&s, "members"), 2);
    }

    c.request("workspace.create", json!({"cwd": hc.work()}))
        .await
        .unwrap();
    let s = until(&mut a, "the workspace of c", |s| {
        s["peers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| !p["workspaces"][0].is_null())
    })
    .await;
    let tabs: Vec<String> = s["tabs"].as_object().unwrap().keys().cloned().collect();
    assert!(tabs.iter().all(|t| t.matches('@').count() == 1), "{tabs:?}");
    let other = s["peers"][0]["id"].as_str().unwrap();
    let nested = format!("@{other}/{}", tabs[0]);
    let reached = a.request("term.attach", json!({"tab": nested})).await;
    assert!(reached.is_err(), "{reached:?}");

    a.wait(std::time::Duration::from_secs(2), |_| false).await;
    a.events.clear();
    a.wait(std::time::Duration::from_secs(3), |_| false).await;
    let states = a.events.iter().filter(|e| e["event"] == "state").count();
    assert!(states < 10, "{states} states in 3 s");
}

#[tokio::test]
async fn a_code_works_once_and_a_device_has_one_group() {
    let [ha, hb, hc] = three();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    let mut c = hc.connect().await;
    let code = invite(&mut a).await["code"].clone();
    b.request("group.join", json!({"code": code}))
        .await
        .unwrap();
    let used = c.request("group.join", json!({"code": code})).await;
    assert!(used.unwrap_err().contains("code"));
    assert_eq!(count(&state(&mut c).await, "members"), 0);

    let other = invite(&mut c).await["code"].clone();
    let second = b.request("group.join", json!({"code": other})).await;
    assert!(second.unwrap_err().contains("leave"));
}

#[tokio::test]
async fn a_wrong_code_leaves_nothing_behind() {
    let [ha, hb] = two();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    let code = invite(&mut b).await["code"].as_str().unwrap().to_string();
    let wrong = if code == "000000" { "000001" } else { "000000" };
    assert!(a
        .request("group.join", json!({"code": wrong}))
        .await
        .is_err());
    for c in [&mut a, &mut b] {
        assert_eq!(count(&state(c).await, "members"), 0);
    }
    let s = state(&mut a).await;
    assert_eq!(s["remote"]["enabled"], false);
}

#[tokio::test]
async fn a_removed_computer_is_out_even_if_a_member_was_off() {
    let [ha, hb, mut hc] = three();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    let mut c = hc.connect().await;
    join(&mut b, &mut a).await;
    join(&mut c, &mut a).await;
    until(&mut a, "all linked", |s| all_online(s, 2)).await;
    until(&mut b, "all linked", |s| all_online(s, 2)).await;
    drop(c);
    hc.kill();

    let offline = until(&mut b, "c offline", |s| {
        s["members"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["online"] == false)
    })
    .await;
    let third = offline["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["online"] == false)
        .unwrap()["id"]
        .clone();
    a.request("group.remove", json!({"member": third}))
        .await
        .unwrap();
    until(&mut b, "gone at b", |s| count(s, "members") == 1).await;

    hc.run();
    let mut c = hc.connect().await;
    until(&mut c, "told at once", |s| count(s, "members") == 0).await;
    assert_eq!(count(&state(&mut a).await, "members"), 1);
    assert_eq!(count(&state(&mut b).await, "members"), 1);
}

#[tokio::test]
async fn a_computer_that_leaves_is_gone_for_all() {
    let [ha, hb, hc] = three();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    let mut c = hc.connect().await;
    join(&mut b, &mut a).await;
    join(&mut c, &mut a).await;
    until(&mut c, "all linked", |s| all_online(s, 2)).await;
    c.request("group.leave", json!({})).await.unwrap();
    assert_eq!(count(&state(&mut c).await, "members"), 0);
    until(&mut a, "gone at a", |s| count(s, "members") == 1).await;
    until(&mut b, "gone at b", |s| count(s, "members") == 1).await;
    join(&mut c, &mut b).await;
    until(&mut a, "back", |s| all_online(s, 2)).await;
}

#[tokio::test]
async fn the_terminals_of_another_computer_can_be_used() {
    let [ha, hb] = two();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    let (_, theirs) = workspace(&hb, &mut b).await;
    type_line(&mut b, &theirs, "'earlier ' + (1 + 1)").await;
    expect_text(&mut b, &theirs, "earlier 2").await;
    let id = join(&mut a, &mut b).await;

    let s = until(&mut a, "listed", |s| {
        !s["peers"][0]["workspaces"][0].is_null()
    })
    .await;
    let tab = first_tab(&s);
    assert!(tab.starts_with(&format!("@{id}/")), "{tab}");
    assert_eq!(s["tabs"][&tab]["peer"], id.as_str());
    let size = s["tabs"][&tab]["size"].clone();

    let attached = a.request("term.attach", json!({"tab": tab})).await.unwrap();
    assert_eq!(json!([attached["cols"], attached["rows"]]), size);
    type_line(&mut a, &tab, "'typed ' + (6 * 7)").await;
    let shown = |c: &Client| {
        c.output
            .get(&tab)
            .map(|o| String::from_utf8_lossy(o).into_owned())
            .is_some_and(|o| o.contains("earlier 2") && o.contains("typed 42"))
    };
    assert!(a.wait(std::time::Duration::from_secs(20), shown).await);
    expect_text(&mut b, &theirs, "typed 42").await;

    let resized = |c: &Client, tab: &str, cols: u64| {
        c.events.iter().any(|e| {
            e["event"] == "resized" && e["data"]["tab"] == tab && e["data"]["cols"] == cols
        })
    };
    b.request("term.attach", json!({"tab": theirs}))
        .await
        .unwrap();
    a.request("term.resize", json!({"tab": tab, "cols": 40, "rows": 10}))
        .await
        .unwrap();
    let wait = std::time::Duration::from_secs(10);
    assert!(a.wait(wait, |c| resized(c, &tab, 40)).await);
    assert!(b.wait(wait, |c| resized(c, &theirs, 40)).await);
    type_line(&mut b, &theirs, "'width ' + [Console]::WindowWidth").await;
    expect_text(&mut b, &theirs, "width 40").await;

    let layout = json!({"tab": theirs, "cols": 100, "rows": 30, "claim": false});
    b.request("term.resize", layout).await.unwrap();
    type_line(&mut b, &theirs, "'still ' + [Console]::WindowWidth").await;
    expect_text(&mut b, &theirs, "still 40").await;

    b.request(
        "term.resize",
        json!({"tab": theirs, "cols": 90, "rows": 30}),
    )
    .await
    .unwrap();
    assert!(a.wait(wait, |c| resized(c, &tab, 90)).await);
    type_line(&mut a, &tab, "'back ' + [Console]::WindowWidth").await;
    expect_text(&mut b, &theirs, "back 90").await;

    let made = a
        .request("workspace.create", json!({"peer": id, "cwd": hb.work()}))
        .await
        .unwrap();
    let new_tab = made["tab"].as_str().unwrap().to_string();
    assert!(new_tab.starts_with('@'), "{new_tab}");
    until(&mut b, "opened there", |s| {
        s["workspaces"].as_array().unwrap().len() == 2
    })
    .await;
    assert_eq!(
        state(&mut a).await["workspaces"].as_array().unwrap().len(),
        0
    );
    a.request("workspace.close", json!({"workspace": made["workspace"]}))
        .await
        .unwrap();
    until(&mut b, "closed there", |s| {
        s["workspaces"].as_array().unwrap().len() == 1
    })
    .await;
}

#[tokio::test]
async fn closing_a_running_agent_on_another_computer_asks_and_its_marks_show_here() {
    let [ha, hb] = two();
    hb.fake_claude();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    b.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, theirs) = workspace(&hb, &mut b).await;
    type_line(&mut b, &theirs, "claude").await;
    expect_text(&mut b, &theirs, "FAKE CLAUDE READY").await;
    join(&mut a, &mut b).await;
    let s = until(&mut a, "agent there", |s| {
        s["peers"][0]["workspaces"][0]["root"]["active"]
            .as_str()
            .is_some_and(|t| s["tabs"][t]["agent"] == "claude")
    })
    .await;
    let tab = first_tab(&s);
    hb.helper(
        &["hook"],
        &theirs,
        &json!({"hook_event_name": "UserPromptSubmit", "session_id": "11111111-2222-3333-4444-555555555555", "cwd": hb.work()}).to_string(),
    );
    until(&mut a, "working there", |s| s["tabs"][&tab]["busy"] == true).await;

    let refused = a.request("tab.close", json!({"tab": tab})).await;
    assert!(refused.unwrap_err().starts_with("agent_running"));

    type_line(&mut a, &tab, "work on it").await;
    until(&mut a, "waiting mark", |s| {
        s["tabs"][&tab]["waiting"] == true
    })
    .await;
    let told = |c: &Client| {
        c.events
            .iter()
            .any(|e| e["event"] == "notify" && e["data"]["tab"] == tab.as_str())
    };
    assert!(a.wait(std::time::Duration::from_secs(10), told).await);
    a.request("term.seen", json!({"tab": tab})).await.unwrap();
    until(&mut b, "seen there", |s| {
        s["tabs"][&theirs]["waiting"] == false
    })
    .await;
}

#[tokio::test]
async fn another_computer_can_be_renamed_here() {
    let [ha, hb] = two();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    let id = join(&mut a, &mut b).await;
    let own = state(&mut a).await["peers"][0]["name"].clone();
    assert_eq!(state(&mut a).await["computer"], own);

    a.request("group.rename", json!({"member": id, "name": " Studio "}))
        .await
        .unwrap();
    until(&mut a, "renamed", |s| {
        s["peers"][0]["name"] == "Studio" && s["members"][0]["name"] == "Studio"
    })
    .await;
    assert_eq!(state(&mut b).await["computer"], own);

    a.request("group.rename", json!({"member": id, "name": ""}))
        .await
        .unwrap();
    until(&mut a, "its own name again", |s| {
        s["peers"][0]["name"] == own
    })
    .await;
}

#[tokio::test]
async fn leaving_ends_the_code_that_is_still_shown() {
    let [ha, hb, hc] = three();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    let mut c = hc.connect().await;
    join(&mut b, &mut a).await;
    let code = invite(&mut a).await["code"].clone();
    a.request("group.leave", json!({})).await.unwrap();
    assert!(c
        .request("group.join", json!({"code": code}))
        .await
        .is_err());
    for host in [&mut a, &mut c] {
        assert_eq!(count(&state(host).await, "members"), 0);
    }
    join(&mut c, &mut a).await;
}

#[tokio::test]
async fn a_computer_that_left_is_dropped_by_one_that_was_off() {
    let [ha, mut hb] = two();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    join(&mut b, &mut a).await;
    until(&mut a, "linked", |s| all_online(s, 1)).await;
    drop(b);
    hb.kill();
    a.request("group.leave", json!({})).await.unwrap();

    hb.run();
    let mut b = hb.connect().await;
    until(&mut b, "told when it came back", |s| {
        count(s, "members") == 0
    })
    .await;
}
