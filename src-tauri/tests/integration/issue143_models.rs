#![cfg(windows)]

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
