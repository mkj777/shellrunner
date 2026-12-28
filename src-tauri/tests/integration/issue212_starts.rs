#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// A host whose starts count as hanging after so many seconds. The first account asks before it
/// begins, the second does not.
async fn host(hangs_after: &str) -> (Host, Client, PathBuf) {
    let mut h = Host::dirs()
        .env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage")
        .env("SHELLRUNNER_START_SECS", hangs_after);
    h.only_own_programs();
    h.claude_account(".claude");
    h.claude_account(".claude2");
    h.fake_claude();
    h.fake_agents(&["codex", "antigravity"]);
    let repo = prepared(&h);
    let gh = h.bin().join("gh.cmd");
    let mut h = h.env("SHELLRUNNER_GH", &gh.to_string_lossy());
    std::fs::write(h.home().join(".claude/fake-claude-asks"), "").unwrap();
    let servers = "[mcp_servers.shellrunner]\ncommand = 'x'\n";
    std::fs::write(h.codex_account(".codex").join("config.toml"), servers).unwrap();
    h.antigravity_account(json!({}));
    let servers = json!({"mcpServers": {"shellrunner": {}}}).to_string();
    let google = h.home().join(".gemini/config/mcp_config.json");
    std::fs::create_dir_all(google.parent().unwrap()).unwrap();
    std::fs::write(google, servers).unwrap();
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    (h, c, repo)
}

fn waits(s: &Value, tab: &str) -> bool {
    let of = |w: &&Value| {
        panes(&w["root"])
            .iter()
            .any(|p| p["tabs"].to_string().contains(tab))
    };
    let list = s["workspaces"].as_array().unwrap();
    list.iter().find(of).is_some_and(|w| w["waiting"] == 1)
}

/// Whether the reason names the trust question, so the program runs and has shown it. Before that
/// a start on a slow machine counts as hanging too.
fn trust(why: &Value) -> bool {
    let why = why.as_str().unwrap_or("");
    why.contains("whether you trust the folder")
}

/// Whether the task needs the user because its agent shows the trust question.
fn asks(t: &Value) -> bool {
    t["state"] == "needs you" && trust(&t["question"]["text"])
}

fn agent(h: &Host, by: &str, tab: &str) -> Value {
    let list: Value = serde_json::from_str(&h.tool(by, "list_agents", json!({}))).unwrap();
    let others = list["others"].as_array().unwrap();
    others
        .iter()
        .find(|a| a["id"] == tab)
        .cloned()
        .unwrap_or_default()
}

/// The terminal of the user's session, from which agents are started.
async fn session(h: &Host, c: &mut Client) -> String {
    let made = c
        .request("workspace.create", json!({"cwd": h.work()}))
        .await
        .unwrap();
    made["tab"].as_str().unwrap().to_string()
}

fn started(h: &Host, by: &str, args: Value) -> Value {
    let out = h.tool(by, "start_agent", args);
    serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"))
}

#[tokio::test]
async fn a_hanging_task_needs_the_user_and_goes_on_once_it_is_answered() {
    let (h, mut c, repo) = host("4").await;
    let args = json!({"title": "Menu", "task": "Do it.", "project": repo, "account": "Claude 1"});
    let (said, error) = from_desktop(&h, "start_task", args);
    assert!(
        !error && said.contains("with the account Claude 1"),
        "{said}"
    );
    let task = task_until(&mut c, "Menu", "it hangs", asks).await;
    assert_eq!(task["account"], "Claude 1");
    let tab = task["agent"].as_str().unwrap().to_string();
    until(&mut c, "its workspace waits", |s| waits(s, &tab)).await;
    let (said, _) = from_desktop(&h, "tasks", json!({}));
    assert!(said.contains("needs you: Claude asks"), "{said}");
    assert!(said.contains("Claude 1"), "{said}");
    let answer = json!({"task": "Menu", "answer": "yes"});
    let (said, error) = from_desktop(&h, "answer_task", answer);
    assert!(error && said.contains("in its terminal"), "{said}");

    type_line(&mut c, &tab, "").await;
    idle(&mut c, &tab).await;
    task_until(&mut c, "Menu", "it goes on", |t| t["state"] == "working").await;
    until(&mut c, "nothing waits", |s| !waits(s, &tab)).await;
    let context = context_with(&h, &["Do it."]).await;
    assert!(context.contains("Do it."), "{context}");
}

#[tokio::test]
async fn a_hanging_task_moves_to_another_account_with_its_task_and_worktree() {
    let (h, mut c, repo) = host("4").await;
    let args =
        json!({"title": "Menu", "task": "Paint it blue.", "project": repo, "account": "Claude 1"});
    let (said, error) = from_desktop(&h, "start_task", args);
    assert!(!error, "{said}");
    let task = task_until(&mut c, "Menu", "it hangs", asks).await;
    let tab = task["agent"].as_str().unwrap().to_string();
    let moved = json!({"agent": tab, "action": "switch", "account": "Claude 2"});
    let (said, error) = from_desktop(&h, "control_agent", moved);
    assert!(!error && said.contains("starts anew on Claude 2"), "{said}");
    idle(&mut c, &tab).await;
    let now = task_until(&mut c, "Menu", "it works", |t| t["state"] == "working").await;
    assert_eq!(now["account"], "Claude 2");
    assert_eq!(now["worktree"], task["worktree"]);
    let calls = h.claude_calls();
    let of_tab: Vec<&Value> = calls.iter().filter(|c| c["pane"] == tab.as_str()).collect();
    assert_eq!(of_tab.len(), 2, "{of_tab:#?}");
    assert_eq!(of_tab[0]["cwd"], of_tab[1]["cwd"]);
    assert_eq!(of_tab[0]["args"], of_tab[1]["args"]);
    assert_ne!(of_tab[0]["config"], of_tab[1]["config"]);
    let context = context_with(&h, &["Paint it blue."]).await;
    assert_eq!(context.matches("Paint it blue.").count(), 1, "{context}");
}

#[tokio::test]
async fn a_hanging_claude_goes_on_as_codex_and_back() {
    let (h, mut c, _) = host("4").await;
    let me = session(&h, &mut c).await;
    let new = started(
        &h,
        &me,
        json!({"task": "Paint it blue.", "folder": h.work(), "account": "Claude 1"}),
    );
    let tab = new["id"].as_str().unwrap().to_string();
    until(&mut c, "it hangs", |s| waits(s, &tab)).await;
    let shown = || trust(&agent(&h, &me, &tab)["waiting_for"]);
    assert!(eventually(shown).await, "{}", agent(&h, &me, &tab));
    std::fs::write(h.bin().join("stand-in/asks"), "").unwrap();
    let to = |account: &str| json!({"agent": tab, "action": "switch", "account": account});
    let said = h.tool(&me, "control_agent", to("Codex"));
    assert!(said.contains("starts anew on Codex"), "{said}");
    until(&mut c, "codex hangs", |s| {
        s["tabs"][&tab]["agent"] == "codex" && waits(s, &tab)
    })
    .await;
    assert!(eventually(|| !h.agent_calls(&tab).is_empty()).await);
    let calls = h.agent_calls(&tab);
    let prompt = calls[0]["args"].as_array().unwrap().last().unwrap();
    let file = prompt
        .as_str()
        .unwrap()
        .split("It stands in the file ")
        .nth(1)
        .unwrap();
    let file = file.split(": read all").next().unwrap();
    assert!(std::fs::read_to_string(file)
        .unwrap()
        .contains("Paint it blue."));
    let said = h.tool(&me, "control_agent", to("Claude 2"));
    assert!(said.contains("starts anew on Claude 2"), "{said}");
    idle(&mut c, &tab).await;
    let context = context_with(&h, &["Paint it blue."]).await;
    assert!(context.contains("Paint it blue."), "{context}");
}

#[tokio::test]
async fn a_hanging_agent_is_listed_with_its_place_and_can_be_closed() {
    let (h, mut c, repo) = host("4").await;
    std::fs::write(h.bin().join("stand-in/asks"), "").unwrap();
    let me = session(&h, &mut c).await;
    for (provider, account) in [
        ("claude", "Claude 1"),
        ("codex", "Codex"),
        ("antigravity", "Antigravity"),
    ] {
        let new = started(
            &h,
            &me,
            json!({"task": "x", "folder": repo, "provider": provider, "account": account}),
        );
        let tab = new["id"].as_str().unwrap().to_string();
        assert_eq!(new["account"], account);
        let listed = agent(&h, &me, &tab);
        assert_eq!(listed["status"], "starting", "{listed}");
        assert_eq!(listed["project"], "app", "{listed}");
        assert_eq!(listed["account"], account, "{listed}");
        assert!(
            listed["folder"].as_str().unwrap().ends_with("app"),
            "{listed}"
        );
        until(&mut c, "it hangs", |s| waits(s, &tab)).await;
        let asks = || {
            let listed = agent(&h, &me, &tab);
            listed["status"] == "asking" && trust(&listed["waiting_for"])
        };
        assert!(eventually(asks).await, "{}", agent(&h, &me, &tab));
        let close = json!({"agent": tab, "action": "close"});
        let said = h.tool(&me, "control_agent", close);
        assert!(said.contains("are closed"), "{said}");
        assert!(state(&mut c).await["tabs"][&tab].is_null());
    }
}

#[tokio::test]
async fn a_slow_start_and_a_normal_one_give_no_notice() {
    const LIMIT: Duration = Duration::from_secs(15);
    let (h, mut c, _) = host(&LIMIT.as_secs().to_string()).await;
    std::fs::write(h.home().join(".claude2/fake-claude-slow"), "5").unwrap();
    let me = session(&h, &mut c).await;
    let mut starts = Vec::new();
    for args in [
        json!({"task": "x", "folder": h.work(), "account": "Claude 2"}),
        json!({"task": "x", "folder": h.work(), "provider": "codex"}),
        json!({"task": "x", "folder": h.work(), "provider": "antigravity"}),
    ] {
        let asked = Instant::now();
        let tab = started(&h, &me, args)["id"].as_str().unwrap().to_string();
        starts.push((tab, asked, false));
    }
    // A notice may only come for a start that really took longer than the limit, which a busy
    // computer can cause, and never for an agent that has begun.
    let since = Instant::now();
    let past = LIMIT + Duration::from_secs(3);
    while since.elapsed() < past || starts.iter().any(|(.., begun)| !begun) {
        assert!(since.elapsed() < PATIENCE, "not all began: {starts:?}");
        for (tab, asked, begun) in &mut starts {
            let listed = agent(&h, &me, tab);
            if listed["status"] == "asking" {
                assert!(!*begun && asked.elapsed() >= LIMIT, "{listed}");
            }
            *begun |= listed["status"] == "idle";
        }
        pause().await;
    }
    for (tab, ..) in &starts {
        assert_eq!(state(&mut c).await["tabs"][tab]["status"], "idle");
    }
}
