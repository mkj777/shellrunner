#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};

fn config(h: &Host) -> Value {
    let text = std::fs::read_to_string(
        h.home()
            .join("Claude desktop")
            .join("claude_desktop_config.json"),
    )
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

#[tokio::test]
async fn the_claude_desktop_app_gets_shellrunner_with_one_click_and_loses_it_again() {
    let mut h = Host::dirs();
    let dir = h.home().join("Claude desktop");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("claude_desktop_config.json"),
        json!({"theme": "dark", "mcpServers": {"other": {"command": "other-server"}}}).to_string(),
    )
    .unwrap();
    h.run();
    let mut c = h.connect().await;
    let status = c.request("desktop.status", json!({})).await.unwrap();
    assert_eq!(
        (status["found"].clone(), status["added"].clone()),
        (json!(true), json!(false))
    );

    let added = c.request("desktop.add", json!({})).await.unwrap();
    assert_eq!(
        (added["added"].clone(), added["state"].clone()),
        (json!(true), json!("waiting"))
    );
    let now = config(&h);
    let entry = &now["mcpServers"]["shellrunner"];
    assert!(entry["command"]
        .as_str()
        .unwrap()
        .ends_with("shellrunner-agent.exe"));
    assert_eq!(entry["args"], json!(["agent", "mcp"]));
    assert_eq!(entry["env"]["SHELLRUNNER_DESKTOP"], "1");
    assert_eq!(now["mcpServers"]["other"]["command"], "other-server");
    assert_eq!(now["theme"], "dark");

    let removed = c.request("desktop.remove", json!({})).await.unwrap();
    assert_eq!(
        (removed["added"].clone(), removed["state"].clone()),
        (json!(false), json!("disconnected"))
    );
    let now = config(&h);
    assert!(now["mcpServers"].get("shellrunner").is_none());
    assert_eq!(now["mcpServers"]["other"]["command"], "other-server");
}

#[tokio::test]
async fn without_the_claude_desktop_app_nothing_is_written() {
    let mut h = Host::dirs();
    h.run();
    let mut c = h.connect().await;
    let status = c.request("desktop.status", json!({})).await.unwrap();
    assert_eq!(
        (
            status["found"].clone(),
            status["added"].clone(),
            status["state"].clone()
        ),
        (json!(false), json!(false), json!("absent"))
    );
    assert!(c.request("desktop.add", json!({})).await.is_err());
    assert!(!h.home().join("Claude desktop").exists());
}

#[tokio::test]
async fn a_config_that_is_not_json_is_left_alone() {
    let mut h = Host::dirs();
    let dir = h.home().join("Claude desktop");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("claude_desktop_config.json"), "{ not json").unwrap();
    h.run();
    let mut c = h.connect().await;
    assert!(c.request("desktop.add", json!({})).await.is_err());
    assert_eq!(
        std::fs::read_to_string(dir.join("claude_desktop_config.json")).unwrap(),
        "{ not json"
    );
}

#[tokio::test]
async fn the_desktop_app_sees_the_agents_and_can_message_them() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, tab) = workspace(&h, &mut c).await;
    type_line(&mut c, &tab, "claude").await;
    expect_text(&mut c, &tab, "FAKE CLAUDE READY").await;
    until(&mut c, "agent known", |s| {
        s["tabs"][&tab]["agent"] == "claude"
    })
    .await;

    let call = |id: u64, name: &str, args: Value| json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": args}});
    let answers = h.desktop(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        call(2, "list_agents", json!({})),
        call(3, "start_agent", json!({"task": "do something"})),
        call(
            4,
            "send_message",
            json!({"to": tab, "message": "hello from the desktop"}),
        ),
    ]);
    let names: Vec<&str> = answers[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"list_agents") && names.contains(&"send_message"));
    assert!(!names.contains(&"hand_over"));
    let listed = answers[1]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        listed.contains(&tab) && listed.contains("claude-desktop"),
        "{listed}"
    );
    assert_eq!(answers[2]["result"]["isError"], true);
    assert!(answers[2]["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("folder"));
    assert!(answers[3]["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .starts_with("Sent to"));
}

#[tokio::test]
async fn adding_twice_changes_nothing_and_a_missing_file_is_made() {
    let mut h = Host::dirs();
    let dir = h.home().join("Claude desktop");
    std::fs::create_dir_all(&dir).unwrap();
    h.run();
    let mut c = h.connect().await;
    c.request("desktop.remove", json!({})).await.unwrap();
    assert!(!dir.join("claude_desktop_config.json").exists());
    c.request("desktop.add", json!({})).await.unwrap();
    let once = std::fs::read(dir.join("claude_desktop_config.json")).unwrap();
    c.request("desktop.add", json!({})).await.unwrap();
    assert_eq!(
        once,
        std::fs::read(dir.join("claude_desktop_config.json")).unwrap()
    );
    assert!(config(&h)["mcpServers"]["shellrunner"].is_object());
}

#[tokio::test]
async fn an_entry_that_is_out_of_date_is_replaced() {
    let mut h = Host::dirs();
    let dir = h.home().join("Claude desktop");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("claude_desktop_config.json"),
        json!({"mcpServers": {"shellrunner": {"command": "old"}}}).to_string(),
    )
    .unwrap();
    h.run();
    let mut c = h.connect().await;
    c.request("desktop.add", json!({})).await.unwrap();
    let entry = &config(&h)["mcpServers"]["shellrunner"];
    assert!(entry["command"]
        .as_str()
        .unwrap()
        .ends_with("shellrunner-agent.exe"));
}

#[tokio::test]
async fn the_desktop_app_reads_an_agent_and_the_agent_hears_who_wrote() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, tab) = workspace(&h, &mut c).await;
    type_line(&mut c, &tab, "claude").await;
    expect_text(&mut c, &tab, "FAKE CLAUDE READY").await;
    until(&mut c, "agent known", |s| {
        s["tabs"][&tab]["agent"] == "claude"
    })
    .await;
    let call = |id: u64, name: &str, args: Value| json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": args}});
    let answers = h.desktop(&[
        call(
            1,
            "send_message",
            json!({"to": tab, "message": "please look at the build"}),
        ),
        call(2, "read_agent_transcript", json!({"agent": tab})),
        call(3, "hand_over", json!({})),
        call(4, "list_agents", json!({})),
    ]);
    let said = |i: usize| {
        answers[i]["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .to_string()
    };
    assert!(said(1).contains("hello from the fake"), "{}", said(1));
    assert_eq!(answers[2]["result"]["isError"], true);
    assert!(
        said(3).contains("\"kind\": \"claude-desktop\""),
        "{}",
        said(3)
    );
    let heard = h.tool(&tab, "read_messages", json!({}));
    assert!(heard.contains("please look at the build"), "{heard}");
    assert!(heard.contains("Claude desktop app"), "{heard}");
    assert!(heard.contains("cannot receive messages"), "{heard}");
}
