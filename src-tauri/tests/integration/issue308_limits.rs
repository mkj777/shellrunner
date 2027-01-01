#![cfg(windows)]

use crate::common::*;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::process::Stdio;
use std::time::Duration;

/// Limits as Anthropic and OpenAI name them.
const USED: &str = r#"{"five_hour": {"utilization": 21, "resets_at": "2099-01-01T00:00:00Z"},
    "rate_limit": {"primary_window":
        {"used_percent": 22, "limit_window_seconds": 18000, "reset_after_seconds": 600}}}"#;

/// A stand-in for the limit endpoint whose answer is named by the token.
fn moody_server() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/usage", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]).into_owned();
            let (status, body) = match request {
                r if r.contains("Bearer busy") => ("429 Too Many Requests", "{}"),
                r if r.contains("Bearer refused") => ("401 Unauthorized", "{}"),
                r if r.contains("Bearer broken") => ("500 Internal Server Error", "{}"),
                r if r.contains("Bearer renewed") => ("200 OK", USED),
                _ => ("200 OK", "<html>"),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nRetry-After: 0\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    url
}

fn login(h: &Host, folder: &str, token: &str) {
    let file = h.claude_account(folder).join(".credentials.json");
    let oauth = json!({"accessToken": token, "expiresAt": 9_999_999_999_999_u64});
    std::fs::write(file, json!({ "claudeAiOauth": oauth }).to_string()).unwrap();
}

/// Tells the limits of an answer as the plugin in a session of Claude Code does.
fn answered(h: &Host, folder: &str, used: f64) {
    let said =
        json!([{"kind": "five_hour", "percentUsed": used, "resetsAt": "2099-01-01T00:00:00Z"}]);
    let mut child = h
        .command_line("agent")
        .arg("claude-limits")
        .env("CLAUDE_CONFIG_DIR", h.home().join(folder))
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let said = said.to_string();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(said.as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success());
}

#[tokio::test]
async fn no_failure_is_shown_and_answers_bring_the_values_anyway() {
    let mut h = Host::dirs().env("SHELLRUNNER_USAGE_URL", &moody_server());
    let tokens = ["busy", "refused", "broken", "garbled"];
    let folders = [".claude", ".claude2", ".claude3", ".claude4"];
    for (folder, token) in folders.iter().zip(tokens) {
        login(&h, folder, token);
    }
    h.run();
    let mut c = h.connect().await;
    until(&mut c, "the refused login", |s| {
        s["usage"][".claude2"]["expired"] == true
    })
    .await;
    assert!(
        eventually(|| h.log().matches("were not fetched").count() == folders.len()).await,
        "the log says why: {}",
        h.log()
    );
    let usage = state(&mut c).await["usage"].clone();
    for folder in folders {
        let shown = usage[folder].as_object().unwrap();
        assert!(!shown.contains_key("error"), "{usage}");
        assert!(shown.values().all(|v| !v.is_string()), "{usage}");
        assert_eq!(usage[folder]["expired"], folder == ".claude2");
    }

    answered(&h, ".claude", 37.0);
    answered(&h, ".claude2", 12.0);
    let shown = |s: &Value, folder: &str| s["usage"][folder]["fiveHour"]["utilization"].clone();
    let s = until(&mut c, "the values of the answers", |s| {
        shown(s, ".claude") == 37.0 && shown(s, ".claude2") == 12.0
    })
    .await;
    assert!(s["usage"][".claude3"]["fiveHour"].is_null());
}

#[tokio::test]
async fn an_expired_login_of_an_idle_account_is_renewed_by_its_cli() {
    let url = moody_server();
    let mut h = Host::dirs()
        .env("SHELLRUNNER_USAGE_URL", &url)
        .env("SHELLRUNNER_CODEX_USAGE_URL", &url)
        .env("SHELLRUNNER_LIMITS_EVERY", "3");
    let oauth = |folder: &str, oauth: Value| {
        let file = h.claude_account(folder).join(".credentials.json");
        std::fs::write(file, json!({ "claudeAiOauth": oauth }).to_string()).unwrap();
    };
    let old = json!({"accessToken": "old", "refreshToken": "r", "expiresAt": 1000});
    oauth(".claude2", old.clone());
    oauth(".claude3", old);
    oauth(".claude4", json!({"accessToken": "old", "expiresAt": 1000}));
    let codex = |token: &str| json!({"tokens": {"access_token": token, "refresh_token": "r"}});
    let auth = h.codex_account(".codex").join("auth.json");
    std::fs::write(auth, codex("refused").to_string()).unwrap();

    let place = h.home().join("renew");
    std::fs::create_dir_all(&place).unwrap();
    let new =
        json!({"claudeAiOauth": {"accessToken": "renewed", "expiresAt": 9_999_999_999_999_u64}});
    std::fs::write(place.join("claude.json"), new.to_string()).unwrap();
    std::fs::write(place.join("codex.json"), codex("renewed").to_string()).unwrap();
    let cli = place.join("cli.cmd");
    std::fs::write(
        &cli,
        "@echo %*>>\"%CLAUDE_CONFIG_DIR%%CODEX_HOME%\\calls.txt\"\r\n\
         @if \"%~1\"==\"auth\" goto claude\r\n\
         @copy /y \"%~dp0codex.json\" \"%CODEX_HOME%\\auth.json\" >nul\r\n\
         @echo {\"id\":2,\"result\":{}}\r\n\
         @findstr marker >nul\r\n\
         @exit /b 0\r\n\
         :claude\r\n\
         @if \"%CLAUDE_CONFIG_DIR:~-1%\"==\"3\" exit /b 1\r\n\
         @copy /y \"%~dp0claude.json\" \"%CLAUDE_CONFIG_DIR%\\.credentials.json\" >nul\r\n",
    )
    .unwrap();
    h.set_env("SHELLRUNNER_RENEW", &cli.to_string_lossy());
    h.run();
    let mut c = h.connect().await;
    until(&mut c, "the expired logins", |s| {
        [".claude2", ".claude3", ".claude4", ".codex"]
            .iter()
            .all(|id| s["usage"][id]["expired"] == true)
    })
    .await;
    let calls = |id: &str| std::fs::read_to_string(h.home().join(id).join("calls.txt"));
    assert!(calls(".claude2").is_err(), "not without consent");

    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let s = until(&mut c, "the limits after the renewal", |s| {
        s["usage"][".claude2"]["fiveHour"]["utilization"] == 21.0
            && s["usage"][".codex"]["fiveHour"]["utilization"] == 22.0
    })
    .await;
    assert_eq!(s["usage"][".claude2"]["expired"], false);
    assert_eq!(s["usage"][".codex"]["expired"], false);
    assert!(eventually(|| h.log().contains("the login of .claude3 was not renewed")).await);
    let_pass(Duration::from_secs(7)).await;
    for (id, asked) in [
        (".claude2", "auth status"),
        (".claude3", "auth status"),
        (".codex", "app-server"),
    ] {
        assert_eq!(calls(id).unwrap().trim(), asked, "{id} once");
    }
    assert!(calls(".claude4").is_err(), "nothing to renew");
    assert_eq!(state(&mut c).await["usage"][".claude3"]["expired"], true);
}

#[tokio::test]
async fn the_users_status_line_of_antigravity_shows_what_it_did() {
    let mut h = Host::dirs();
    let own = h.home().join("my line.cmd");
    std::fs::write(&own, "@findstr marker\r\n").unwrap();
    let file = h.antigravity_account(json!({}));
    h.set_env("SHELLRUNNER_ANTIGRAVITY_USAGE", &file.to_string_lossy());
    let command = format!("\"{}\"", own.display());
    let settings = json!({"statusLine": {"type": "command", "command": command}});
    let folder = h.home().join(".gemini").join("antigravity-cli");
    std::fs::write(folder.join("settings.json"), settings.to_string()).unwrap();
    h.fake_agents(&["antigravity"]);
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, tab) = workspace(&h, &mut c).await;
    type_line(&mut c, &tab, "agy").await;
    let started = h.data().join("state-dev").join("start");
    let file = started.join(format!("{tab}.trust.json"));
    assert!(eventually(|| file.is_file()).await, "{}", file.display());
    let given: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let line = given["statusLine"]["command"].as_str().unwrap();
    let (_, encoded) = line.split_once("antigravity-limits ").unwrap();

    let told = json!({"product": "antigravity", "note": "marker", "quota": {"gemini-5h":
        {"remaining_fraction": 0.25, "reset_time": "2099-01-01T00:00:00Z"}}})
    .to_string();
    let printed = h.helper(&["antigravity-limits", encoded], &tab, &format!("{told}\n"));
    assert_eq!(printed.trim(), told);
    let kept = h.data().join("bus-dev").join("antigravity-usage");
    let kept = std::fs::read_to_string(kept.join(format!("{tab}.json"))).unwrap();
    assert!(kept.contains("75.0") && !kept.contains("marker"), "{kept}");
}
