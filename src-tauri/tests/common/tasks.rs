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

/// A stand-in for gh that lists the pull request from `gh-pr.json` next to it, for a single branch and
/// for each of up to four that are asked about together. A search for issues gets `gh-search.json`.
const GH: &str = r#"@echo off
cd /d "%~dp0"
if "%~1"=="pr" if "%~2"=="list" goto single
if "%~1"=="issue" goto issue
if "%~4"=="graphql" goto mine
if "%~1"=="api" if "%~2"=="graphql" goto together
echo []
exit /b 0
:issue
if exist issue-%~3.json (type issue-%~3.json & exit /b 0)
echo GraphQL: Could not resolve to an issue 1>&2
exit /b 1
:mine
if exist gh-mine.json (type gh-mine.json) else (echo {"data":{"search":{"nodes":[]}}})
exit /b 0
:single
echo asked>>asked.log
goto list
:together
echo %* | findstr /c:"search(query" >nul && goto search
echo asked>>asked.log
if exist gh-graphql.json (type gh-graphql.json & exit /b 0)
echo {"data":{"r0":{"b0":{"nodes":
call :list
for %%i in (1 2 3) do (
echo },"b%%i":{"nodes":
call :list
)
echo }}}}
exit /b 0
:search
echo asked>>searched.log
if exist gh-search.json (type gh-search.json & exit /b 0)
echo gh: HTTP 502 1>&2
exit /b 1
:list
if exist gh-pr.json (type gh-pr.json) else (echo [])
exit /b 0
"#;

/// Goes before the stand-in for gh: waits for `SHELLRUNNER_TEST_LAG` milliseconds if that is set, and
/// hands over to the script of `replace_gh`, once there is one.
const REPLACED: &str = concat!(
    "@if defined SHELLRUNNER_TEST_LAG pwsh -NoProfile -Command ",
    "\"Start-Sleep -Milliseconds $env:SHELLRUNNER_TEST_LAG\" <nul\r\n",
    "@if exist \"%~dp0gh-now.cmd\" \"%~dp0gh-now.cmd\" %*\r\n",
);

/// A stand-in for gh without a network. Like the other one it does not count the question for the
/// user's own pull requests, which has a rhythm of its own.
pub const OFFLINE: &str = "@echo off\r\nif not \"%~4\"==\"graphql\" echo asked>>\"%~dp0asked.log\"\r\necho no network 1>&2\r\nexit /b 1\r\n";

/// Lets another script answer for gh from now on. The host may be asking gh right now, and cmd holds
/// a script while it reads it, so the stand-in itself cannot be written to.
pub fn replace_gh(h: &Host, script: &str) {
    let written = h.bin().join("gh-next.cmd");
    std::fs::write(&written, script).unwrap();
    std::fs::rename(written, h.bin().join("gh-now.cmd")).unwrap();
}

/// Puts an issue of `o/app` where the stand-in for gh finds it.
pub fn issue(h: &Host, number: u64, state: &str, labels: &[&str]) {
    let labels: Vec<Value> = labels.iter().map(|l| json!({ "name": l })).collect();
    let url = format!("https://github.com/o/app/issues/{number}");
    let said = json!({"state": state, "url": url, "labels": labels});
    let file = h.bin().join(format!("issue-{number}.json"));
    std::fs::write(file, said.to_string()).unwrap();
}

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
    let trusted = json!({ "projects": trusted_work(h) });
    std::fs::write(h.home().join(".claude/.claude.json"), trusted.to_string()).unwrap();
    std::fs::write(h.home().join(".claude.json"), trusted.to_string()).unwrap();
    let gh = REPLACED.to_string() + &GH.replace('\n', "\r\n");
    std::fs::write(h.bin().join("gh.cmd"), gh).unwrap();
    repo
}

pub async fn host() -> (Host, Client, PathBuf) {
    host_with(&[]).await
}

pub async fn host_with(envs: &[(&str, &str)]) -> (Host, Client, PathBuf) {
    host_of(&[".claude"], envs).await
}

pub async fn host_of(accounts: &[&str], envs: &[(&str, &str)]) -> (Host, Client, PathBuf) {
    let mut h = Host::dirs().env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage");
    for account in accounts {
        h.claude_account(account);
    }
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

/// Waits until the host asked GitHub this often from now on, so that what it said before has had
/// its effect.
pub async fn asked(h: &Host, times: usize) {
    let log = h.bin().join("asked.log");
    let count = || std::fs::read_to_string(&log).map_or(0, |l| l.lines().count());
    let from = count();
    assert!(
        eventually(|| count() >= from + times).await,
        "GitHub was not asked {times} times\n{}",
        h.log()
    );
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
    let end = std::time::Instant::now() + PATIENCE;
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
pub async fn handed_out(h: &Host, c: &mut Client, title: &str, repo: &Path) -> String {
    handed_out_with(h, c, title, repo, json!({})).await
}

/// `handed_out` with further arguments of `start_task`.
pub async fn handed_out_with(
    h: &Host,
    c: &mut Client,
    title: &str,
    repo: &Path,
    extra: Value,
) -> String {
    let mut args =
        json!({"title": title, "task": "Do it and show that it works.", "project": repo});
    for (key, value) in extra.as_object().into_iter().flatten() {
        args[key] = value.clone();
    }
    let (said, error) = from_desktop(h, "start_task", args);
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
