#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::{json, Value};

const URL: &str = "https://github.com/o/app/pull/7";

/// The workspace that holds `tab`.
fn row(s: &Value, tab: &str) -> Value {
    let mut all = s["workspaces"].as_array().unwrap().iter();
    let found = all.find(|w| w["root"].to_string().contains(tab));
    found.cloned().unwrap_or_default()
}

fn on_github(h: &Host, draft: bool, labels: &[&str]) {
    let list = json!([{"number": 7, "url": URL, "state": "OPEN", "isDraft": draft,
        "headRefOid": "", "isCrossRepository": false}]);
    put(&h.bin().join("gh-pr.json"), &list.to_string());
    let labels: Vec<Value> = labels.iter().map(|l| json!({ "name": l })).collect();
    let pr = |number: u64, draft: bool, labels: &[Value]| {
        json!({"number": number, "url": format!("https://github.com/o/app/pull/{number}"),
            "title": format!("Work {number}"), "isDraft": draft,
            "repository": {"nameWithOwner": "o/app", "viewerPermission": "ADMIN"},
            "labels": {"nodes": labels}, "comments": {"nodes": []},
            "commits": {"nodes": [{"commit": {"committedDate": "2026-01-01T00:00:00Z"}}]}})
    };
    let all = json!({"data": {"search": {"nodes": [pr(7, draft, &labels), pr(9, true, &[])]}}});
    put(&h.bin().join("gh-mine.json"), &all.to_string());
}

#[tokio::test]
async fn a_task_says_from_the_start_whether_it_needs_the_user_and_when_it_does() {
    let (h, mut c, repo) = host_with(&[("SHELLRUNNER_PULL_REQUEST_SECS", "1")]).await;
    on_github(&h, true, &[]);
    let tab = handed_out(&h, &mut c, "Look", &repo).await;
    let s = state(&mut c).await;
    assert_eq!(row(&s, &tab)["flow"], "review");
    until(&mut c, "its draft", |s| {
        row(s, &tab)["pullRequest"]["number"] == 7
    })
    .await;
    assert!(row(&state(&mut c).await, &tab)["needs"].is_null());

    h.tool(&tab, "ask_user", json!({"question": "Red or blue?"}));
    until(&mut c, "its question", |s| {
        let needs = &row(s, &tab)["needs"];
        needs["kind"] == "question" && needs["text"] == "Red or blue?"
    })
    .await;

    let done = json!({"summary": "Done.", "decided": "-", "verified": "-"});
    h.tool(&tab, "finish_task", done);
    until(&mut c, "its finished draft", |s| {
        let needs = &row(s, &tab)["needs"];
        needs["kind"] == "look" && needs["since"].is_number()
    })
    .await;

    until(&mut c, "all drafts of the user", |s| {
        let list = s["mine"]["list"].as_array().unwrap();
        list.iter()
            .any(|m| m["number"] == 9 && m["needs"]["kind"] == "look" && m["project"] == "o/app")
    })
    .await;

    on_github(&h, false, &["auto-merge"]);
    until(&mut c, "it goes on by itself", |s| {
        let row = row(s, &tab);
        row["flow"] == "auto" && row["needs"].is_null()
    })
    .await;

    std::fs::write(h.bin().join("gh-mine.json"), "{}").unwrap();
    until(&mut c, "GitHub does not answer", |s| {
        s["mine"]["error"].is_string() && s["mine"]["list"].as_array().unwrap().len() == 2
    })
    .await;
}

#[tokio::test]
async fn a_task_with_autopilot_goes_on_by_itself_until_it_asks() {
    let (h, mut c, repo) = host_with(&[]).await;
    issue(&h, 12, "OPEN", &["autopilot"]);
    let args = json!({"title": "Alone", "task": "Solve it.", "project": repo, "issues": [12]});
    let (said, error) = from_desktop(&h, "start_task", args);
    assert!(!error, "{said}");
    let t = task_until(&mut c, "Alone", "an agent", |t| t["agent"].is_string()).await;
    let tab = t["agent"].as_str().unwrap().to_string();
    let s = state(&mut c).await;
    assert_eq!(row(&s, &tab)["flow"], "auto");
    assert!(row(&s, &tab)["needs"].is_null());
}
