#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::{json, Value};

/// The workspace with this terminal.
fn holding<'a>(s: &'a Value, tab: &str) -> &'a Value {
    s["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["root"].to_string().contains(tab))
        .unwrap_or_else(|| panic!("no workspace with {tab} in {s:#}"))
}

fn order(s: &Value) -> Vec<&str> {
    let all = s["workspaces"].as_array().unwrap().iter();
    all.filter_map(|w| w["id"].as_str()).collect()
}

#[tokio::test]
async fn task_agents_stand_under_who_started_them_also_after_a_restart() {
    let (mut h, mut c, repo) = host().await;
    let from_app = handed_out(&h, &mut c, "From the app", &repo).await;
    let (lead, a) = workspace(&h, &mut c).await;
    type_line(&mut c, &a, "claude").await;
    until(&mut c, "a session", |s| s["tabs"][&a]["agent"] == "claude").await;
    let said = h.tool(
        &a,
        "start_task",
        json!({"title": "From a session", "task": "Do it.", "project": repo, "worktree": false}),
    );
    assert!(said.contains("is starting"), "{said}");
    let t = task_until(&mut c, "From a session", "an agent", |t| {
        t["agent"].is_string()
    })
    .await;
    let from_session = t["agent"].as_str().unwrap().to_string();
    idle(&mut c, &from_session).await;

    let as_expected = |s: &Value| {
        let (app, session) = (holding(s, &from_app), holding(s, &from_session));
        assert_eq!(app["desktop"], true);
        assert!(app["parent"].is_null(), "{app}");
        assert_eq!(session["desktop"], false);
        assert_eq!(session["parent"], lead.as_str());
        assert_eq!(ws(s, &lead)["desktop"], false);
        let id = |w: &Value| w["id"].as_str().unwrap().to_string();
        let all = order(s);
        let at = |id: &str| all.iter().position(|w| *w == id).unwrap();
        assert_eq!(at(&id(session)), at(&lead) + 1);
        assert_eq!(all.last(), Some(&id(app).as_str()), "tasks stand last");
        assert!(s.get("tasks").is_none());
    };
    as_expected(&state(&mut c).await);
    let shown = order(&state(&mut c).await).join(" ");
    h.saved("the order", |l| order(l).join(" ") == shown).await;
    h.kill();
    h.run();
    let mut c = h.connect().await;
    as_expected(&state(&mut c).await);
}

#[tokio::test]
async fn a_question_shows_in_the_row_until_it_is_answered_in_the_terminal() {
    let (mut h, mut c, repo) = host().await;
    let tab = handed_out(&h, &mut c, "Which inbox", &repo).await;
    let said = h.tool(
        &tab,
        "ask_user",
        json!({"question": "Work or home inbox?", "options": ["work", "home"]}),
    );
    assert!(
        said.contains("Work or home inbox?\n1. work\n2. home"),
        "{said}"
    );
    let waits = |s: &Value| holding(s, &tab)["waiting"] == 1 && s["tabs"][&tab]["asks"] == true;
    until(&mut c, "the row asks", waits).await;
    c.request("focus", json!({"tab": tab})).await.unwrap();
    assert!(waits(&state(&mut c).await), "looking at it is no answer");

    h.kill();
    h.run();
    let mut c = h.connect().await;
    assert!(waits(&state(&mut c).await), "a restart is no answer");
    c.request("focus", json!({"tab": tab})).await.unwrap();
    idle(&mut c, &tab).await;

    let turn = h.hold_turns();
    type_line(&mut c, &tab, "work 1").await;
    let t = task_until(&mut c, "Which inbox", "working", |t| {
        t["state"] == "working"
    })
    .await;
    assert!(t["question"].is_null(), "{t}");
    drop(turn);
    until(&mut c, "the row rests", |s| !waits(s)).await;
}
