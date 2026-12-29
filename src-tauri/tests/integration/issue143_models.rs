#![cfg(windows)]

use crate::common::tasks::idle;
use crate::common::*;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::Path;

/// Serves the state of the overview in `file`, as it is at each request, and keeps what was asked.
fn server(file: std::path::PathBuf, log: std::path::PathBuf) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/catalog.json", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut request = [0; 4096];
            let n = stream.read(&mut request).unwrap_or(0);
            let _ = std::fs::write(&log, &request[..n]);
            let body = std::fs::read_to_string(&file).unwrap_or_default();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all((head + &body).as_bytes());
        }
    });
    url
}

fn shipped() -> Value {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../models/catalog.json");
    serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
}

fn row<'a>(view: &'a Value, id: &str) -> &'a Value {
    let tasks = view["tasks"].as_array().unwrap();
    tasks.iter().find(|t| t["id"] == id).unwrap()
}

#[tokio::test]
async fn the_overview_follows_the_repository_and_the_accounts_and_keeps_what_the_user_chose() {
    let mut h = Host::dirs().env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage");
    h.only_own_programs();
    h.claude_account(".claude");
    h.fake_claude();
    h.fake_agents(&["codex"]);
    let codex = h.codex_account(".codex");
    let models = json!({"models": [{"slug": "gpt-6-luna", "visibility": "list",
        "supported_reasoning_levels": [{"effort": "low"}, {"effort": "high"}]}]});
    std::fs::write(codex.join("models_cache.json"), models.to_string()).unwrap();

    let (file, log) = (h.home().join("catalog.json"), h.home().join("asked.txt"));
    let mut newer = shipped();
    let today = newer["updated"].clone();
    newer["tasks"][0]["why"] = json!("From the repository.");
    std::fs::write(&file, newer.to_string()).unwrap();
    let url = server(file.clone(), log.clone());
    let mut h = h.env("SHELLRUNNER_MODELS_URL", &url);
    h.run();
    let mut c = h.connect().await;
    let id = newer["tasks"][0]["id"].as_str().unwrap().to_string();

    let mut view = Value::Null;
    let end = std::time::Instant::now() + PATIENCE;
    while std::time::Instant::now() < end {
        view = c.request("models.get", json!({})).await.unwrap();
        if row(&view, &id)["why"] == "From the repository." {
            break;
        }
        pause().await;
    }
    assert_eq!(
        row(&view, &id)["why"],
        "From the repository.",
        "{}",
        h.log()
    );
    assert!(view["checked"].is_f64() && view["error"].is_null());
    let asked = std::fs::read_to_string(&log).unwrap().to_lowercase();
    assert!(
        asked.starts_with("get /catalog.json http")
            && asked.contains("user-agent: shellrunner\r\n")
    );
    assert!(
        !asked.contains("claude") && !asked.contains("codex"),
        "{asked}"
    );
    let search = row(&view, "search");
    assert_eq!(search["picks"][1]["accounts"].as_array().unwrap().len(), 1);
    assert_eq!(
        row(&view, "web-design")["picks"][0]["blocked"],
        "Needs ChatGPT Plus"
    );

    c.request(
        "models.own",
        json!({"task": id, "model": "sonnet-5-6", "effort": "high", "note": "Mine."}),
    )
    .await
    .unwrap();
    let unknown = json!({"task": id, "model": "sonnet-5-6", "effort": "ultra"});
    assert!(c.request("models.own", unknown).await.is_err());

    // Something that is no valid state changes nothing and is told.
    newer["tasks"][0]["short"] = json!("features\nand more");
    std::fs::write(&file, newer.to_string()).unwrap();
    c.request("models.refresh", json!({})).await.unwrap();
    let end = std::time::Instant::now() + PATIENCE;
    while std::time::Instant::now() < end {
        view = c.request("models.get", json!({})).await.unwrap();
        if view["error"].is_string() {
            break;
        }
        pause().await;
    }
    assert!(
        view["error"].as_str().unwrap().contains("refused"),
        "{view}"
    );

    h.reboot();
    h.run();
    let mut c = h.connect().await;
    let view = c.request("models.get", json!({})).await.unwrap();
    assert_eq!(view["updated"], today);
    let build = row(&view, &id);
    assert_eq!(
        build["why"], "From the repository.",
        "the last valid state stays"
    );
    assert_eq!(build["picks"][0]["model"], "sonnet-5-6");
    assert_eq!(build["picks"][0]["own"], true);
    let brief = c.request("models.brief", json!({})).await.unwrap();
    let brief = brief.as_str().unwrap();
    assert!(brief.contains("sonnet high: features"), "{brief}");
    c.request("models.own", json!({"task": id, "remove": true}))
        .await
        .unwrap();
    let view = c.request("models.get", json!({})).await.unwrap();
    assert_eq!(row(&view, &id)["picks"][0]["own"], false);
    println!("{} characters: {brief}", brief.len());
}

#[tokio::test]
async fn a_codex_plan_change_is_used_on_both_computers_without_refreshing_the_cli_cache() {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let response = Host::dirs();
    let file = response.home().join("usage.json");
    let set_plan = |plan: &str| {
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
        let usage = json!({"plan_type": plan, "rate_limit": {"primary_window": {
            "used_percent": 0, "reset_at": now
        }}});
        std::fs::write(&file, usage.to_string()).unwrap();
    };
    set_plan("go");
    let url = server(file.clone(), response.home().join("asked.txt"));
    let n = AtomicUsize::new(0);
    let hosts = computers(2, |h| {
        let first = n.fetch_add(1, Ordering::Relaxed) == 0;
        h.only_own_programs();
        h.claude_account(".claude");
        h.fake_claude();
        h.fake_agents(&["codex"]);
        h.set_env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:9/usage");
        h.set_env("SHELLRUNNER_LIMITS_EVERY", if first { "3" } else { "300" });
        h.set_env(
            "SHELLRUNNER_CODEX_USAGE_URL",
            if first {
                &url
            } else {
                "http://127.0.0.1:9/usage"
            },
        );
        let home = h.codex_account(".codex");
        std::fs::write(
            home.join("config.toml"),
            "[mcp_servers.shellrunner]\ncommand = 'sample'\n",
        )
        .unwrap();
        let claims = json!({"https://api.openai.com/auth": {"chatgpt_user_id": "sample-user"}});
        let claims = URL_SAFE_NO_PAD.encode(claims.to_string());
        let auth = json!({"tokens": {
            "access_token": "sample-token", "account_id": "sample-account", "id_token": format!("sample.{claims}.sample")
        }});
        std::fs::write(home.join("auth.json"), auth.to_string()).unwrap();
        let cache = json!({"fetched_at": "2025-01-01T00:00:00Z", "models": [
            {"slug": "gpt-6-luna", "visibility": "list", "supported_reasoning_levels": [{"effort": "medium"}]}
        ]});
        std::fs::write(home.join("models_cache.json"), cache.to_string()).unwrap();
    });
    let (a, b) = (&hosts[0], &hosts[1]);
    let (mut ca, mut cb) = (a.connect().await, b.connect().await);
    join(&mut cb, &mut ca).await;
    cb.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, by) = workspace(b, &mut cb).await;
    type_line(&mut cb, &by, "claude").await;
    expect_text(&mut cb, &by, "FAKE CLAUDE READY").await;
    idle(&mut cb, &by).await;

    let start = || {
        b.tool(
            &by,
            "start_agent",
            json!({
                "task": "Translate the menu", "folder": b.work(), "provider": "codex",
            "model": "gpt-6.3-astra", "effort": "max"
            }),
        )
    };
    for (plan, blocked) in [("go", true), ("plus", false), ("go", true)] {
        set_plan(plan);
        for client in [&mut ca, &mut cb] {
            until(client, plan, |s| s["usage"][".codex"]["plan"] == plan).await;
            let view = client.request("models.get", json!({})).await.unwrap();
            let pick = &row(&view, "web-design")["picks"][0];
            assert_eq!(pick["blocked"].is_string(), blocked, "{pick}");
            let guide = client
                .request("models.tell", json!({"about": "web-design"}))
                .await
                .unwrap();
            assert_eq!(
                guide.as_str().unwrap().contains("Needs ChatGPT Plus"),
                blocked,
                "{guide}"
            );
        }
        let said = start();
        if blocked {
            assert!(
                said.contains("Needs ChatGPT Plus"),
                "{plan}: {said}\nAccounts: {}\n{}",
                state(&mut cb).await["accounts"],
                b.log()
            );
        } else {
            // Write the Plus cache after the upgrade, so the downgrade has to invalidate it in turn.
            let usage = std::fs::read_to_string(b.data().join("state-dev/usage.json")).unwrap();
            let usage: Value = serde_json::from_str(&usage).unwrap();
            let fetched_at = &usage[".codex"]["fiveHour"]["resetsAt"];
            assert!(fetched_at.is_string());
            let cache = json!({"fetched_at": fetched_at, "models": [
                {"slug": "gpt-6.3-astra", "visibility": "list", "supported_reasoning_levels": [{"effort": "max"}]}
            ]});
            std::fs::write(b.home().join(".codex/models_cache.json"), cache.to_string()).unwrap();
            let result: Value = serde_json::from_str(&said).unwrap_or_else(|_| panic!("{said}"));
            assert!(result["id"].is_string(), "{result}");
        }
    }
}
