#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::path::Path;
use std::time::Duration;

const EVERY: &[(&str, &str)] = &[
    ("SHELLRUNNER_ISSUE_SECS", "1"),
    ("SHELLRUNNER_PULL_REQUEST_SECS", "1"),
];

/// Notes `o/app` as a project the computer knows.
fn known(h: &Host, app: &Path) {
    let known = json!([{"path": app, "name": "app", "kind": "github", "repo": "o/app",
        "lastUsed": 1.0}]);
    std::fs::create_dir_all(h.data().join("state-dev")).unwrap();
    std::fs::write(h.data().join("state-dev/recent.json"), known.to_string()).unwrap();
}

/// An issue as GitHub lists it: whether it is blocked, and the day in December its label was set.
fn listed(number: u64, blocked: bool, day: u64) -> Value {
    let set = format!("2026-12-{day:02}T12:00:00Z");
    let by: Vec<Value> = blocked
        .then(|| json!({"number": 12, "state": "OPEN", "repository": {"nameWithOwner": "o/app"}}))
        .into_iter()
        .collect();
    json!({"number": number, "title": format!("Issue {number}"),
        "url": format!("https://github.com/o/app/issues/{number}"), "author": {"login": "o"},
        "editor": null, "repository": {"nameWithOwner": "o/app"},
        "labels": {"nodes": [{"name": "start"}]},
        "issueDependenciesSummary": {"blockedBy": by.len()}, "blockedBy": {"nodes": by},
        "closedByPullRequestsReferences": {"nodes": []},
        "timelineItems": {"nodes": [
            {"createdAt": set, "actor": {"login": "o"}, "label": {"name": "start"}}]}})
}

fn list(h: &Host, issues: &[Value]) {
    let said = json!({"data": {"viewer": {"login": "o"}, "search": {"nodes": issues}}});
    let next = h.bin().join("gh-search.next");
    std::fs::write(&next, said.to_string()).unwrap();
    std::fs::rename(next, h.bin().join("gh-search.json")).unwrap();
}

/// Waits until GitHub was asked this often from now on.
async fn searched(h: &Host, times: usize) {
    let log = h.bin().join("searched.log");
    let count = || std::fs::read_to_string(&log).map_or(0, |l| l.lines().count());
    let from = count();
    assert!(eventually(|| count() >= from + times).await, "{}", h.log());
}

async fn let_start(c: &mut Client, most: u64) {
    let set = c.request("settings.set", json!({ "startIssues": most }));
    set.await.unwrap();
}

async fn waits(c: &mut Client, number: u64, why: &str) {
    until(c, why, |s| {
        let waiting = s["queue"]["waiting"].as_array();
        waiting
            .into_iter()
            .flatten()
            .any(|w| w["number"] == number && w["why"].as_str().is_some_and(|w| w.contains(why)))
    })
    .await;
}

#[tokio::test]
async fn issues_start_one_after_the_other_and_never_twice() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    let app = prepared(&h);
    known(&h, &app);
    for (name, value) in EVERY {
        h.set_env(name, value);
    }
    h.set_env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage");
    h.set_env("SHELLRUNNER_GH", &h.bin().join("gh.cmd").to_string_lossy());
    h.run();
    let mut c = h.connect().await;
    let consent = c.request("setup.consent", json!({"allowTools": false}));
    consent.await.unwrap();
    for number in [12, 13] {
        issue(&h, number, "OPEN", &["start"]);
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(!h.bin().join("searched.log").exists(), "it is off");

    let_start(&mut c, 1).await;
    until(&mut c, "GitHub is down", |s| {
        let error = s["queue"]["error"].as_str();
        error.is_some_and(|e| e.contains("502"))
    })
    .await;
    assert!(tasks(&mut c).await.is_empty());

    list(&h, &[listed(12, false, 1), listed(13, true, 1)]);
    let first = task_until(&mut c, "#12 Issue 12", "an agent", |t| {
        t["agent"].is_string()
    })
    .await;
    assert_eq!(first["issues"], json!([12]));
    assert_eq!(first["model"], "opus");
    assert_eq!(first["by"], "the label start");
    let tab = first["agent"].as_str().unwrap().to_string();
    idle(&mut c, &tab).await;
    let rules = ["Solve issue #12 of o/app", "`Closes #12`", "stays a draft"];
    let told = context_with(&h, &rules).await;
    assert!(rules.iter().all(|r| told.contains(r)), "{told}");
    waits(&mut c, 13, "Blocked by #12.").await;

    list(&h, &[listed(12, false, 1), listed(13, false, 1)]);
    waits(&mut c, 13, "Another task is still running.").await;

    h.kill();
    h.run();
    let mut c = h.connect().await;
    searched(&h, 3).await;
    assert_eq!(
        tasks(&mut c).await.len(),
        1,
        "a restart starts nothing twice"
    );

    let (said, error) = from_desktop(&h, "stop_task", json!({"task": "#12 Issue 12"}));
    assert!(!error, "{said}");
    task_until(&mut c, "#13 Issue 13", "an agent", |t| {
        t["agent"].is_string()
    })
    .await;
    waits(&mut c, 12, "started before").await;
    searched(&h, 2).await;
    assert_eq!(tasks(&mut c).await.len(), 2, "a stopped one stays stopped");

    let_start(&mut c, 2).await;
    list(&h, &[listed(12, false, 31)]);
    let twice = |all: &[Value]| all.iter().filter(|t| t["issues"] == json!([12])).count();
    let end = std::time::Instant::now() + PATIENCE;
    while twice(&tasks(&mut c).await) < 2 {
        assert!(std::time::Instant::now() < end, "its label was set again");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let_start(&mut c, 0).await;
    until(&mut c, "it is off", |s| s["queue"].is_null()).await;
}

#[tokio::test]
async fn two_computers_start_an_issue_once() {
    let hosts: [Host; 2] = computers(2, |h| {
        h.claude_account(".claude");
        h.fake_claude();
        let app = prepared(h);
        known(h, &app);
        for number in [12, 13] {
            issue(h, number, "OPEN", &["start"]);
        }
        list(h, &[]);
        for (name, value) in EVERY {
            h.set_env(name, value);
        }
        h.set_env("SHELLRUNNER_GH", &h.bin().join("gh.cmd").to_string_lossy());
    })
    .try_into()
    .ok()
    .unwrap();
    let [ha, hb] = &hosts;
    let (mut a, mut b) = (ha.connect().await, hb.connect().await);
    join(&mut a, &mut b).await;
    for c in [&mut a, &mut b] {
        let consent = c.request("setup.consent", json!({"allowTools": false}));
        consent.await.unwrap();
        until(c, "the other computer is online", |s| {
            s["peers"][0]["online"] == true
        })
        .await;
        let_start(c, 1).await;
    }
    let both = [listed(12, false, 1), listed(13, false, 1)];
    list(ha, &both);
    list(hb, &both);
    let mut all = Vec::new();
    for c in [&mut a, &mut b] {
        let end = std::time::Instant::now() + PATIENCE;
        while tasks(c).await.is_empty() {
            assert!(std::time::Instant::now() < end, "each computer starts one");
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
    searched(ha, 3).await;
    for c in [&mut a, &mut b] {
        all.extend(tasks(c).await.iter().map(|t| t["issues"][0].as_u64()));
    }
    all.sort();
    assert_eq!(all, [Some(12), Some(13)]);
}
