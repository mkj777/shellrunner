#![cfg(windows)]

use crate::common::*;
use serde_json::{json, Value};

fn account_limits(h: &Host, tab: &str) -> (String, Value) {
    let text = h.tool(tab, "account_limits", json!({}));
    let parsed = serde_json::from_str(&text).unwrap_or_default();
    (text, parsed)
}

#[tokio::test]
async fn agents_read_the_limits_of_every_account_without_any_secret() {
    let mut h = Host::dirs().env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage");
    let dir = h.claude_account(".claude");
    h.claude_account(".claude2");
    h.fake_claude();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    std::fs::write(
        dir.join("shellrunner-limits.json"),
        json!({"at": now, "rate_limits": {
            "five_hour": {"used_percentage": 100, "resets_at": now + 3600},
            "seven_day": {"used_percentage": 20, "resets_at": now + 86_400}}})
        .to_string(),
    )
    .unwrap();
    h.run();
    let mut c = h.connect().await;
    until(&mut c, "the limits", |s| {
        s["usage"][".claude"]["fiveHour"]["utilization"] == 100.0
    })
    .await;

    let (_, tab) = workspace(&h, &mut c).await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    type_line(&mut c, &tab, "claude").await;
    expect_text(&mut c, &tab, "FAKE CLAUDE READY").await;
    let (text, all) = account_limits(&h, &tab);
    let first = all["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["account"] == "Claude 1")
        .expect(&text);
    assert_eq!(first["five_hour"]["used_percent"], 100.0);
    assert!(first["five_hour"]["resets_in_seconds"].as_u64().unwrap() <= 3600);
    assert_eq!(first["seven_day"]["used_percent"], 20.0);
    assert!(first["full_until"].is_number());
    assert!(first["weekly_forecast"]["text"].is_string());
    assert_eq!(first["may_take_over"], true);
    assert_eq!(first["main_account"], false);
    let second = all["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["account"] == "Claude 2")
        .expect(&text);
    assert!(second["five_hour"].is_null());
    assert!(second["full_until"].is_null());
    for secret in ["test", "token", "credential", "claudeAiOauth"] {
        assert!(
            !text.to_lowercase().contains(&secret.to_lowercase()),
            "{secret} in {text}"
        );
    }
}

fn write_usage(h: &Host, account: &str, five_hour: u64, weekly: u64) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    std::fs::write(
        h.home().join(account).join("shellrunner-limits.json"),
        json!({"at": now, "rate_limits": {
            "five_hour": {"used_percentage": five_hour, "resets_at": now + 6000},
            "seven_day": {"used_percentage": weekly, "resets_at": now + 90_000}}})
        .to_string(),
    )
    .unwrap();
}

#[tokio::test]
async fn agents_get_the_limits_at_the_start_and_again_only_when_they_change_much() {
    let mut h = Host::dirs().env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage");
    h.claude_account(".claude");
    h.claude_account(".claude2");
    h.fake_claude();
    write_usage(&h, ".claude", 20, 10);
    write_usage(&h, ".claude2", 30, 20);
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    c.request("settings.set", json!({"mainAccount": ".claude"}))
        .await
        .unwrap();
    until(&mut c, "the limits", |s| {
        s["usage"][".claude2"]["fiveHour"]["utilization"] == 30.0
    })
    .await;
    let (_, tab) = workspace(&h, &mut c).await;
    type_line(&mut c, &tab, "claude").await;
    expect_text(&mut c, &tab, "FAKE CLAUDE READY").await;

    let start = std::fs::read_to_string(h.context_log_path()).unwrap_or_default();
    let line = start
        .lines()
        .find(|l| l.contains("Usage limits"))
        .unwrap_or_else(|| panic!("no limits at the start: {start:?}"))
        .to_string();
    assert!(line.contains("Claude 1* 5h 20%"), "{line}");
    assert!(line.contains("Claude 2 5h 30%"), "{line}");
    assert!(line.contains("* = main"), "{line}");
    eprintln!(
        "LIMITS LINE ({} chars, about {} tokens): {line}",
        line.len(),
        line.len() / 4
    );
    assert!(
        line.len() < 330,
        "two accounts must stay short: {} chars",
        line.len()
    );

    type_line(&mut c, &tab, "hello").await;
    expect_text(&mut c, &tab, "GOT: hello").await;
    type_line(&mut c, &tab, "again").await;
    expect_text(&mut c, &tab, "GOT: again").await;
    assert!(
        !h.prompt_context().contains("Usage limits"),
        "no new line while nothing changed much: {}",
        h.prompt_context()
    );

    c.request(
        "account.set",
        json!({"account": ".claude", "name": "Work (reviews)"}),
    )
    .await
    .unwrap();
    let agents: Value = serde_json::from_str(&h.tool(&tab, "list_agents", json!({}))).unwrap();
    let (text, all) = account_limits(&h, &tab);
    let renamed = all["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["account"] == "Work (reviews)")
        .expect(&text);
    assert_eq!(agents["you"]["account"], renamed["account"]);
    assert_eq!(renamed["main_account"], true);
    type_line(&mut c, &tab, "renamed").await;
    expect_text(&mut c, &tab, "GOT: renamed").await;
    assert!(h.prompt_context().contains("Work (reviews)* 5h 20%"));

    write_usage(&h, ".claude2", 100, 20);
    until(&mut c, "the full account", |s| {
        s["usage"][".claude2"]["fiveHour"]["utilization"] == 100.0
    })
    .await;
    type_line(&mut c, &tab, "third").await;
    expect_text(&mut c, &tab, "GOT: third").await;
    let after = h.prompt_context();
    assert!(after.contains("Claude 2 5h FULL"), "{after}");
    type_line(&mut c, &tab, "fourth").await;
    expect_text(&mut c, &tab, "GOT: fourth").await;
    assert_eq!(
        h.prompt_context().matches("Usage limits").count(),
        2,
        "told once for the rename and once for the limit change"
    );
}

#[tokio::test]
async fn the_claude_desktop_app_gets_the_limits_as_sentences() {
    let mut h = Host::dirs().env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage");
    h.claude_account(".claude");
    h.claude_account(".claude2");
    write_usage(&h, ".claude", 62, 40);
    write_usage(&h, ".claude2", 100, 71);
    h.run();
    let mut c = h.connect().await;
    c.request("settings.set", json!({"mainAccount": ".claude"}))
        .await
        .unwrap();
    until(&mut c, "the limits", |s| {
        s["usage"][".claude2"]["fiveHour"]["utilization"] == 100.0
    })
    .await;
    let answers = h.desktop(&[json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "account_limits", "arguments": {}}})]);
    let said = answers[0]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        said.contains("Claude 1 (main account): 5-hour 62 percent used, resets in 1 hour"),
        "{said}"
    );
    assert!(said.contains("Claude 2: 5-hour limit reached"), "{said}");
    assert!(!said.contains('{'), "no JSON for the voice chat: {said}");
}
