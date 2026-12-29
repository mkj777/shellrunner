#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const URL: &str = "https://github.com/o/app/pull/7";

async fn quick() -> (Host, Client, PathBuf) {
    host_with(&[
        ("SHELLRUNNER_PULL_REQUEST_SECS", "1"),
        ("SHELLRUNNER_RESTED_SECS", "2"),
    ])
    .await
}

/// Waits until the agents have rested long enough to be closed and GitHub was asked again since,
/// so that one that is still there stays for another reason.
async fn settled(h: &Host) {
    let_pass(Duration::from_secs(3)).await;
    asked(h, 2).await;
}

/// What gh says of the pull request of every branch from now on.
fn on_github(h: &Host, state: &str, head: &str) {
    let list = json!([{"number": 7, "url": URL, "state": state, "isDraft": false,
        "headRefOid": head, "isCrossRepository": false}]);
    put(&h.bin().join("gh-pr.json"), &list.to_string());
}

/// Commits a file in the worktree and returns the commit.
fn work_in(worktree: &Path) -> String {
    std::fs::write(worktree.join("b.txt"), "b").unwrap();
    std::fs::create_dir_all(worktree.join("sub")).unwrap();
    std::fs::write(worktree.join("sub").join("c.txt"), "c").unwrap();
    git(worktree, &["add", "."]);
    git(worktree, &["commit", "-q", "-m", "work"]);
    git(worktree, &["rev-parse", "HEAD"])
}

/// Puts the work into the default branch of the remote as one new commit, as a squash merge does.
fn squash(h: &Host) {
    let other = h.work().join("other");
    git(&h.work(), &["clone", "-q", "remote.git", "other"]);
    std::fs::write(other.join("b.txt"), "b").unwrap();
    git(&other, &["add", "."]);
    git(&other, &["commit", "-q", "-m", "work (#7)"]);
    git(&other, &["push", "-q", "origin", "main"]);
}

/// Hands in a task whose pull request is open.
async fn handed_in(h: &Host, c: &mut Client, title: &str, repo: &Path) -> (String, PathBuf) {
    let tab = handed_out(h, c, title, repo).await;
    let t = task_until(c, title, "a worktree", |t| t["worktree"].is_string()).await;
    let worktree = PathBuf::from(t["worktree"].as_str().unwrap());
    on_github(h, "OPEN", &work_in(&worktree));
    let result = json!({"summary": "It works.", "decided": "", "verified": "Ran it."});
    let said = h.tool(&tab, "finish_task", result);
    assert!(said.contains("Handed in"), "{said}");
    (tab, worktree)
}

/// Starts an agent with a worktree of its own from another terminal.
async fn started(h: &Host, c: &mut Client, by: &str, repo: &Path, name: &str) -> (String, PathBuf) {
    let args = json!({"task": "work apart", "folder": repo, "worktree": format!("feat/{name}"),
        "name": name});
    let out = h.tool(by, "start_agent", args);
    let new: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    let tab = new["id"].as_str().unwrap().to_string();
    idle(c, &tab).await;
    (tab, PathBuf::from(new["worktree"].as_str().unwrap()))
}

async fn asleep(h: &Host, by: &str) {
    let sleeps = || h.tool(by, "list_agents", json!({})).contains("\"asleep\"");
    assert!(eventually(sleeps).await, "never asleep");
}

async fn closed(c: &mut Client, tab: &str) {
    until(c, "the workspace is closed", |s| {
        s["tabs"].get(tab).is_none()
    })
    .await;
}

async fn gone(worktree: &Path) {
    let end = Instant::now() + PATIENCE;
    while worktree.exists() {
        assert!(Instant::now() < end, "the worktree stayed");
        pause().await;
    }
}

/// The terminal of a conversation opened again, a row of the user's own in the sidebar.
async fn opened(c: &mut Client, title: &str) -> String {
    let s = state(c).await;
    let mut all = s["workspaces"].as_array().unwrap().iter();
    let ws = all.find(|w| w["name"] == title).unwrap();
    assert!(
        ws["parent"].is_null() && ws["startedBy"].is_null() && ws["desktop"] == false,
        "{ws}"
    );
    ws["root"]["active"].as_str().unwrap().to_string()
}

fn holding_id(s: &Value, tab: &str) -> Value {
    let mut all = s["workspaces"].as_array().unwrap().iter();
    all.find(|w| w["root"].to_string().contains(tab)).unwrap()["id"].clone()
}

#[tokio::test]
async fn a_handed_in_agent_sleeps_wakes_on_a_message_and_goes_after_the_merge() {
    let (h, mut c, repo) = quick().await;
    let (_, mine) = workspace(&h, &mut c).await;
    let (tab, worktree) = handed_in(&h, &mut c, "Snooze", &repo).await;
    c.request("term.attach", json!({"tab": tab})).await.unwrap();
    asleep(&h, &mine).await;
    assert!(worktree.is_dir());
    state(&mut c).await;
    c.output.remove(&tab);
    let listed = task_until(&mut c, "Snooze", "listed", |_| true).await;
    assert_eq!(listed["closed"], false);

    let note = json!({"task": "Snooze", "note": "Main has moved, solve the conflict."});
    let (said, error) = from_desktop(&h, "add_note", note);
    assert!(!error, "{said}");
    let told = || h.prompt_context().contains("solve the conflict");
    assert!(eventually(told).await, "{}", h.prompt_context());
    let calls = h.claude_calls();
    let woken = calls.iter().rfind(|c| c["pane"] == tab.as_str()).unwrap();
    assert!(woken["args"].to_string().contains("--resume"), "{woken}");
    assert_eq!(Path::new(woken["cwd"].as_str().unwrap()), worktree);
    let shown = |c: &Client| {
        let seen = c.output.get(&tab);
        seen.is_some_and(|o| String::from_utf8_lossy(o).contains("FAKE CLAUDE READY"))
    };
    assert!(
        c.wait(PATIENCE, shown).await,
        "a window that showed it before it slept sees nothing of the woken agent"
    );

    let now = state(&mut c).await;
    let pin = |on: bool| {
        let ws = holding_id(&now, &tab);
        json!({"workspace": ws, "pinned": on})
    };
    c.request("workspace.pin", pin(true)).await.unwrap();
    let head = git(&worktree, &["rev-parse", "HEAD"]);
    squash(&h);
    on_github(&h, "MERGED", &head);
    settled(&h).await;
    assert!(state(&mut c).await["tabs"].get(&tab).is_some(), "pinned");
    c.request("workspace.pin", pin(false)).await.unwrap();
    closed(&mut c, &tab).await;
    gone(&worktree).await;
    assert!(!git(&repo, &["branch", "--list", "task/snooze-t1"]).is_empty());
    let t = task_until(&mut c, "Snooze", "closed", |t| t["closed"] == true).await;
    assert!(t["note"].is_null(), "{t}");
    assert!(state(&mut c).await["tabs"].get(&mine).is_some());

    let (said, error) = from_desktop(&h, "open_task", json!({"task": "Snooze"}));
    assert!(!error && said.contains("open again"), "{said}");
    let again = opened(&mut c, "Snooze").await;
    idle(&mut c, &again).await;
    assert!(worktree.join("b.txt").is_file());
    let refused = h.tool(&tab, "open_task", json!({"task": "Snooze"}));
    assert!(refused.contains("not for a task agent"), "{refused}");
    let (said, _) = from_desktop(&h, "open_task", json!({"task": "Snooze"}));
    assert!(said.contains("already"), "{said}");
}

#[tokio::test]
async fn an_agent_of_start_agent_closes_with_its_merge_but_never_while_it_is_needed() {
    let (h, mut c, repo) = quick().await;
    let (_, mine) = workspace(&h, &mut c).await;
    let args = json!({"task": "look", "folder": repo, "name": "plain"});
    let out = h.tool(&mine, "start_agent", args);
    let new: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    let plain = new["id"].as_str().unwrap().to_string();
    let (tab, worktree) = started(&h, &mut c, &mine, &repo, "apart").await;
    let head = work_in(&worktree);
    on_github(&h, "OPEN", &head);
    settled(&h).await;
    assert!(state(&mut c).await["tabs"].get(&tab).is_some());

    type_line(&mut c, &tab, "question").await;
    until(&mut c, "the agent asks", |s| {
        s["tabs"][&tab]["status"] == "asking"
    })
    .await;
    on_github(&h, "MERGED", &head);
    settled(&h).await;
    assert!(state(&mut c).await["tabs"].get(&tab).is_some());
    assert!(worktree.is_dir());

    on_github(&h, "OPEN", &head);
    until(&mut c, "it is open again", |s| {
        let shown = row(s, &tab);
        shown["number"] == 7 && shown["over"].is_null()
    })
    .await;
    type_line(&mut c, &tab, "work on").await;
    let draft = json!({"tab": tab, "data": "not sent yet", "user": true});
    c.request("term.input", draft).await.unwrap();
    expect_text(&mut c, &tab, "GOT: work on").await;
    idle(&mut c, &tab).await;
    let seen = text(&mut c, &tab).await;
    let session = seen.split("READY ").nth(1).unwrap();
    let session: String = session.chars().take(36).collect();
    let pane = h.data().join(format!("bus-dev/panes/{tab}.json"));
    let pane: Value = serde_json::from_slice(&std::fs::read(pane).unwrap()).unwrap();
    let transcript = pane["transcript"].as_str().unwrap();
    let start = json!({"type": "user", "cwd": worktree}).to_string() + "\n";
    std::fs::write(transcript, start).unwrap();
    let below = json!({"hook_event_name": "Stop", "session_id": session,
        "cwd": worktree.join("sub")});
    h.helper(&["hook"], &tab, &below.to_string());
    settled(&h).await;
    assert!(state(&mut c).await["tabs"].get(&tab).is_some());

    on_github(&h, "MERGED", &head);
    closed(&mut c, &tab).await;
    gone(&worktree).await;
    let t = task_until(&mut c, "apart", "on the list", |t| t["closed"] == true).await;
    assert_eq!(t["state"], "done");
    assert_eq!(t["pull_request"]["url"], URL);
    assert_eq!(t["result"]["summary"], "Its pull request was merged.");
    let tabs = state(&mut c).await["tabs"].clone();
    assert!(tabs.get(&mine).is_some() && tabs.get(&plain).is_some());
    assert!(!git(&repo, &["branch", "--list", "feat/apart"]).is_empty());

    let (said, error) = from_desktop(&h, "open_task", json!({"task": "apart"}));
    assert!(!error && said.contains("open again"), "{said}");
    let again = opened(&mut c, "apart").await;
    idle(&mut c, &again).await;
    let calls = h.claude_calls();
    let resumed = calls.iter().rfind(|c| c["pane"] == again.as_str()).unwrap();
    assert!(resumed["args"].to_string().contains(&session), "{resumed}");
    assert_eq!(Path::new(resumed["cwd"].as_str().unwrap()), worktree);
}

#[tokio::test]
async fn only_a_pull_request_of_this_work_closes_an_agent_of_start_agent() {
    let (h, mut c, repo) = quick().await;
    let (_, mine) = workspace(&h, &mut c).await;
    let (tab, worktree) = started(&h, &mut c, &mine, &repo, "again").await;
    let head = work_in(&worktree);
    let old = json!([{"number": 7, "url": URL, "state": "MERGED", "isDraft": false,
        "headRefOid": head, "isCrossRepository": false, "closedAt": "2000-01-01T00:00:00Z"}]);
    put(&h.bin().join("gh-pr.json"), &old.to_string());
    settled(&h).await;
    assert!(state(&mut c).await["tabs"].get(&tab).is_some());

    git(&worktree, &["commit", "-q", "--allow-empty", "-m", "more"]);
    on_github(&h, "MERGED", &head);
    settled(&h).await;
    assert!(state(&mut c).await["tabs"].get(&tab).is_some());

    git(&worktree, &["branch", "-m", "feat/renamed"]);
    on_github(&h, "MERGED", &git(&worktree, &["rev-parse", "HEAD"]));
    closed(&mut c, &tab).await;
    let t = task_until(&mut c, "again", "on the list", |t| t["closed"] == true).await;
    assert_eq!(t["branch"], "feat/renamed");
}

#[tokio::test]
async fn work_that_is_in_no_merge_keeps_the_worktree_and_the_task_says_why() {
    let (h, mut c, repo) = quick().await;
    let (tab, worktree) = handed_in(&h, &mut c, "Half", &repo).await;
    let head = git(&worktree, &["rev-parse", "HEAD"]);
    std::fs::write(worktree.join("new.txt"), "n").unwrap();
    on_github(&h, "MERGED", &head);
    closed(&mut c, &tab).await;
    let why = |t: &Value| t["note"].as_str().is_some_and(|n| n.contains("stays"));
    let t = task_until(&mut c, "Half", "kept", why).await;
    assert!(t["note"].as_str().unwrap().contains("uncommitted"), "{t}");
    assert!(worktree.join("new.txt").is_file());
}

#[tokio::test]
async fn the_worktree_of_a_discarded_pull_request_goes_unless_it_has_more_than_github() {
    let (h, mut c, repo) = quick().await;
    let (_, mine) = workspace(&h, &mut c).await;
    let (tab, worktree) = handed_in(&h, &mut c, "Dropped", &repo).await;
    let head = git(&worktree, &["rev-parse", "HEAD"]);
    on_github(&h, "CLOSED", &head);
    closed(&mut c, &tab).await;
    gone(&worktree).await;
    let branch = git(&repo, &["rev-parse", "task/dropped-t1"]);
    assert_eq!(branch, head);
    let (said, error) = from_desktop(&h, "open_task", json!({"task": "Dropped"}));
    assert!(!error && said.contains("open again"), "{said}");
    let again = opened(&mut c, "Dropped").await;
    idle(&mut c, &again).await;
    assert!(worktree.join("b.txt").is_file());

    let (tab, worktree) = handed_in(&h, &mut c, "Ahead", &repo).await;
    let pushed = git(&worktree, &["rev-parse", "HEAD"]);
    git(
        &worktree,
        &["commit", "-q", "--allow-empty", "-m", "only here"],
    );
    on_github(&h, "CLOSED", &pushed);
    closed(&mut c, &tab).await;
    let why = |t: &Value| t["note"].as_str().is_some_and(|n| n.contains("stays"));
    let t = task_until(&mut c, "Ahead", "kept", why).await;
    assert!(
        t["note"]
            .as_str()
            .unwrap()
            .contains("in no merged or closed"),
        "{t}"
    );
    assert!(worktree.join("b.txt").is_file());

    let (tab, worktree) = started(&h, &mut c, &mine, &repo, "refused").await;
    on_github(&h, "CLOSED", &work_in(&worktree));
    closed(&mut c, &tab).await;
    gone(&worktree).await;
    let t = task_until(&mut c, "refused", "closed", |t| t["closed"] == true).await;
    assert_eq!(
        t["result"]["summary"],
        "Its pull request was closed without a merge."
    );
}

#[tokio::test]
async fn a_merge_while_shellrunner_was_off_is_caught_up_on() {
    let (mut h, mut c, repo) = quick().await;
    let (_, mine) = workspace(&h, &mut c).await;
    let (tab, worktree) = handed_in(&h, &mut c, "Snooze", &repo).await;
    let head = git(&worktree, &["rev-parse", "HEAD"]);
    let (other, others) = started(&h, &mut c, &mine, &repo, "apart").await;
    git(&others, &["merge", "-q", "--ff-only", &head]);
    asleep(&h, &mine).await;
    drop(c);
    h.reboot();
    on_github(&h, "MERGED", &head);
    h.run();
    let mut c = h.connect().await;
    closed(&mut c, &tab).await;
    closed(&mut c, &other).await;
    gone(&worktree).await;
    gone(&others).await;
}

#[tokio::test]
async fn without_an_answer_from_github_nothing_happens_and_nobody_is_told() {
    let (h, mut c, repo) = quick().await;
    let (_, mine) = workspace(&h, &mut c).await;
    let log = h.bin().join("asked.log");
    let fails =
        "@echo off\r\necho asked>>\"%~dp0asked.log\"\r\necho no network 1>&2\r\nexit /b 1\r\n";
    let (tab, worktree) = handed_in(&h, &mut c, "Snooze", &repo).await;
    replace_gh(&h, fails);
    asleep(&h, &mine).await;
    let count = || std::fs::read_to_string(&log).map_or(0, |l| l.lines().count());
    assert!(eventually(|| count() > 0).await, "gh was never asked");
    let before = count();
    let_pass(Duration::from_secs(6)).await;
    assert!(count() - before <= 2, "{} questions", count() - before);
    let t = task_until(&mut c, "Snooze", "listed", |_| true).await;
    assert!(
        t["closed"] == false && t["note"].is_null() && t["error"].is_null(),
        "{t}"
    );
    assert!(state(&mut c).await["tabs"].get(&tab).is_some());
    assert!(worktree.is_dir());
    assert!(!h.log().contains("network"), "{}", h.log());
}

/// The pull request in the row of the workspace that holds `tab`.
fn row(s: &Value, tab: &str) -> Value {
    let mut all = s["workspaces"].as_array().unwrap().iter();
    all.find(|w| w["root"].to_string().contains(tab))
        .map_or(Value::Null, |w| w["pullRequest"].clone())
}

/// Opens a sleeping agent, stops a turn in it and types a few keys that it deletes again.
async fn looked_into(h: &Host, c: &mut Client, tab: &str) {
    c.request("term.attach", json!({"tab": tab})).await.unwrap();
    idle(c, tab).await;
    expect_box_after(c, tab, "READY").await;
    let turn = h.hold_turns();
    type_line(c, tab, "interrupted").await;
    until(c, "the turn is stopped", |s| {
        s["tabs"][tab]["status"] == "working"
    })
    .await;
    drop(turn);
    idle(c, tab).await;
    for key in ["n", "o", "\u{7f}", "\u{7f}"] {
        let input = json!({"tab": tab, "data": key, "user": true});
        c.request("term.input", input).await.unwrap();
    }
}

#[tokio::test]
async fn an_agent_the_user_looked_into_goes_with_the_merge_also_with_text_in_its_input() {
    let (h, mut c, repo) = quick().await;
    let (_, mine) = workspace(&h, &mut c).await;
    let (tab, worktree) = handed_in(&h, &mut c, "Snooze", &repo).await;
    asleep(&h, &mine).await;
    looked_into(&h, &mut c, &tab).await;
    let text = |data: &str| json!({"tab": tab, "data": data, "user": true});
    c.request("term.input", text("wait")).await.unwrap();
    let head = git(&worktree, &["rev-parse", "HEAD"]);
    squash(&h);
    on_github(&h, "MERGED", &head);
    closed(&mut c, &tab).await;
    gone(&worktree).await;
}

#[tokio::test]
async fn a_started_agent_that_stays_after_the_merge_says_why() {
    let (h, mut c, repo) = quick().await;
    let (_, mine) = workspace(&h, &mut c).await;
    let (tab, worktree) = started(&h, &mut c, &mine, &repo, "apart").await;
    let head = work_in(&worktree);
    on_github(&h, "OPEN", &head);
    until(&mut c, "it is shown", |s| row(s, &tab)["number"] == 7).await;
    let says = |why: &'static str| {
        let tab = tab.clone();
        move |s: &Value| row(s, &tab)["over"] == "merged" && row(s, &tab)["stays"] == why
    };

    let pin = json!({"workspace": holding_id(&state(&mut c).await, &tab), "pinned": true});
    c.request("workspace.pin", pin.clone()).await.unwrap();
    git(&worktree, &["commit", "-q", "--allow-empty", "-m", "more"]);
    on_github(&h, "MERGED", &head);
    until(&mut c, "it is pinned", says("its workspace is pinned")).await;
    let mut unpin = pin;
    unpin["pinned"] = json!(false);
    c.request("workspace.pin", unpin).await.unwrap();
    let ahead = says("it has work that came after its pull request");
    until(&mut c, "it went on", ahead).await;

    on_github(&h, "MERGED", &git(&worktree, &["rev-parse", "HEAD"]));
    closed(&mut c, &tab).await;
}
