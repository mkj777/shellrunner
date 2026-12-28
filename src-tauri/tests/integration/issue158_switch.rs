#![cfg(windows)]

use crate::common::tasks::*;
use crate::common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;

/// Lets the agent of a task run into its limit and returns its start and its takeover.
async fn switched(h: &Host, c: &mut Client, tab: &str) -> (Value, Value) {
    let before = h.claude_calls().len();
    type_line(c, tab, "limit").await;
    let resumed = || h.claude_calls().len() > before;
    assert!(eventually(60, resumed).await, "no switch\n{}", h.log());
    until(c, "switched and idle", |s| {
        s["tabs"][tab]["switching"].is_null() && s["tabs"][tab]["status"] == "idle"
    })
    .await;
    let calls = h.claude_calls();
    let of_tab: Vec<Value> = calls.into_iter().filter(|c| c["pane"] == tab).collect();
    assert_eq!(of_tab.len(), 2, "{of_tab:#?}");
    (of_tab[0].clone(), of_tab[1].clone())
}

/// The options of a start, without its prompt and the session it resumes.
fn options(call: &Value) -> Vec<String> {
    let args: Vec<String> = serde_json::from_value(call["args"].clone()).unwrap();
    let from = args.iter().position(|a| a == "--model").unwrap();
    args[from..]
        .iter()
        .take_while(|a| *a != "--")
        .cloned()
        .collect()
}

fn goes_on(first: &Value, second: &Value) {
    assert_ne!(first["config"], second["config"], "another account");
    assert_eq!(first["cwd"], second["cwd"]);
    assert_eq!(options(first), options(second));
    assert_eq!(second["args"][0], "--resume");
    let prompt = second["args"].as_array().unwrap().last().unwrap();
    assert!(
        prompt
            .as_str()
            .unwrap()
            .contains("Pick up the task where it stopped."),
        "{prompt}"
    );
}

#[tokio::test]
async fn a_task_agent_at_its_limit_goes_on_with_another_account() {
    let (h, mut c, repo) = host_of(&[".claude", ".claude2"], &[]).await;
    let asked = json!({"model": "opus", "effort": "high"});
    let tab = handed_out_with(&h, &mut c, "Snooze", &repo, asked).await;
    let (first, second) = switched(&h, &mut c, &tab).await;
    goes_on(&first, &second);
    let kept = options(&second).join(" ");
    for part in [
        "--model opus",
        "--effort high",
        "--strict-mcp-config",
        "--tools",
        "--settings",
        "--permission-mode auto",
    ] {
        assert!(kept.contains(part), "{part}: {kept}");
    }
    assert!(!kept.contains("--disable-slash-commands"), "{kept}");
    let task = task_until(&mut c, "Snooze", "its agent", |t| {
        t["agent"] == tab.as_str()
    })
    .await;
    assert_eq!(task["state"], "working");
}

#[tokio::test]
async fn a_task_agent_without_commands_switches_all_the_same() {
    let (h, mut c, repo) = host_of(&[".claude", ".claude2"], &[]).await;
    std::fs::write(h.home().join("fake-claude-no-commands"), "").unwrap();
    let tab = handed_out(&h, &mut c, "Snooze", &repo).await;
    let (first, second) = switched(&h, &mut c, &tab).await;
    goes_on(&first, &second);
    assert!(text(&mut c, &tab).await.contains("Unknown command: /exit"));
}
