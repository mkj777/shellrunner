mod common;

use common::*;
use serde_json::{json, Value};

fn desktop_dir(h: &Host) -> std::path::PathBuf {
    let dir = h.home().join("Claude desktop");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn entries(dir: &std::path::Path) -> Value {
    let text = std::fs::read_to_string(dir.join("claude_desktop_config.json")).unwrap_or_default();
    serde_json::from_str::<Value>(&text).unwrap_or_default()["mcpServers"].clone()
}

fn hello() -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}})
}

fn say(h: &Host, name: &str, args: Value) -> String {
    let reply = h.desktop(&[json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": name, "arguments": args}})]);
    reply[0]["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or("")
        .to_string()
}

#[tokio::test]
async fn the_desktop_app_is_connected_by_itself_and_stays_disconnected_until_connect() {
    let mut h = Host::dirs();
    let dir = desktop_dir(&h);
    std::fs::write(
        dir.join("claude_desktop_config.json"),
        json!({"mcpServers": {"other": {"command": "other-server"}}}).to_string(),
    )
    .unwrap();
    h.claude_account(".claude");
    h.run();
    let mut c = h.connect().await;
    let before = c.request("desktop.status", json!({})).await.unwrap();
    assert_eq!(
        (before["found"].clone(), before["state"].clone()),
        (json!(true), json!("off"))
    );
    assert!(entries(&dir).get("shellrunner").is_none());

    c.request("setup.consent", json!({"desktop": true}))
        .await
        .unwrap();
    assert!(
        eventually(30, || entries(&dir).get("shellrunner").is_some()).await,
        "{}",
        h.log()
    );
    assert_eq!(entries(&dir)["other"]["command"], "other-server");
    let waiting = c.request("desktop.status", json!({})).await.unwrap();
    assert_eq!(waiting["state"], "waiting");
    assert_eq!(waiting["confirmed"], true);

    h.desktop(&[hello()]);
    let connected = c.request("desktop.status", json!({})).await.unwrap();
    assert_eq!(connected["state"], "connected", "{}", h.log());

    let off = c.request("desktop.remove", json!({})).await.unwrap();
    assert_eq!(off["state"], "disconnected");
    assert!(entries(&dir).get("shellrunner").is_none());
    assert_eq!(entries(&dir)["other"]["command"], "other-server");

    h.reboot();
    h.run();
    let mut c = h.connect().await;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    assert!(entries(&dir).get("shellrunner").is_none());
    let still = c.request("desktop.status", json!({})).await.unwrap();
    assert_eq!(still["state"], "disconnected");

    c.request("setup.consent", json!({"desktop": true}))
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert!(entries(&dir).get("shellrunner").is_none());
    let after_setup = c.request("desktop.status", json!({})).await.unwrap();
    assert_eq!(after_setup["state"], "disconnected");

    let on = c.request("desktop.add", json!({})).await.unwrap();
    assert_eq!(on["state"], "waiting");
    assert!(entries(&dir).get("shellrunner").is_some());
}

#[tokio::test]
async fn an_entry_that_is_written_anew_is_not_connected_before_the_app_loads_it() {
    let mut h = Host::dirs();
    let dir = desktop_dir(&h);
    h.claude_account(".claude");
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"desktop": true}))
        .await
        .unwrap();
    assert!(eventually(30, || entries(&dir).get("shellrunner").is_some()).await);
    h.desktop(&[hello()]);
    let connected = c.request("desktop.status", json!({})).await.unwrap();
    assert_eq!(connected["state"], "connected");

    std::fs::write(
        dir.join("claude_desktop_config.json"),
        json!({"mcpServers": {}}).to_string(),
    )
    .unwrap();
    assert!(eventually(40, || entries(&dir).get("shellrunner").is_some()).await);
    let again = c.request("desktop.status", json!({})).await.unwrap();
    assert_eq!(again["state"], "waiting", "{again}");
}

#[tokio::test]
async fn a_broken_settings_file_is_left_alone_and_the_state_says_why() {
    let mut h = Host::dirs();
    let dir = desktop_dir(&h);
    std::fs::write(dir.join("claude_desktop_config.json"), "{ not json").unwrap();
    h.claude_account(".claude");
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"desktop": true}))
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let status = c.request("desktop.status", json!({})).await.unwrap();
    assert_eq!(status["state"], "failing");
    assert!(status["reason"]
        .as_str()
        .unwrap()
        .contains("not valid JSON"));
    assert_eq!(
        std::fs::read_to_string(dir.join("claude_desktop_config.json")).unwrap(),
        "{ not json"
    );
}

#[tokio::test]
async fn the_desktop_app_lists_approvals_only_after_the_consent_and_loses_the_right_on_disconnect()
{
    let mut h = Host::dirs();
    desktop_dir(&h);
    h.claude_account(".claude");
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let status = c.request("desktop.status", json!({})).await.unwrap();
    assert_eq!(status["confirmed"], false);
    let refused = say(&h, "approvals", json!({}));
    assert!(refused.contains("may not"), "{refused}");
    assert!(refused.contains("Settings, Agents"), "{refused}");
    let no_yes = say(&h, "approve", json!({"approvals": {"A1": "000000"}}));
    assert!(no_yes.contains("Only the user says yes"), "{no_yes}");

    c.request("desktop.allow", json!({})).await.unwrap();
    assert!(say(&h, "approvals", json!({})).contains("open"));

    c.request("desktop.remove", json!({})).await.unwrap();
    let after = say(&h, "approvals", json!({}));
    assert!(after.contains("may not"), "{after}");
    c.request("desktop.add", json!({})).await.unwrap();
    assert!(say(&h, "approvals", json!({})).contains("open"));
}

#[tokio::test]
async fn the_switch_of_earlier_versions_becomes_the_consent_and_is_told_once() {
    let mut h = Host::dirs();
    desktop_dir(&h);
    h.claude_account(".claude");
    let state = h.data().join("state-dev");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(
        state.join("settings.json"),
        json!({"consented": true, "chef": {"chat": true}}).to_string(),
    )
    .unwrap();
    h.run();
    let mut c = h.connect().await;
    let status = c.request("desktop.status", json!({})).await.unwrap();
    assert_eq!(status["confirmed"], true);
    assert_eq!(status["switchGone"], true);
    assert!(say(&h, "approvals", json!({})).contains("open"));
    let told = c.request("desktop.told", json!({})).await.unwrap();
    assert_eq!(told["switchGone"], false);
    assert_eq!(told["confirmed"], true);
}

#[tokio::test]
async fn setup_status_says_what_is_missing_and_names_the_desktop_consent() {
    let mut h = Host::dirs();
    desktop_dir(&h);
    let account = h.claude_account(".claude");
    h.run();
    let mut c = h.connect().await;
    let before = c.request("setup.status", json!({})).await.unwrap();
    assert!(before["changes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l.as_str().unwrap().contains("Claude desktop app")));
    assert!(before["changes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l.as_str().unwrap().contains("Allow the shellrunner tools")));
    assert_eq!(before["missing"], json!([]));

    c.request("setup.consent", json!({"desktop": true}))
        .await
        .unwrap();
    let done = until_setup(&mut c, |s| s["missing"] == json!([])).await;
    assert_eq!(done["consented"], true);
    assert_eq!(done["allowTools"], true);
    std::fs::write(account.join("settings.json"), "{}").unwrap();
    let broken = c.request("setup.status", json!({})).await.unwrap();
    assert_eq!(broken["missing"], json!([".claude"]));
}

async fn until_setup(c: &mut shellrunner_lib::proto::Client, ok: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..100 {
        let s = c.request("setup.status", json!({})).await.unwrap();
        if ok(&s) {
            return s;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    panic!("setup did not finish");
}
