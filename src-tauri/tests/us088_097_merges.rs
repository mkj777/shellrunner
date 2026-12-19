#![cfg(windows)]

mod common;

use common::tasks::*;
use common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::path::PathBuf;

const TITLE: &str = "Snooze mails";

/// A task whose agent hands in, and the pull request the stand-in for gh shows.
struct Pull {
    h: Host,
    c: Client,
    worktree: PathBuf,
}

/// What one review of `head` found, as the review workflow writes it.
fn reviewed(id: &str, head: &str, blocker: Option<&str>) -> Value {
    let mut findings = vec![
        json!({"id": format!("{id}-2"), "severity": "minor", "path": "b.txt", "line": 1, "text": "An odd name."}),
    ];
    if let Some(text) = blocker {
        findings.push(json!({"id": format!("{id}-1"), "severity": "blocker", "path": "a.txt", "line": 7, "text": text}));
    }
    let marker = json!({"v": 1, "commit": head, "state": if blocker.is_some() { "blocked" } else { "passed" },
        "blockers": blocker.iter().map(|_| format!("{id}-1")).collect::<Vec<_>>(), "resolved": [], "findings": findings});
    json!({"id": id, "author": {"login": "github-actions", "__typename": "Bot"}, "commit": {"oid": head},
        "body": format!("Read it.\n\n<!-- claude-review:{marker} -->")})
}

fn job(name: &str, workflow: &str, status: &str, conclusion: Option<&str>) -> Value {
    let run = json!({"databaseId": if workflow == "CI" { 11 } else { 22 }, "event": "pull_request", "workflow": {"name": workflow}});
    json!({"__typename": "CheckRun", "name": name, "status": status, "conclusion": conclusion,
        "detailsUrl": format!("https://github.com/o/app/runs/{name}"), "checkSuite": {"workflowRun": run},
        "annotations": {"nodes": []}})
}

fn green(name: &str, workflow: &str) -> Value {
    job(name, workflow, "COMPLETED", Some("SUCCESS"))
}

fn red(name: &str, workflow: &str) -> Value {
    job(name, workflow, "COMPLETED", Some("FAILURE"))
}

fn pull(head: &str, jobs: Vec<Value>, reviews: Vec<Value>) -> Value {
    json!({"data": {"repository": {"mergeCommitAllowed": true, "squashMergeAllowed": true,
        "defaultBranchRef": {"name": "main"}, "pullRequest": {"state": "OPEN", "isDraft": false,
        "isCrossRepository": false, "mergeable": "MERGEABLE", "headRefName": "task/snooze-mails-t1",
        "headRefOid": head, "baseRefName": "main", "reviews": {"nodes": reviews},
        "commits": {"nodes": [{"commit": {"oid": head,
            "checkSuites": {"pageInfo": {"hasNextPage": false}, "nodes": []},
            "statusCheckRollup": {"contexts": {"pageInfo": {"hasNextPage": false}, "nodes": jobs}}}}]}}}}})
}

fn clean(head: &str) -> Value {
    pull(
        head,
        vec![green("check", "CI"), green("review", "Claude Review")],
        vec![reviewed("R1", head, None)],
    )
}

fn merged(head: &str) -> Value {
    let mut pr = clean(head);
    pr["data"]["repository"]["pullRequest"]["state"] = json!("MERGED");
    pr
}

impl Pull {
    async fn start() -> Pull {
        let (h, mut c, repo) = host_with(&[("SHELLRUNNER_WATCH_SECS", "0.5")]).await;
        handed_out(&h, &mut c, TITLE, "feature", &repo).await;
        Pull::of(h, c).await
    }

    async fn of(h: Host, mut c: Client) -> Pull {
        let t = task_until(&mut c, TITLE, "a worktree", |t| t["worktree"].is_string()).await;
        std::fs::write(
            h.bin().join("gh-pr.json"),
            json!([{"number": 7, "url": "https://github.com/o/app/pull/7"}]).to_string(),
        )
        .unwrap();
        let worktree = PathBuf::from(t["worktree"].as_str().unwrap());
        Pull { h, c, worktree }
    }

    /// Writes one answer of gh in a single step, as the host reads it at any time.
    fn says(&self, file: &str, answer: &Value) {
        let path = self.h.bin().join(file);
        let new = path.with_extension("new");
        std::fs::write(&new, answer.to_string()).unwrap();
        for _ in 0..50 {
            if std::fs::rename(&new, &path).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("{file} could not be written");
    }

    fn shows(&self, answer: &Value) {
        self.says("gh-seen.json", answer);
    }

    fn calls(&self) -> String {
        std::fs::read_to_string(self.h.bin().join("gh-calls.log")).unwrap_or_default()
    }

    fn commit(&self, file: &str) -> String {
        std::fs::write(self.worktree.join(file), file).unwrap();
        git(&self.worktree, &["add", "."]);
        git(&self.worktree, &["commit", "-q", "-m", file]);
        git(&self.worktree, &["rev-parse", "HEAD"])
    }

    async fn task(&mut self, what: &str, check: impl Fn(&Value) -> bool) -> Value {
        task_until(&mut self.c, TITLE, what, check).await
    }

    async fn in_state(&mut self, state: &str) -> Value {
        self.task(state, |t| t["state"] == state).await
    }

    async fn hand_in(&mut self) {
        let agent = self.task("an agent", |t| t["agent"].is_string()).await["agent"].clone();
        let said = self.h.tool(
            agent.as_str().unwrap(),
            "finish_task",
            json!({"summary": "Mails can be snoozed.", "decided": "", "verified": "Ran it."}),
        );
        assert!(said.contains("Handed in"), "{said}");
    }

    fn told(&self, text: &str) -> usize {
        self.h.prompt_context().matches(text).count()
    }
}

#[tokio::test]
async fn a_clean_pull_request_is_merged_at_the_commit_that_was_checked() {
    let mut p = Pull::start().await;
    let head = p.commit("b.txt");
    let running = vec![
        green("check", "CI"),
        job("review", "Claude Review", "IN_PROGRESS", None),
    ];
    p.shows(&pull(&head, running, vec![]));
    p.says("gh-merged.json", &merged(&head));
    p.says("gh-commits.json", &json!([{"sha": "new"}, {"sha": "old"}]));
    p.says(
        "gh-deployments.json",
        &json!([{"sha": "old", "environment": "Production"}]),
    );
    p.hand_in().await;
    let before = p.h.claude_calls().len();
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    assert_eq!(p.in_state("checking").await["state"], "checking");
    assert_eq!(p.calls(), "");

    p.shows(&clean(&head));
    let t = p.in_state("done").await;
    let calls = p.calls();
    assert_eq!(calls.lines().count(), 1, "{calls}");
    for part in ["pr merge 7", "--repo o/app", "--merge"] {
        assert!(calls.contains(part), "{part}: {calls}");
    }
    assert!(
        calls.contains(&format!("--match-head-commit {head}")),
        "{calls}"
    );
    assert!(!calls.contains("delete"), "{calls}");
    assert_eq!(t["result"]["summary"], "Mails can be snoozed.");
    assert_eq!(t["result"]["minor"], json!(["b.txt:1: An odd name."]));
    let notes = t["result"]["notes"].to_string();
    assert!(
        notes.contains("merged it into main") && notes.contains("live"),
        "{notes}"
    );
    assert_eq!(p.h.claude_calls().len(), before, "watching starts no agent");
    assert_eq!(p.h.prompt_context(), "", "watching wakes no agent");
    let record = state(&mut p.c).await["chef"]["record"].to_string();
    assert!(
        record.contains("T1 allowed the merge of pull request 7"),
        "{record}"
    );
}

#[tokio::test]
async fn what_is_open_wakes_the_agent_once_with_everything() {
    let mut p = Pull::start().await;
    let first = p.commit("b.txt");
    let mut open = pull(&first, vec![red("check", "CI"), red("lint", "CI")], vec![]);
    open["data"]["repository"]["pullRequest"]["mergeable"] = json!("CONFLICTING");
    p.shows(&open);
    p.hand_in().await;
    p.in_state("working").await;
    let woken = eventually(20, || p.told("cannot be merged yet") > 0).await;
    assert!(woken, "{}", p.h.prompt_context());
    for part in ["check", "lint", "conflicts with main"] {
        assert!(p.told(part) > 0, "{part}: {}", p.h.prompt_context());
    }
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    assert_eq!(p.told("cannot be merged yet"), 1);
    assert_eq!(p.calls(), "");

    let second = p.commit("c.txt");
    p.says("gh-merged.json", &merged(&second));
    p.hand_in().await;
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(
        p.told("cannot be merged yet"),
        1,
        "GitHub still shows the old commit"
    );
    p.shows(&clean(&second));
    p.in_state("done").await;
    assert!(p.calls().contains(&second), "{}", p.calls());
}

#[tokio::test]
async fn a_commit_that_comes_between_check_and_merge_is_checked_first() {
    let mut p = Pull::start().await;
    let first = p.commit("b.txt");
    let second = "5ec0nd";
    let pending = job("check", "CI", "QUEUED", None);
    p.says("gh-refuses.json", &pull(second, vec![pending], vec![]));
    p.says("gh-merged.json", &merged(second));
    p.shows(&clean(&first));
    p.hand_in().await;
    assert!(
        eventually(20, || p.calls().contains(&first)).await,
        "{}",
        p.calls()
    );
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    assert_eq!(p.in_state("checking").await["state"], "checking");
    assert_eq!(p.calls().lines().count(), 1, "{}", p.calls());
    p.shows(&clean(second));
    p.in_state("done").await;
    let calls = p.calls();
    assert!(calls.lines().last().unwrap().contains(second), "{calls}");
}

#[tokio::test]
async fn opus_takes_over_after_two_reviews_with_a_blocker() {
    let mut p = Pull::start().await;
    let blocked = |id: &str, head: &str, text: &str| {
        let jobs = vec![green("check", "CI"), red("review", "Claude Review")];
        pull(head, jobs, vec![reviewed(id, head, Some(text))])
    };
    let old = p.in_state("working").await["agent"].clone();
    let head = p.commit("b.txt");
    p.shows(&blocked("R1", &head, "It loses the draft."));
    p.hand_in().await;
    assert!(eventually(20, || p.told("It loses the draft.") == 1).await);
    assert_eq!(p.told("An odd name."), 0, "minor findings start no round");

    let head = p.commit("c.txt");
    p.shows(&blocked("R2", &head, "It loses the attachment."));
    p.hand_in().await;
    let t = p
        .task("a new agent", |t| {
            t["agent"].is_string() && t["agent"] != old
        })
        .await;
    assert_eq!(
        (&t["model"], &t["effort"]),
        (&json!("opus"), &json!("high"))
    );
    let new = t["agent"].as_str().unwrap().to_string();
    idle(&mut p.c, &new).await;
    let s = state(&mut p.c).await;
    assert!(
        s["tabs"][old.as_str().unwrap()].is_null(),
        "the old agent is closed"
    );
    let call =
        p.h.claude_calls()
            .into_iter()
            .rfind(|c| c["pane"] == new.as_str())
            .unwrap();
    let cwd = PathBuf::from(call["cwd"].as_str().unwrap());
    assert_eq!(cwd.file_name(), p.worktree.file_name());
    let args = call["args"].to_string();
    assert!(
        args.contains("\"opus\"") && args.contains("\"high\""),
        "{args}"
    );
    assert!(!args.contains("--resume"), "{args}");
    let given = std::fs::read_to_string(p.h.context_log_path()).unwrap();
    for part in [
        "Do it and show that it works.",
        "pull/7",
        "It loses the attachment.",
    ] {
        assert!(given.contains(part), "{part}: {given}");
    }

    for (id, file) in [("R3", "d.txt"), ("R4", "e.txt")] {
        let head = p.commit(file);
        p.shows(&blocked(id, &head, "Still lost."));
        p.hand_in().await;
        p.task("acted on", |t| t["state"] != "checking").await;
    }
    let t = p.in_state("needs you").await;
    let why = t["question"]["text"].as_str().unwrap();
    assert!(why.contains("Two reviews in a row"), "{why}");
    assert_eq!(p.calls(), "");

    let head = git(&p.worktree, &["rev-parse", "HEAD"]);
    p.says("gh-merged.json", &merged(&head));
    let mut fixed = clean(&head);
    fixed["data"]["repository"]["pullRequest"]["reviews"]["nodes"][0]["id"] = json!("R5");
    p.shows(&fixed);
    let t = p.in_state("done").await;
    let notes = t["result"]["notes"].to_string();
    assert!(notes.contains("Opus took over"), "{notes}");
}

#[tokio::test]
async fn an_answered_finding_is_reviewed_again_without_an_agent() {
    let mut p = Pull::start().await;
    let head = p.commit("b.txt");
    let jobs = vec![green("check", "CI"), red("review", "Claude Review")];
    p.shows(&pull(
        &head,
        jobs,
        vec![reviewed("R1", &head, Some("It loses the draft."))],
    ));
    p.says("gh-rerun.json", &clean(&head));
    p.says("gh-merged.json", &merged(&head));
    p.hand_in().await;
    assert!(eventually(20, || p.told("It loses the draft.") == 1).await);
    p.hand_in().await;
    p.in_state("done").await;
    let calls = p.calls();
    assert!(
        calls.contains("run rerun 22 --failed --repo o/app"),
        "{calls}"
    );
    assert_eq!(p.told("It loses the draft."), 1);
}

#[tokio::test]
async fn the_user_is_asked_where_nothing_was_checked_or_gh_is_signed_out() {
    let mut p = Pull::start().await;
    let head = p.commit("b.txt");
    std::fs::write(p.h.bin().join("gh-signed-out"), "").unwrap();
    p.shows(&pull(&head, vec![], vec![]));
    p.hand_in().await;
    let t = p.in_state("needs you").await;
    assert!(
        t["question"]["text"]
            .as_str()
            .unwrap()
            .contains("not signed in"),
        "{t}"
    );

    std::fs::remove_file(p.h.bin().join("gh-signed-out")).unwrap();
    let t = p
        .task("no checks", |t| {
            t["question"]
                .to_string()
                .contains("no checks and no review")
        })
        .await;
    assert_eq!(t["state"], "needs you");
    assert_eq!(t["pull_request"]["url"], "https://github.com/o/app/pull/7");
    assert_eq!(p.calls(), "");

    let agent = t["agent"].as_str().unwrap().to_string();
    type_line(&mut p.c, &agent, "work on something").await;
    expect_text(&mut p.c, &agent, "GOT: work on something").await;
    idle(&mut p.c, &agent).await;
    let after = p.in_state("needs you").await;
    assert_eq!(after["question"], t["question"], "a turn of its agent");

    p.shows(&merged(&head));
    let t = p.in_state("done").await;
    assert!(
        t["result"]["notes"]
            .to_string()
            .contains("outside shellrunner"),
        "{t}"
    );
    assert_eq!(p.calls(), "");
}

#[tokio::test]
async fn a_task_without_the_users_yes_is_not_merged() {
    let (h, mut c, repo) = host_with(&[("SHELLRUNNER_WATCH_SECS", "0.5")]).await;
    let (_, mine) = workspace(&h, &mut c).await;
    let args = json!({"title": TITLE, "task": "Do it.", "kind": "feature", "project": repo});
    let said = h.tool(&mine, "start_task", args);
    assert!(said.contains("wait for your own yes"), "{said}");
    let mut p = Pull::of(h, c).await;
    let head = p.commit("b.txt");
    p.shows(&clean(&head));
    p.hand_in().await;
    let t = p.in_state("needs you").await;
    assert!(
        t["question"]["text"]
            .as_str()
            .unwrap()
            .contains("up to you"),
        "{t}"
    );
    tokio::time::sleep(std::time::Duration::from_secs(7)).await;
    assert_eq!(p.calls(), "");
}
