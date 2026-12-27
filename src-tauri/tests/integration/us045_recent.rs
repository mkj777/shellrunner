#![cfg(windows)]

use crate::common;
use crate::common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::time::{Duration, Instant};

async fn recent(c: &mut Client) -> Vec<Value> {
    c.request("recent.list", json!({})).await.unwrap()["entries"]
        .as_array()
        .unwrap()
        .clone()
}

/// Waits until the list, newest first, names these folders in this order.
async fn listed(c: &mut Client, names: &[&str]) -> Vec<Value> {
    let end = Instant::now() + common::PATIENCE;
    loop {
        let entries = recent(c).await;
        let got: Vec<&str> = entries.iter().filter_map(|e| e["name"].as_str()).collect();
        if got == names {
            return entries;
        }
        assert!(Instant::now() < end, "{names:?} never listed: {entries:#?}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[tokio::test]
async fn folders_and_projects_worked_in_are_listed_newest_first() {
    let mut h = Host::start();
    let plain = h.work().join("notes");
    let project = h.work().join("tool");
    let github = h.work().join("app");
    for dir in [
        &plain,
        &project.join(".git"),
        &github.join(".git"),
        &github.join("src"),
    ] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(project.join(".git").join("config"), "[core]\n").unwrap();
    std::fs::write(
        github.join(".git").join("config"),
        "[remote \"origin\"]\n\turl = https://github.com/o/app.git\n",
    )
    .unwrap();
    {
        let mut c = h.connect().await;
        let (_, tab) = workspace(&h, &mut c).await;
        type_line(&mut c, &tab, "cd notes").await;
        listed(&mut c, &["notes", "work"]).await;
        type_line(&mut c, &tab, "cd ../tool").await;
        listed(&mut c, &["tool", "notes", "work"]).await;
        type_line(&mut c, &tab, "cd ../app/src").await;
        let entries = listed(&mut c, &["app", "tool", "notes", "work"]).await;
        assert_eq!(entries[0]["kind"], "github");
        assert_eq!(entries[0]["repo"], "o/app");
        assert!(entries[0]["path"].as_str().unwrap().ends_with("app"));
        assert_eq!(entries[1]["kind"], "git");
        assert_eq!(entries[2]["kind"], "folder");
        std::fs::remove_dir_all(&plain).unwrap();
        listed(&mut c, &["app", "tool", "work"]).await;
    }
    h.reboot();
    h.run();
    let mut c = h.connect().await;
    let entries = recent(&mut c).await;
    assert!(entries.iter().any(|e| e["repo"] == "o/app"), "{entries:#?}");
}

#[tokio::test]
async fn a_list_with_worktrees_of_an_earlier_version_is_tidied_at_the_start() {
    let mut h = Host::start();
    let app = h.work().join("app");
    std::fs::create_dir_all(app.join(".git")).unwrap();
    std::fs::write(app.join(".git").join("config"), "[core]\n").unwrap();
    let entry = |path: std::path::PathBuf, name: &str, at: f64| json!({"path": path, "name": name, "kind": "git", "repo": null, "lastUsed": at});
    let gone = h.work().join("app.worktrees");
    let old = json!([
        entry(gone.join("one"), "one", 3.0),
        entry(gone.join("two"), "two", 2.0),
        entry(app.clone(), "app", 1.0),
    ]);
    std::fs::create_dir_all(h.data().join("state-dev")).unwrap();
    std::fs::write(h.data().join("state-dev/recent.json"), old.to_string()).unwrap();
    h.run();
    let mut c = h.connect().await;
    let entries = listed(&mut c, &["app"]).await;
    assert_eq!(entries[0]["lastUsed"], 3.0);
}
