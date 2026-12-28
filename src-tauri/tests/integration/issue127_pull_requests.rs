#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::{json, Value};
use std::time::Duration;

const URL: &str = "https://github.com/o/app/pull/7";
const FAILS: &str = "@echo off\r\necho no network 1>&2\r\nexit /b 1\r\n";

fn on_github(h: &Host, draft: bool) {
    let list = json!([{"number": 7, "url": URL, "state": "OPEN", "isDraft": draft,
        "headRefOid": "", "isCrossRepository": false}]);
    std::fs::write(h.bin().join("gh-pr.json"), list.to_string()).unwrap();
}

/// The pull request in the row of the workspace that holds `tab`.
fn shown(s: &Value, tab: &str) -> Value {
    let mut all = s["workspaces"].as_array().unwrap().iter();
    all.find(|w| w["root"].to_string().contains(tab))
        .map_or(Value::Null, |w| w["pullRequest"].clone())
}

fn pr(draft: bool) -> Value {
    json!({"number": 7, "url": URL, "draft": draft})
}

#[tokio::test]
async fn the_row_of_an_agent_follows_its_pull_request() {
    let (h, mut c, repo) = host_with(&[("SHELLRUNNER_PULL_REQUEST_SECS", "1")]).await;
    let (_, mine) = workspace(&h, &mut c).await;
    let args = json!({"task": "work apart", "folder": repo, "worktree": "feat/apart",
        "name": "apart"});
    let out = h.tool(&mine, "start_agent", args);
    let new: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    let tab = new["id"].as_str().unwrap().to_string();
    idle(&mut c, &tab).await;
    assert!(shown(&state(&mut c).await, &tab).is_null());

    for draft in [true, false, true] {
        on_github(&h, draft);
        until(&mut c, "the row follows", |s| shown(s, &tab) == pr(draft)).await;
    }
    assert!(shown(&state(&mut c).await, &mine).is_null());

    std::fs::write(h.bin().join("gh-pr.json"), "[]").unwrap();
    until(&mut c, "the row is empty", |s| shown(s, &tab).is_null()).await;
}

#[tokio::test]
async fn a_sleeping_agent_keeps_its_pull_request_after_a_restart_without_github() {
    let (mut h, mut c, repo) = host_with(&[("SHELLRUNNER_PULL_REQUEST_SECS", "1")]).await;
    let (_, mine) = workspace(&h, &mut c).await;
    let tab = handed_out(&h, &mut c, "Snooze", &repo).await;
    on_github(&h, false);
    let result = json!({"summary": "It works.", "decided": "", "verified": "Ran it."});
    let said = h.tool(&tab, "finish_task", result);
    assert!(said.contains("Handed in"), "{said}");
    until(&mut c, "it is shown", |s| shown(s, &tab) == pr(false)).await;
    let sleeps = || {
        h.tool(&mine, "list_agents", json!({}))
            .contains("\"asleep\"")
    };
    assert!(eventually(60, sleeps).await, "never asleep");
    on_github(&h, true);
    until(&mut c, "a draft again", |s| shown(s, &tab) == pr(true)).await;

    std::fs::write(h.bin().join("gh.cmd"), FAILS).unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(shown(&state(&mut c).await, &tab), pr(true));
    drop(c);
    h.reboot();
    h.run();
    let mut c = h.connect().await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(shown(&state(&mut c).await, &tab), pr(true));
}
