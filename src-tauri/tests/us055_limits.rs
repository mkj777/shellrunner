#![cfg(windows)]

mod common;

use common::*;
use serde_json::{json, Value};

fn account_limits(h: &Host) -> (String, Value) {
    let answers = h.desktop(&[json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "account_limits", "arguments": {}}})]);
    let text = answers[0]["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or("{}")
        .to_string();
    let parsed = serde_json::from_str(&text).unwrap_or_default();
    (text, parsed)
}

#[tokio::test]
async fn agents_read_the_limits_of_every_account_without_any_secret() {
    let mut h = Host::dirs().env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage");
    let dir = h.claude_account(".claude");
    h.claude_account(".claude2");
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

    let (text, all) = account_limits(&h);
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
