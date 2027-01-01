#![cfg(windows)]

use crate::common;
use crate::common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A stand-in for the limit endpoints that counts requests.
fn usage_server(status: Arc<Mutex<u16>>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]).into_owned();
            let codex = request.starts_with("GET /codex");
            log.lock().unwrap().push(request);
            let code = *status.lock().unwrap();
            let body = if codex {
                json!({"rate_limit": {
                    "primary_window": {"used_percent": 7, "limit_window_seconds": 18000, "reset_after_seconds": 600},
                    "secondary_window": {"used_percent": 8, "limit_window_seconds": 604800, "reset_after_seconds": 6000}
                }})
            } else {
                json!({
                    "five_hour": {"utilization": 41.0, "resets_at": "2099-01-01T00:00:00Z"},
                    "seven_day": {"utilization": 0.0, "resets_at": "2099-01-05T00:00:00Z"}
                })
            }
            .to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (url, seen)
}

fn account<'a>(s: &'a Value, id: &str) -> &'a Value {
    s["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == id)
        .unwrap_or_else(|| panic!("no account {id} in {:#}", s["accounts"]))
}

#[tokio::test]
async fn logged_in_accounts_are_found_and_can_be_renamed_and_hidden() {
    let h = Host::dirs();
    for d in [".claude", ".claude2", ".claude-work"] {
        h.claude_account(d);
    }
    h.codex_account(".codex");
    h.codex_account(".codex-art");
    std::fs::create_dir_all(h.home().join(".claude-empty")).unwrap();
    let mut h = h;
    h.run();
    let mut c = h.connect().await;
    let s = state(&mut c).await;
    let ids: Vec<&str> = s["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            ".claude",
            ".claude-work",
            ".claude2",
            ".codex",
            ".codex-art"
        ]
    );
    assert_eq!(account(&s, ".claude")["takesOver"], true);
    assert_eq!(account(&s, ".codex")["takesOver"], false);

    c.request(
        "account.set",
        json!({"account": ".claude2", "name": "Team", "hidden": true, "takesOver": false}),
    )
    .await
    .unwrap();
    let s = state(&mut c).await;
    let a = account(&s, ".claude2");
    assert_eq!(a["name"], "Team");
    assert_eq!(a["hidden"], true);
    assert_eq!(a["takesOver"], false);
    assert!(h.home().join(".claude2/.credentials.json").is_file());
}

#[tokio::test]
async fn adding_an_account_creates_the_folder_and_starts_the_login() {
    let h = Host::start();
    h.claude_account(".claude");
    h.fake_claude();
    let mut c = h.connect().await;
    let made = c
        .request("account.add", json!({"name": "My Team", "kind": "claude"}))
        .await
        .unwrap();
    assert_eq!(made["account"], ".claude-my-team");
    assert!(h.home().join(".claude-my-team").is_dir());
    let tab = made["tab"].as_str().unwrap();
    expect_text(&mut c, tab, "FAKE CLAUDE READY").await;
    assert!(h.claude_calls()[0]["config"]
        .as_str()
        .unwrap()
        .ends_with(".claude-my-team"));
}

#[tokio::test]
async fn what_is_opened_by_hand_runs_with_the_default_account() {
    let mut h = Host::start();
    h.claude_account(".claude");
    h.claude_account(".claude2");
    let mut c = h.connect().await;
    let made = c
        .request(
            "workspace.create",
            json!({"cwd": h.work(), "account": ".claude2"}),
        )
        .await
        .unwrap();
    let first = made["tab"].as_str().unwrap().to_string();
    expect_text(&mut c, &first, "> ").await;
    type_line(&mut c, &first, "\"dir=$env:CLAUDE_CONFIG_DIR\"").await;
    expect_text(&mut c, &first, ".claude2").await;

    let other = c
        .request("workspace.create", json!({"cwd": h.work()}))
        .await
        .unwrap();
    let mut opened = vec![other["tab"].as_str().unwrap().to_string()];
    for (method, params) in [
        (
            "tab.new",
            json!({"workspace": made["workspace"], "kind": "term"}),
        ),
        ("tab.split", json!({"tab": first, "dir": "row"})),
    ] {
        let tab = c.request(method, params).await.unwrap()["tab"]
            .as_str()
            .unwrap()
            .to_string();
        opened.push(tab);
    }
    for tab in &opened {
        expect_text(&mut c, tab, "> ").await;
        type_line(&mut c, tab, "\"dir=[$env:CLAUDE_CONFIG_DIR]\"").await;
        expect_text(&mut c, tab, "\\.claude]").await;
    }

    h.reboot();
    h.run();
    let mut c = h.connect().await;
    let s = state(&mut c).await;
    assert_eq!(s["tabs"][&first]["account"], ".claude", "{s}");
}

#[tokio::test]
async fn limits_show_without_setup_and_requests_stay_in_budget() {
    let status = Arc::new(Mutex::new(200u16));
    let (url, seen) = usage_server(status.clone());
    let h = Host::dirs();
    let google = h.antigravity_account(json!({"command": {"data": {"groups": [{"buckets": [
        {"id": "gemini-5h", "remaining_fraction": 0.75, "reset_time": "2099-01-01T00:00:00Z"},
        {"id": "gemini-weekly", "remaining_fraction": 1.0, "reset_time": "2099-01-05T00:00:00Z"},
    ]}]}}}));
    let mut h = h
        .env("SHELLRUNNER_USAGE_URL", &format!("{url}/claude"))
        .env("SHELLRUNNER_CODEX_USAGE_URL", &format!("{url}/codex"))
        .env("SHELLRUNNER_ANTIGRAVITY_USAGE", &google.to_string_lossy());
    h.claude_account(".claude");
    h.codex_account(".codex");
    h.run();
    let mut c = h.connect().await;
    let s = until(&mut c, "limits", |s| {
        s["usage"][".claude"]["fiveHour"]["utilization"] == 41.0
            && s["usage"][".codex"]["sevenDay"]["utilization"] == 8.0
            && s["usage"][".gemini"]["fiveHour"]["utilization"] == 25.0
    })
    .await;
    assert_eq!(s["usage"][".gemini"]["sevenDay"]["utilization"], 0.0);
    let accounts = s["accounts"].as_array().unwrap();
    let google = accounts.iter().find(|a| a["id"] == ".gemini").unwrap();
    assert_eq!(google["kind"], "antigravity");
    assert_eq!(google["name"], "Antigravity");
    assert_eq!(google["takesOver"], false);
    assert!(s["usage"][".claude"]["sevenDay"]["resetsAt"].is_string());
    assert_eq!(
        s["forecast"]["text"],
        "You will have room to spare until your reset"
    );
    for account in s["accounts"].as_array().unwrap() {
        assert_eq!(
            account["forecast"]["text"], "You will have room to spare until your reset",
            "each account has its own: {account}"
        );
    }
    let count = || seen.lock().unwrap().len();
    let after_start = count();
    for _ in 0..3 {
        c.request("usage.refresh", json!({"account": ".claude"}))
            .await
            .unwrap();
    }
    let_pass(Duration::from_millis(500)).await;
    assert_eq!(count(), after_start, "at most once a minute per account");
    assert!(seen.lock().unwrap()[0].contains("Bearer "));
}

#[tokio::test]
async fn a_failed_request_keeps_the_last_values_and_shows_no_reason() {
    let status = Arc::new(Mutex::new(429u16));
    let (url, _) = usage_server(status);
    let h = Host::dirs().env("SHELLRUNNER_USAGE_URL", &format!("{url}/claude"));
    let dir = h.claude_account(".claude");
    let login = std::fs::File::options()
        .write(true)
        .open(dir.join(".credentials.json"))
        .unwrap();
    login.set_modified(std::time::UNIX_EPOCH).unwrap();
    std::fs::write(
        dir.join("shellrunner-limits.json"),
        r#"{"at": 1000, "rate_limits": {"five_hour": {"used_percentage": 55}}}"#,
    )
    .unwrap();
    let mut h = h;
    h.run();
    let mut c = h.connect().await;
    eventually("the refused request", || {
        h.log().contains("not fetched: too many requests")
    })
    .await;
    let usage = state(&mut c).await["usage"][".claude"].clone();
    assert_eq!(usage["fiveHour"]["utilization"], 55.0);
    assert!(usage.get("error").is_none(), "{usage}");
}

#[tokio::test]
async fn nothing_changes_in_account_folders_before_the_user_agrees() {
    let h = Host::dirs();
    let dir = h.claude_account(".claude");
    h.claude_account(".claude2");
    std::fs::create_dir_all(h.home().join(".claude2/projects/p")).unwrap();
    std::fs::write(h.home().join(".claude2/projects/p/s.jsonl"), "two").unwrap();
    let mut h = h;
    h.run();
    let mut c = h.connect().await;
    let setup = c.request("setup.status", json!({})).await.unwrap();
    assert_eq!(setup["consented"], false);
    assert!(setup["changes"].as_array().unwrap().len() >= 2);
    let_pass(Duration::from_millis(500)).await;
    assert!(!dir.join("settings.json").exists());
    assert!(h.home().join(".claude2/projects/p/s.jsonl").is_file());
    assert!(!h
        .home()
        .join(".claude2/projects.shellrunner-backup")
        .exists());
}

#[tokio::test]
async fn hooks_tools_and_shared_sessions_are_added_and_can_be_removed() {
    let h = Host::dirs();
    let one = h.claude_account(".claude");
    let two = h.claude_account(".claude2");
    let broken = h.claude_account(".claude3");
    let codex = h.codex_account(".codex");
    h.antigravity_account(json!({}));
    let google = h.home().join(".gemini/config/mcp_config.json");
    std::fs::write(
        one.join("settings.json"),
        r#"{"model":"opus","hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo mine"}]}]},"permissions":{"allow":["Bash(ls)"]}}"#,
    )
    .unwrap();
    std::fs::write(broken.join("settings.json"), "{ not json").unwrap();
    std::fs::write(codex.join("config.toml"), "model = \"x\"\n").unwrap();
    std::fs::create_dir_all(one.join("projects/p")).unwrap();
    std::fs::write(one.join("projects/p/one.jsonl"), "one").unwrap();
    std::fs::create_dir_all(two.join("projects/p")).unwrap();
    std::fs::write(two.join("projects/p/two.jsonl"), "two").unwrap();
    let mut h = h;
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": true}))
        .await
        .unwrap();

    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap();
    let settings: Value = serde_json::from_str(&read(one.join("settings.json"))).unwrap();
    assert_eq!(settings["model"], "opus");
    assert!(settings.to_string().contains("echo mine"));
    assert!(settings["hooks"]["SessionStart"]
        .to_string()
        .contains("agent hook"));
    assert!(settings["permissions"]["allow"]
        .as_array()
        .unwrap()
        .contains(&json!("mcp__shellrunner")));
    assert!(read(two.join(".claude.json")).contains("\"shellrunner\""));
    assert!(read(codex.join("config.toml")).contains("[mcp_servers.shellrunner]"));
    assert!(read(google.clone()).contains("shellrunner-agent"));
    assert_eq!(read(broken.join("settings.json")), "{ not json");
    assert_eq!(read(two.join("projects/p/one.jsonl")), "one");
    assert_eq!(read(one.join("projects/p/two.jsonl")), "two");
    assert!(two
        .join("projects.shellrunner-backup/p/two.jsonl")
        .is_file());

    c.request("setup.remove", json!({})).await.unwrap();
    let settings = read(one.join("settings.json"));
    assert!(settings.contains("echo mine") && settings.contains("Bash(ls)"));
    assert!(!settings.contains("agent hook") && !settings.contains("mcp__shellrunner"));
    assert!(!read(two.join(".claude.json")).contains("shellrunner"));
    assert!(!read(codex.join("config.toml")).contains("shellrunner"));
    assert!(!read(google).contains("shellrunner"));
    assert!(!std::fs::symlink_metadata(two.join("projects"))
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(read(two.join("projects/p/two.jsonl")), "two");
    assert_eq!(read(one.join("projects/p/one.jsonl")), "one");
}

async fn consent(c: &mut Client) {
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
}

/// Opens a terminal of this account and types the line into it.
async fn in_account(h: &Host, c: &mut Client, account: &str, line: &str) -> String {
    let made = c
        .request(
            "workspace.create",
            json!({"cwd": h.work(), "account": account}),
        )
        .await
        .unwrap();
    let tab = made["tab"].as_str().unwrap().to_string();
    expect_text(c, &tab, "> ").await;
    type_line(c, &tab, line).await;
    tab
}

/// Runs a first conversation on this account and returns its session id.
async fn talk(h: &Host, c: &mut Client, account: &str) -> String {
    let tab = in_account(h, c, account, "claude").await;
    let out = expect_text(c, &tab, "FAKE CLAUDE READY").await;
    type_line(c, &tab, "/exit").await;
    expect_text(c, &tab, "FAKE CLAUDE BYE").await;
    let id = out.split("FAKE CLAUDE READY ").nth(1).unwrap();
    id.split_whitespace().next().unwrap().to_string()
}

async fn resumes(h: &Host, c: &mut Client, account: &str, session: &str) {
    let tab = in_account(h, c, account, &format!("claude --resume {session}")).await;
    expect_text(c, &tab, &format!("FAKE CLAUDE READY {session}")).await;
    let call = h.claude_calls().pop().unwrap();
    assert!(
        call["config"].as_str().unwrap().ends_with(account),
        "{call}"
    );
}

async fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let end = std::time::Instant::now() + common::PATIENCE;
    while !done() {
        assert!(std::time::Instant::now() < end, "{what}");
        pause().await;
    }
}

fn shared(account: &std::path::Path, folder: &str) -> bool {
    std::fs::symlink_metadata(account.join(folder)).is_ok_and(|m| m.file_type().is_symlink())
}

#[tokio::test]
async fn every_account_can_resume_every_session() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.claude_account(".claude2");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    consent(&mut c).await;
    let first = talk(&h, &mut c, ".claude").await;
    resumes(&h, &mut c, ".claude2", &first).await;
    let second = talk(&h, &mut c, ".claude2").await;
    resumes(&h, &mut c, ".claude", &second).await;
}

#[tokio::test]
async fn everything_that_belongs_to_a_session_comes_along_and_goes_back() {
    const FOLDERS: [&str; 5] = ["projects", "file-history", "tasks", "plans", "paste-cache"];
    let mut h = Host::dirs();
    let one = h.claude_account(".claude");
    let two = h.claude_account(".claude2");
    for folder in FOLDERS {
        std::fs::create_dir_all(two.join(folder).join("s1")).unwrap();
        std::fs::write(two.join(folder).join("s1/data"), folder).unwrap();
    }
    std::fs::write(two.join("history.jsonl"), "mine").unwrap();
    h.run();
    let mut c = h.connect().await;
    let setup = c.request("setup.status", json!({})).await.unwrap();
    for folder in FOLDERS {
        assert!(setup["changes"].to_string().contains(folder), "{setup}");
    }
    consent(&mut c).await;
    for folder in FOLDERS {
        assert!(shared(&two, folder), "{folder}");
        let data = std::fs::read_to_string(one.join(folder).join("s1/data")).unwrap();
        assert_eq!(data, folder);
    }
    assert!(!one.join("history.jsonl").exists(), "prompt history stays");

    c.request("setup.remove", json!({})).await.unwrap();
    for folder in FOLDERS {
        assert!(!shared(&two, folder), "{folder}");
        let data = std::fs::read_to_string(two.join(folder).join("s1/data")).unwrap();
        assert_eq!(data, folder);
    }
}

#[tokio::test]
async fn an_account_added_in_the_app_shares_before_its_first_session() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    consent(&mut c).await;
    let first = talk(&h, &mut c, ".claude").await;
    let made = c
        .request("account.add", json!({"name": "team", "kind": "claude"}))
        .await
        .unwrap();
    let team = h.home().join(".claude-team");
    assert!(shared(&team, "projects"));
    let tab = made["tab"].as_str().unwrap();
    expect_text(&mut c, tab, "FAKE CLAUDE READY").await;
    resumes(&h, &mut c, ".claude-team", &first).await;

    c.request("setup.remove", json!({})).await.unwrap();
    assert!(!shared(&team, "projects"), "also without a login");
    let settings = std::fs::read_to_string(team.join("settings.json")).unwrap();
    assert!(!settings.contains("agent hook"), "{settings}");
}

#[tokio::test]
async fn an_account_created_outside_the_app_joins_without_a_restart() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    consent(&mut c).await;
    let late = h.claude_account(".claude9");
    eventually("linked", || shared(&late, "projects")).await;
    let first = talk(&h, &mut c, ".claude").await;
    resumes(&h, &mut c, ".claude9", &first).await;
}

#[tokio::test]
async fn a_folder_that_is_in_use_is_shared_as_soon_as_it_is_free() {
    let mut h = Host::dirs();
    let one = h.claude_account(".claude");
    let two = h.claude_account(".claude2");
    std::fs::create_dir_all(two.join("projects/p")).unwrap();
    std::fs::write(two.join("projects/p/old.jsonl"), "old").unwrap();
    let held = std::fs::File::open(two.join("projects/p/old.jsonl")).unwrap();
    h.run();
    let mut c = h.connect().await;
    consent(&mut c).await;
    assert!(!shared(&two, "projects"), "in use");
    drop(held);
    eventually("linked", || shared(&two, "projects")).await;
    assert_eq!(
        std::fs::read_to_string(one.join("projects/p/old.jsonl")).unwrap(),
        "old"
    );
}

#[tokio::test]
async fn a_limit_that_has_reset_shows_nothing_used_before_the_next_fetch() {
    let h = Host::dirs().env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage");
    let dir = h.claude_account(".claude");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    std::fs::write(
        dir.join("shellrunner-limits.json"),
        json!({"at": now, "rate_limits": {
            "five_hour": {"used_percentage": 100, "resets_at": now + 12},
            "seven_day": {"used_percentage": 80, "resets_at": now + 86_400}}})
        .to_string(),
    )
    .unwrap();
    let mut h = h;
    h.run();
    let mut c = h.connect().await;
    until(&mut c, "the full limit", |s| {
        s["usage"][".claude"]["fiveHour"]["utilization"] == 100.0
    })
    .await;

    let told = c
        .wait(common::PATIENCE, |c| {
            c.events.iter().any(|e| {
                let five = &e["data"]["usage"][".claude"]["fiveHour"];
                e["event"] == "state" && five["utilization"] == 0.0 && five["resetsAt"].is_null()
            })
        })
        .await;
    assert!(told, "the windows hear of the reset");
    let s = state(&mut c).await;
    assert_eq!(s["usage"][".claude"]["sevenDay"]["utilization"], 80.0);
    assert!(s["usage"][".claude"]["sevenDay"]["resetsAt"].is_string());
}
