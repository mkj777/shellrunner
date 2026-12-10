#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;

/// A computer whose remote access listens on this machine only.
fn computer() -> Host {
    let mut h = Host::dirs().env("SHELLRUNNER_REMOTE_BIND", "127.0.0.1");
    h.claude_account(".claude");
    h.run();
    h
}

/// Switches remote access on and returns a fresh pairing link.
async fn link(c: &mut Client) -> String {
    c.request("remote.enable", json!({"on": true}))
        .await
        .unwrap();
    c.request("remote.pair", json!({})).await.unwrap()["url"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Lets `a` use `b` and returns the id `a` gave it.
async fn pair(a: &mut Client, b: &mut Client) -> String {
    let link = link(b).await;
    let id = a.request("peer.add", json!({"code": link})).await.unwrap()["peer"]
        .as_str()
        .unwrap()
        .to_string();
    until(a, "online", |s| s["peers"][0]["online"] == true).await;
    id
}

fn first_tab(s: &Value) -> String {
    s["peers"][0]["workspaces"][0]["root"]["active"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn paired_computers_show_whether_they_are_active() {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let ha = computer();
    let mut hb = Host::dirs().env("SHELLRUNNER_REMOTE_BIND", &port.to_string());
    hb.claude_account(".claude");
    hb.run();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;

    pair(&mut a, &mut b).await;
    let s = state(&mut a).await;
    assert!(!s["peers"][0]["name"].as_str().unwrap().is_empty());
    let s = until(&mut b, "seen by b", |s| s["devices"][0]["online"] == true).await;
    assert_eq!(s["devices"][0]["kind"], "computer");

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
async fn a_pairing_link_works_once_and_removing_ends_the_link() {
    let (ha, hb, hc) = (computer(), computer(), computer());
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    let mut c = hc.connect().await;
    let link = link(&mut b).await;
    let id = a.request("peer.add", json!({"code": link})).await.unwrap()["peer"].clone();
    let used = c.request("peer.add", json!({"code": link})).await;
    let refused = used.unwrap_err();
    assert!(refused.contains("pairing code"), "{refused}");
    assert!(state(&mut c).await["peers"].as_array().unwrap().is_empty());
    let bad = c.request("peer.add", json!({"code": "https://x"})).await;
    assert!(bad.is_err());

    until(&mut b, "connected", |s| s["devices"][0]["online"] == true).await;
    a.request("peer.remove", json!({"peer": id})).await.unwrap();
    let s = state(&mut a).await;
    assert!(s["peers"].as_array().unwrap().is_empty());
    assert!(s["devices"].as_array().unwrap().is_empty());
    until(&mut b, "forgotten", |s| {
        s["devices"].as_array().unwrap().is_empty() && s["peers"].as_array().unwrap().is_empty()
    })
    .await;
}

#[tokio::test]
async fn one_code_pairs_both_computers() {
    let (ha, hb) = (computer(), computer());
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    a.request("workspace.create", json!({"cwd": ha.work()}))
        .await
        .unwrap();
    pair(&mut a, &mut b).await;
    let s = until(&mut b, "the workspaces of a", |s| {
        !s["peers"][0]["workspaces"][0].is_null()
    })
    .await;
    assert_eq!(s["devices"].as_array().unwrap().len(), 1);
    assert_eq!(s["devices"][0]["linked"], true);
    let named = |events: &std::collections::VecDeque<Value>, name: &str| {
        events.iter().any(|e| e["event"] == name)
    };
    assert!(named(&b.events, "paired"), "the code shower hears of it");
    assert!(named(&b.events, "linked"));
    assert!(named(&a.events, "linked"));
    for c in [&mut a, &mut b] {
        let sync = state(c).await["sync"].clone();
        assert_eq!((&sync["on"], &sync["auto"]), (&json!(true), &json!(false)));
    }

    pair(&mut b, &mut a).await;
    for c in [&mut a, &mut b] {
        let s = until(c, "online again", |s| s["peers"][0]["online"] == true).await;
        assert_eq!(s["peers"].as_array().unwrap().len(), 1);
        assert_eq!(s["devices"].as_array().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn a_wrong_code_leaves_nothing_behind() {
    let (ha, hb) = (computer(), computer());
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    let link = link(&mut b).await;
    let wrong = link.split("code=").next().unwrap().to_string() + "code=000000x";
    assert!(a.request("peer.add", json!({"code": wrong})).await.is_err());
    for c in [&mut a, &mut b] {
        let s = state(c).await;
        assert!(s["peers"].as_array().unwrap().is_empty());
        assert!(s["devices"].as_array().unwrap().is_empty());
    }
    let s = state(&mut a).await;
    assert_eq!(s["remote"]["enabled"], false);
    assert_eq!(s["sync"]["on"], false);
}

#[tokio::test]
async fn the_terminals_of_another_computer_can_be_used() {
    let (ha, hb) = (computer(), computer());
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    let (_, theirs) = workspace(&hb, &mut b).await;
    type_line(&mut b, &theirs, "'earlier ' + (1 + 1)").await;
    expect_text(&mut b, &theirs, "earlier 2").await;
    let id = pair(&mut a, &mut b).await;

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
    let (ha, hb) = (computer(), computer());
    hb.fake_claude();
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    b.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, theirs) = workspace(&hb, &mut b).await;
    type_line(&mut b, &theirs, "claude").await;
    expect_text(&mut b, &theirs, "FAKE CLAUDE READY").await;
    pair(&mut a, &mut b).await;
    let s = until(&mut a, "agent there", |s| {
        s["peers"][0]["workspaces"][0]["root"]["active"]
            .as_str()
            .is_some_and(|t| s["tabs"][t]["agent"] == "claude")
    })
    .await;
    let tab = first_tab(&s);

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
async fn a_computer_never_passes_on_a_third_one() {
    let (ha, hb, hc) = (computer(), computer(), computer());
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    let mut c = hc.connect().await;
    workspace(&hc, &mut c).await;
    pair(&mut b, &mut c).await;
    let s = until(&mut b, "sees c", |s| {
        !s["peers"][0]["workspaces"][0].is_null()
    })
    .await;
    let third = first_tab(&s);

    pair(&mut a, &mut b).await;
    let s = state(&mut a).await;
    assert!(s["peers"][0]["workspaces"].as_array().unwrap().is_empty());
    assert!(s["tabs"].as_object().unwrap().is_empty(), "{s}");
    let nested = format!("@{}/{third}", s["peers"][0]["id"].as_str().unwrap());
    let reached = a.request("term.attach", json!({"tab": nested})).await;
    assert!(reached.is_err(), "{reached:?}");
}

#[tokio::test]
async fn computers_paired_both_ways_come_to_rest() {
    let (ha, hb) = (computer(), computer());
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    pair(&mut a, &mut b).await;
    pair(&mut b, &mut a).await;
    a.wait(std::time::Duration::from_secs(2), |_| false).await;
    a.events.clear();
    a.wait(std::time::Duration::from_secs(3), |_| false).await;
    let states = a.events.iter().filter(|e| e["event"] == "state").count();
    assert!(states < 10, "{states} states in 3 s");
}

#[tokio::test]
async fn a_paired_computer_can_be_renamed_here() {
    let (ha, hb) = (computer(), computer());
    let mut a = ha.connect().await;
    let mut b = hb.connect().await;
    let id = pair(&mut a, &mut b).await;
    let own = state(&mut a).await["peers"][0]["name"].clone();
    assert_eq!(state(&mut a).await["computer"], own);

    a.request("peer.rename", json!({"peer": id, "name": " Studio "}))
        .await
        .unwrap();
    until(&mut a, "renamed", |s| {
        s["peers"][0]["name"] == "Studio" && s["devices"][0]["name"] == "Studio"
    })
    .await;

    let device = state(&mut b).await["devices"][0]["id"].clone();
    b.request("remote.rename", json!({"device": device, "name": "Laptop"}))
        .await
        .unwrap();
    until(&mut b, "renamed there", |s| {
        s["devices"][0]["name"] == "Laptop"
    })
    .await;

    a.request("peer.rename", json!({"peer": id, "name": ""}))
        .await
        .unwrap();
    until(&mut a, "its own name again", |s| {
        s["peers"][0]["name"] == own
    })
    .await;
}
