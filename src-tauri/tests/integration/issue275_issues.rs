#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn with(title: &str, repo: &Path, issues: Value) -> Value {
    json!({"title": title, "task": "Solve it.", "project": repo, "issues": issues})
}

fn refused(h: &Host, args: Value) -> String {
    let (said, error) = from_desktop(h, "start_task", args);
    assert!(error, "{said}");
    said
}

fn ask(h: &Host, tab: &str, comment: &str) -> String {
    let args = json!({"question": "Work or home?", "options": ["work", "home"],
        "comment": comment});
    h.tool(tab, "ask_user", args)
}

#[tokio::test]
async fn a_task_knows_its_issues_and_no_second_one_starts_for_them() {
    let (mut h, mut c, repo) = host_with(&[("SHELLRUNNER_PULL_REQUEST_SECS", "1")]).await;
    issue(&h, 12, "OPEN", &["bug", "autopilot"]);
    issue(&h, 13, "OPEN", &["bug"]);
    issue(&h, 14, "CLOSED", &["autopilot"]);

    let said = refused(&h, with("Closed", &repo, json!([14])));
    assert!(said.contains("Issue 14 is closed"), "{said}");
    let said = refused(&h, with("Unknown", &repo, json!([12, 99])));
    assert!(said.contains("Issue 99 could not be read"), "{said}");
    let said = refused(&h, with("Wrong", &repo, json!("12")));
    assert!(said.contains("list of issue numbers"), "{said}");
    let mut lookup = with("Lookup", &repo, json!([12]));
    lookup["worktree"] = json!(false);
    assert!(refused(&h, lookup).contains("needs its own worktree"));
    assert!(tasks(&mut c).await.is_empty());

    let (said, error) = from_desktop(&h, "start_task", with("Both", &repo, json!([12, "#13"])));
    assert!(!error && said.contains("issues 12 and 13"), "{said}");
    assert!(said.contains("stays a draft for you"), "{said}");
    let t = task_until(&mut c, "Both", "an agent", |t| t["agent"].is_string()).await;
    assert_eq!(t["issues"], json!([12, 13]));
    assert_eq!(t["autopilot"], false);
    let tab = t["agent"].as_str().unwrap().to_string();
    idle(&mut c, &tab).await;
    let rules = ["`Closes #12` and `Closes #13`", "stays a draft"];
    let told = context_with(&h, &rules).await;
    assert!(rules.iter().all(|r| told.contains(r)), "{told}");
    assert!(!told.contains("gh pr ready"), "{told}");

    let (_, mine) = workspace(&h, &mut c).await;
    let listed: Value = serde_json::from_str(&h.tool(&mine, "list_agents", json!({}))).unwrap();
    let agents = listed["others"].as_array().unwrap();
    let agent = agents.iter().find(|a| a["id"] == tab.as_str()).unwrap();
    assert_eq!(agent["issues"], json!([12, 13]));
    let (said, _) = from_desktop(&h, "tasks", json!({"task": "Both"}));
    assert!(said.contains("12, 13"), "{said}");

    h.kill();
    h.run();
    let mut c = h.connect().await;
    let said = refused(&h, with("Again", &repo, json!([13])));
    assert!(
        said.contains("Issue 13") && said.contains("\"Both\""),
        "{said}"
    );

    let worktree = PathBuf::from(t["worktree"].as_str().unwrap());
    let there = "https://github.com/o/app/issues/12#issuecomment-5";
    std::fs::write(worktree.join("half.txt"), "h").unwrap();
    assert!(ask(&h, &tab, "").contains("not in the issue yet"));
    assert!(ask(&h, &tab, there).contains("uncommitted files"));
    git(&worktree, &["add", "."]);
    git(&worktree, &["commit", "-q", "-m", "half"]);
    assert!(ask(&h, &tab, there).contains("push it first"));
    assert_eq!(tasks(&mut c).await[0]["state"], "working");
    let branch = t["branch"].as_str().unwrap();
    git(&worktree, &["push", "-q", "origin", branch]);
    assert!(ask(&h, &tab, there).contains("Work or home?"));
    let t = task_until(&mut c, "Both", "its question", |t| {
        t["state"] == "needs you"
    })
    .await;
    assert_eq!(t["question"]["comment"], there);
    assert!(refused(&h, with("Again", &repo, json!([12]))).contains("answer_task"));

    let head = git(&worktree, &["rev-parse", "HEAD"]);
    let pr = |state: &str| {
        let list = json!([{"number": 7, "url": "https://github.com/o/app/pull/7", "state": state,
            "isDraft": true, "headRefOid": head, "isCrossRepository": false, "closedAt": null}]);
        std::fs::write(h.bin().join("gh-pr.json"), list.to_string()).unwrap();
    };
    pr("OPEN");
    let done = json!({"summary": "Done.", "decided": "-", "verified": "-"});
    h.tool(&tab, "finish_task", done);
    task_until(&mut c, "Both", "handed in", |t| t["state"] == "done").await;
    let said = refused(&h, with("Again", &repo, json!([12])));
    assert!(said.contains("its pull request is open"), "{said}");
    pr("CLOSED");
    task_until(&mut c, "Both", "closed", |t| t["closed"] == true).await;
    let (said, error) = from_desktop(&h, "start_task", with("Again", &repo, json!([12])));
    assert!(!error && said.contains("without you"), "{said}");
    task_until(&mut c, "Again", "an agent", |t| t["agent"].is_string()).await;
}

#[tokio::test]
async fn an_agent_that_changed_nothing_may_ask_right_away() {
    let (h, mut c, repo) = host().await;
    issue(&h, 12, "OPEN", &["autopilot"]);
    let tab = handed_out_with(&h, &mut c, "Ask", &repo, json!({"issues": [12]})).await;
    let there = "https://github.com/o/app/issues/12#issuecomment-5";
    assert!(ask(&h, &tab, there).contains("Work or home?"));
}

#[tokio::test]
async fn an_issue_with_a_task_on_another_computer_starts_none_here() {
    let [ha, hb]: [Host; 2] = computers(2, |h| {
        h.claude_account(".claude");
        h.fake_claude();
        let app = prepared(h);
        let known = json!([{"path": app, "name": "app", "kind": "github", "repo": "o/app",
            "lastUsed": 1.0}]);
        std::fs::create_dir_all(h.data().join("state-dev")).unwrap();
        std::fs::write(h.data().join("state-dev/recent.json"), known.to_string()).unwrap();
        issue(h, 12, "OPEN", &[]);
        h.set_env("SHELLRUNNER_GH", &h.bin().join("gh.cmd").to_string_lossy());
    })
    .try_into()
    .ok()
    .unwrap();
    let (mut a, mut b) = (ha.connect().await, hb.connect().await);
    join(&mut a, &mut b).await;
    for (c, name) in [(&mut a, "Desk"), (&mut b, "Mac")] {
        c.request("computer.rename", json!({ "name": name }))
            .await
            .unwrap();
        c.request("setup.consent", json!({"allowTools": false}))
            .await
            .unwrap();
        until(c, "the other computer is online", |s| {
            s["peers"][0]["online"] == true
        })
        .await;
    }
    until(&mut a, "the name of the other computer", |s| {
        s["peers"][0]["name"] == "Mac"
    })
    .await;
    let mut args = with("Far", &hb.work().join("app"), json!([12]));
    args["computer"] = json!("Mac");
    let (said, error) = from_desktop(&ha, "start_task", args);
    assert!(!error && said.contains("solves issue 12"), "{said}");
    let t = task_until(&mut b, "Far", "an agent", |t| t["agent"].is_string()).await;
    assert_eq!(t["issues"], json!([12]));
    let said = refused(&ha, with("Here", &ha.work().join("app"), json!([12])));
    assert!(said.contains("\"Far\" on Mac"), "{said}");
    assert!(tasks(&mut a).await.is_empty());
}
