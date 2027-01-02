#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;

const URL: &str = "https://github.com/o/app/pull/7";

/// Waits until the work list has a task with this title that passes the check.
async fn listed(c: &mut Client, title: &str, check: impl Fn(&Value) -> bool) -> Value {
    let end = std::time::Instant::now() + PATIENCE;
    while std::time::Instant::now() < end {
        let work = c.request("work.get", json!({})).await.unwrap();
        let mut all = work["tasks"].as_array().unwrap().iter();
        if let Some(t) = all.find(|t| t["title"] == title && check(t)) {
            return t.clone();
        }
        pause().await;
    }
    panic!("{title} is not in the list");
}

#[tokio::test]
async fn work_on_another_computer_is_listed_answered_and_changed_from_here() {
    let [ha, hb]: [Host; 2] = computers(2, |h| {
        h.claude_account(".claude");
        h.fake_claude();
        prepared(h);
        h.set_env("SHELLRUNNER_GH", &h.bin().join("gh.cmd").to_string_lossy());
        h.set_env("SHELLRUNNER_PULL_REQUEST_SECS", "1");
    })
    .try_into()
    .ok()
    .unwrap();
    let (mut a, mut b) = (ha.connect().await, hb.connect().await);
    join(&mut a, &mut b).await;
    b.request("computer.rename", json!({"name": "Mac"}))
        .await
        .unwrap();
    b.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let list = json!([{"number": 7, "url": URL, "state": "OPEN", "isDraft": true,
        "headRefOid": "", "isCrossRepository": false}]);
    put(&hb.bin().join("gh-pr.json"), &list.to_string());
    let tab = handed_out(&hb, &mut b, "Menu", &hb.work().join("app")).await;
    hb.tool(
        &tab,
        "ask_user",
        json!({"question": "Blue?", "options": ["Yes", "No"]}),
    );

    let t = listed(&mut a, "Menu", |t| t["state"] == "needs you").await;
    assert_eq!(t["computer"], "Mac");
    assert!(t["tab"].is_null() && t["system"].is_string(), "{t}");
    let answer = json!({"task": t["key"], "text": "No"});
    a.request("work.answer", answer).await.unwrap();
    let t = task_until(&mut b, "Menu", "its answer", |t| t["state"] == "working").await;
    assert!(t["question"].is_null());

    hb.tool(
        &tab,
        "finish_task",
        json!({"summary": "Done.", "decided": "-", "verified": "-"}),
    );
    let t = listed(&mut a, "Menu", |t| t["state"] == "done").await;
    assert_eq!(t["link"], URL);
    let change = json!({"task": t["key"], "text": "Make it red."});
    a.request("work.change", change).await.unwrap();
    let told = || hb.prompt_context().contains("Make it red.");
    assert!(eventually(told).await, "{}", hb.prompt_context());

    let gone = json!({"task": "@nobody/T1", "text": "No"});
    let why = a.request("work.answer", gone).await.unwrap_err();
    assert!(why.contains("not reachable"), "{why}");
}
