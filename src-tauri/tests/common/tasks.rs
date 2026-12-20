//! Tasks with a repository and a stand-in for gh.

use super::*;
use std::path::Path;

pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-C"])
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A stand-in for gh that answers from files next to it: `gh-pr.json` lists the open pull request,
/// `gh-seen.json` is how it stands. A merge takes `gh-merged.json` for that, or fails once while
/// `gh-refuses.json` is there and takes that; a rerun takes `gh-rerun.json`. Both are noted in `gh-calls.log`.
const GH: &str = r#"@echo off
cd /d "%~dp0"
if "%~1"=="pr" if "%~2"=="list" goto list
if "%~1"=="pr" if "%~2"=="merge" goto merge
if "%~1"=="run" goto rerun
if "%~2"=="graphql" goto seen
echo %* | findstr deployments >nul && goto deployments
if exist gh-commits.json (type gh-commits.json) else (echo [])
exit /b 0
:deployments
if exist gh-deployments.json (type gh-deployments.json) else (echo [])
exit /b 0
:list
if exist gh-pr.json (type gh-pr.json) else (echo [])
exit /b 0
:seen
if exist gh-signed-out (
  echo To get started with GitHub CLI, please run:  gh auth login 1>&2
  exit /b 4
)
type gh-seen.json
exit /b 0
:merge
echo %* >> gh-calls.log
if exist gh-refuses.json (
  move /y gh-refuses.json gh-seen.json >nul
  echo Head branch was modified. Review and try the merge again. 1>&2
  exit /b 1
)
copy /y gh-merged.json gh-seen.json >nul
exit /b 0
:rerun
echo %* >> gh-calls.log
copy /y gh-rerun.json gh-seen.json >nul
exit /b 0
"#;

/// A repository of `o/app` the accounts trust, whose remote is a folder here, and the stand-in for gh.
pub fn prepared(h: &Host) -> PathBuf {
    let repo = h.work().join("app");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "a").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    let remote = h.work().join("remote.git");
    git(
        h.work().as_path(),
        &["clone", "-q", "--bare", "app", "remote.git"],
    );
    const ON_GITHUB: &str = "https://github.com/o/app.git";
    git(&repo, &["remote", "add", "origin", ON_GITHUB]);
    let here = format!(
        "url.{}.insteadOf",
        remote.to_string_lossy().replace('\\', "/")
    );
    git(&repo, &["config", &here, ON_GITHUB]);
    let key = h.work().to_string_lossy().replace('\\', "/");
    let trusted = json!({"projects": {key.as_str(): {"hasTrustDialogAccepted": true}}});
    std::fs::write(h.home().join(".claude/.claude.json"), trusted.to_string()).unwrap();
    std::fs::write(h.home().join(".claude.json"), trusted.to_string()).unwrap();
    std::fs::write(h.bin().join("gh.cmd"), GH.replace('\n', "\r\n")).unwrap();
    repo
}

pub async fn host() -> (Host, Client, PathBuf) {
    host_with(&[]).await
}

pub async fn host_with(envs: &[(&str, &str)]) -> (Host, Client, PathBuf) {
    let mut h = Host::dirs().env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage");
    h.claude_account(".claude");
    h.fake_claude();
    let repo = prepared(&h);
    let gh = h.bin().join("gh.cmd");
    for (name, value) in envs {
        h = h.env(name, value);
    }
    let mut h = h.env("SHELLRUNNER_GH", &gh.to_string_lossy());
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    (h, c, repo)
}

pub fn call(name: &str, args: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": name, "arguments": args}})
}

/// What the Claude desktop app hears from one tool, and whether it was an error.
pub fn from_desktop(h: &Host, name: &str, args: Value) -> (String, bool) {
    let reply = h.desktop(&[call(name, args)]);
    let result = &reply[0]["result"];
    let said = result["content"][0]["text"]
        .as_str()
        .unwrap_or("")
        .to_string();
    (said, result["isError"] == true)
}

pub async fn tasks(c: &mut Client) -> Vec<Value> {
    let listed = c.request("tasks.list", json!({})).await.unwrap();
    listed["tasks"].as_array().cloned().unwrap_or_default()
}

/// Waits until the task with this title passes the check.
pub async fn task_until(
    c: &mut Client,
    title: &str,
    what: &str,
    check: impl Fn(&Value) -> bool,
) -> Value {
    let end = std::time::Instant::now() + Duration::from_secs(40);
    loop {
        let all = tasks(c).await;
        if let Some(t) = all.iter().find(|t| t["title"] == title && check(t)) {
            return t.clone();
        }
        assert!(
            std::time::Instant::now() < end,
            "never happened: {what}\n{all:#?}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

pub async fn idle(c: &mut Client, tab: &str) {
    until(c, "the agent is idle", |s| {
        s["tabs"][tab]["agent"] == "claude" && s["tabs"][tab]["status"] == "idle"
    })
    .await;
}

/// Hands out a task from the Claude desktop app and waits for its agent.
pub async fn handed_out(h: &Host, c: &mut Client, title: &str, kind: &str, repo: &Path) -> String {
    let (said, error) = from_desktop(
        h,
        "start_task",
        json!({"title": title, "task": "Do it and show that it works.", "kind": kind,
            "project": repo}),
    );
    assert!(!error, "{said}");
    let t = task_until(c, title, "an agent", |t| t["agent"].is_string()).await;
    let tab = t["agent"].as_str().unwrap().to_string();
    idle(c, &tab).await;
    tab
}

pub fn args_of(h: &Host, tab: &str) -> Vec<String> {
    let calls = h.claude_calls();
    let last = calls.iter().rfind(|c| c["pane"] == tab).unwrap();
    serde_json::from_value(last["args"].clone()).unwrap()
}
