#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::path::{Path, PathBuf};

const URL: &str = "https://github.com/o/app/pull/7";
const QUICK: &[(&str, &str)] = &[("SHELLRUNNER_PULL_REQUEST_SECS", "1")];

fn on_github(h: &Host, state: &str, draft: bool, closed: Option<&str>) {
    let list = json!([{"number": 7, "url": URL, "state": state, "isDraft": draft, "headRefOid": "",
        "isCrossRepository": false, "closedAt": closed}]);
    put(&h.bin().join("gh-pr.json"), &list.to_string());
}

fn row<'a>(s: &'a Value, tab: &str) -> &'a Value {
    let mut all = s["workspaces"].as_array().unwrap().iter();
    all.find(|w| w["root"].to_string().contains(tab)).unwrap()
}

fn shown(s: &Value, tab: &str) -> Value {
    row(s, tab)["pullRequest"].clone()
}

fn pr(draft: bool) -> Value {
    json!({"number": 7, "url": URL, "draft": draft})
}

/// A Claude the user started in a workspace of their own.
async fn claude(h: &Host, c: &mut Client) -> String {
    let (_, tab) = workspace(h, c).await;
    type_line(c, &tab, "claude").await;
    idle(c, &tab).await;
    tab
}

async fn started(h: &Host, c: &mut Client, by: &str, name: &str, args: Value) -> String {
    let mut all = json!({"task": "do a part", "folder": h.work().join("app"), "name": name});
    for (key, value) in args.as_object().unwrap() {
        all[key] = value.clone();
    }
    let out = h.tool(by, "start_agent", all);
    let new: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    let tab = new["id"].as_str().unwrap().to_string();
    idle(c, &tab).await;
    tab
}

/// A folder of the host's data, whose name ends in what kind of build it is.
fn folder_of(h: &Host, name: &str) -> PathBuf {
    let mut all = std::fs::read_dir(h.data()).unwrap().flatten();
    let named = |f: &std::fs::DirEntry| f.file_name().to_string_lossy().starts_with(name);
    all.find(named).unwrap().path()
}

/// Writes into the session of the Claude in `tab` that it ran `command` in `folder`.
fn ran(h: &Host, tab: &str, folder: &Path, command: &str, output: &str) {
    let file = folder_of(h, "bus")
        .join("panes")
        .join(format!("{tab}.json"));
    let pane: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let at = "2026-12-24T10:00:00Z";
    let lines = [
        json!({"type": "assistant", "timestamp": at, "cwd": folder, "message": {"content": [
            {"type": "tool_use", "id": "call-1", "name": "Bash", "input": {"command": command}}]}}),
        json!({"type": "user", "timestamp": at, "message": {"content": [
            {"type": "tool_result", "tool_use_id": "call-1", "content": output}]}}),
    ];
    use std::io::Write;
    let file = pane["transcript"].as_str().unwrap();
    let mut file = std::fs::OpenOptions::new().append(true).open(file).unwrap();
    for line in lines {
        writeln!(file, "{line}").unwrap();
    }
}

const PUSHED: &str = "To https://github.com/o/app.git\n * [new branch]      fix -> fix";

#[tokio::test]
async fn a_workspace_that_works_on_a_pull_request_itself_shows_it_and_stays_open() {
    let (mut h, mut c, _) = host_with(QUICK).await;
    let tab = claude(&h, &mut c).await;
    on_github(&h, "OPEN", true, None);
    ran(&h, &tab, &h.work(), "gh pr view 7", URL);
    type_line(&mut c, &tab, "work on it").await;
    expect_text(&mut c, &tab, "GOT: work on it").await;
    let_pass(std::time::Duration::from_secs(4)).await;
    assert!(
        shown(&state(&mut c).await, &tab).is_null(),
        "only looked at"
    );

    ran(&h, &tab, &h.work(), "git push -u origin fix", PUSHED);
    for draft in [true, false] {
        on_github(&h, "OPEN", draft, None);
        until(&mut c, "the row follows", |s| shown(s, &tab) == pr(draft)).await;
    }

    h.saved("that it is ready", |l| {
        let saved = l["tabs"][&tab].to_string();
        saved.contains(URL) && saved.contains("\"draft\":false")
    })
    .await;
    drop(c);
    h.reboot();
    h.run();
    let mut c = h.connect().await;
    assert_eq!(shown(&state(&mut c).await, &tab), pr(false));

    on_github(&h, "MERGED", false, Some("2099-01-01T00:00:00Z"));
    let s = until(&mut c, "merged", |s| shown(s, &tab)["over"] == "merged").await;
    assert!(shown(&s, &tab)["stays"].is_null(), "nothing has to hold it");
    asked(&h, 2).await;
    let s = state(&mut c).await;
    assert_eq!(shown(&s, &tab)["over"], "merged", "the workspace stays");

    on_github(&h, "MERGED", false, Some("2020-01-01T00:00:00Z"));
    until(&mut c, "gone a day later", |s| shown(s, &tab).is_null()).await;
}

#[tokio::test]
async fn the_branch_checked_out_counts_and_a_subagent_keeps_its_pull_request_to_itself() {
    let (h, mut c, repo) = host_with(QUICK).await;
    let lead = claude(&h, &mut c).await;
    let name = json!({"worktree": "feat/apart"});
    let sub = started(&h, &mut c, &lead, "apart", name).await;
    on_github(&h, "OPEN", true, None);
    ran(&h, &lead, &repo, "git push origin feat/apart", PUSHED);
    type_line(&mut c, &lead, "work on").await;
    until(&mut c, "at the subagent", |s| shown(s, &sub) == pr(true)).await;
    asked(&h, 2).await;
    assert!(shown(&state(&mut c).await, &lead).is_null());

    git(&repo, &["checkout", "-q", "-b", "by-hand"]);
    let (_, own) = workspace(&h, &mut c).await;
    type_line(&mut c, &own, "cd app; claude").await;
    idle(&mut c, &own).await;
    until(&mut c, "its branch", |s| shown(s, &own) == pr(true)).await;
}

#[tokio::test]
async fn what_a_subagent_starts_stands_right_under_it_also_after_a_restart() {
    let (mut h, mut c, _) = host_with(QUICK).await;
    let lead = claude(&h, &mut c).await;
    let a = started(&h, &mut c, &lead, "A", json!({})).await;
    let b = started(&h, &mut c, &lead, "B", json!({})).await;
    started(&h, &mut c, &a, "15", json!({})).await;
    started(&h, &mut c, &b, "17", json!({})).await;
    started(&h, &mut c, &a, "18", json!({})).await;
    let order = |s: &Value| {
        let all = s["workspaces"].as_array().unwrap().iter();
        let id = |of: &str| row(s, of)["id"].clone();
        let (lead, a, b) = (id(&lead), id(&a), id(&b));
        let level = |w: &Value| match &w["parent"] {
            p if *p == lead => 1,
            p if *p == a || *p == b => 2,
            _ => 0,
        };
        all.skip(1)
            .map(|w| (w["name"].as_str().unwrap().to_string(), level(w)))
            .collect::<Vec<_>>()
    };
    let stair = [("A", 1), ("15", 2), ("18", 2), ("B", 1), ("17", 2)].map(|(n, l)| (n.into(), l));
    assert_eq!(order(&state(&mut c).await), stair);
    drop(c);
    h.reboot();
    h.run();
    let mut c = h.connect().await;
    assert_eq!(order(&state(&mut c).await), stair);
}

#[tokio::test]
async fn a_computer_keeps_its_system_while_it_is_offline_and_after_a_restart() {
    let mut both = computers(2, |h| {
        h.claude_account(".claude");
    });
    let (mut other, mut h) = (both.pop().unwrap(), both.pop().unwrap());
    let mut c = h.connect().await;
    let mut there = other.connect().await;
    let id = join(&mut there, &mut c).await;
    assert!(!id.is_empty());
    let s = until(&mut c, "its system", |s| {
        s["peers"][0]["system"] == "Windows"
    })
    .await;
    assert_eq!(s["system"], "Windows", "its own");
    drop(there);
    other.kill();

    let known = folder_of(&h, "state").join("known.json");
    for (system, seen) in [(json!("macOS"), json!("macOS")), (Value::Null, Value::Null)] {
        drop(c);
        h.kill();
        let text = std::fs::read_to_string(&known).unwrap();
        let mut all: Value = serde_json::from_str(&text).unwrap();
        for member in all.as_object_mut().unwrap().values_mut() {
            assert!(member["system"].is_string() || member["system"].is_null());
            member["system"] = system.clone();
        }
        std::fs::write(&known, all.to_string()).unwrap();
        h.run();
        c = h.connect().await;
        let s = state(&mut c).await;
        assert_eq!(s["peers"][0]["online"], false);
        assert_eq!(s["peers"][0]["system"], seen);
    }
}
