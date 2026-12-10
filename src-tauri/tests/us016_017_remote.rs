#![cfg(windows)]

mod common;

use common::*;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::time::Duration;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

struct Phone {
    ws: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    next: u64,
    output: Vec<u8>,
}

impl Phone {
    async fn open(address: &str) -> Phone {
        let (ws, _) = tokio_tungstenite::connect_async(format!("ws://{address}/"))
            .await
            .unwrap();
        Phone {
            ws,
            next: 0,
            output: Vec::new(),
        }
    }

    /// The answer to a request, or `None` once the connection is gone.
    async fn try_request(&mut self, method: &str, params: Value) -> Option<Value> {
        self.next += 1;
        let msg = json!({"id": self.next, "method": method, "params": params});
        self.ws.send(Message::text(msg.to_string())).await.ok()?;
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(10), self.ws.next())
                .await
                .ok()??
                .ok()?;
            match frame {
                Message::Text(t) => {
                    let v: Value = serde_json::from_str(t.as_str()).unwrap();
                    if v["id"] == self.next {
                        return Some(v);
                    }
                }
                Message::Binary(b) => self.output.extend_from_slice(&b),
                Message::Close(_) => return None,
                _ => {}
            }
        }
    }

    /// The next chat the computer sends by itself that holds the text.
    async fn pushed_chat(&mut self, text: &str) -> Option<Value> {
        let end = std::time::Instant::now() + Duration::from_secs(15);
        while std::time::Instant::now() < end {
            let frame = tokio::time::timeout(Duration::from_secs(15), self.ws.next())
                .await
                .ok()??
                .ok()?;
            if let Message::Text(t) = frame {
                let v: Value = serde_json::from_str(t.as_str()).unwrap();
                if v["event"] == "chat" && v["data"]["items"].to_string().contains(text) {
                    return Some(v["data"].clone());
                }
            }
        }
        None
    }

    async fn request(&mut self, method: &str, params: Value) -> Value {
        let v = self.try_request(method, params).await.expect("connected");
        assert!(v.get("error").is_none(), "{method}: {v}");
        v["ok"].clone()
    }

    async fn error(&mut self, method: &str, params: Value) -> String {
        let v = self.try_request(method, params).await.expect("connected");
        v["error"].as_str().unwrap_or_default().to_string()
    }
}

fn remote_host() -> Host {
    let mut h = Host::dirs().env("SHELLRUNNER_REMOTE_BIND", "127.0.0.1");
    h.claude_account(".claude");
    h.run();
    h
}

/// Switches remote access on and returns the address and a fresh code.
async fn pairing(c: &mut shellrunner_lib::proto::Client) -> (String, String) {
    c.request("remote.enable", json!({"on": true}))
        .await
        .unwrap();
    let p = c.request("remote.pair", json!({})).await.unwrap();
    assert!(p["qr"].as_str().unwrap().contains("<svg"));
    assert!(p["url"]
        .as_str()
        .unwrap()
        .starts_with("shellrunner://pair?"));
    (
        p["address"].as_str().unwrap().to_string(),
        p["code"].as_str().unwrap().to_string(),
    )
}

async fn paired(address: &str, code: &str) -> (Phone, String) {
    let mut p = Phone::open(address).await;
    let hello = p
        .request(
            "hello",
            json!({"protocol": 1, "code": code, "name": "iPhone"}),
        )
        .await;
    (p, hello["token"].as_str().unwrap().to_string())
}

#[tokio::test]
async fn remote_access_is_off_until_switched_on() {
    let h = remote_host();
    let mut c = h.connect().await;
    let s = state(&mut c).await;
    assert_eq!(s["remote"]["enabled"], false);
    assert!(s["remote"]["address"].is_null());
    assert!(c.request("remote.pair", json!({})).await.is_err());
}

#[tokio::test]
async fn pairing_works_once_and_every_request_needs_the_token() {
    let h = remote_host();
    let mut c = h.connect().await;
    let (address, code) = pairing(&mut c).await;

    let mut stranger = Phone::open(&address).await;
    assert!(stranger
        .try_request("state", json!({}))
        .await
        .is_none_or(|v| v.get("ok").is_none()));

    let (mut phone, token) = paired(&address, &code).await;
    phone.request("state", json!({})).await;

    let mut again = Phone::open(&address).await;
    assert!(again
        .error("hello", json!({"protocol": 1, "code": code}))
        .await
        .contains("code"));

    let mut back = Phone::open(&address).await;
    back.request("hello", json!({"protocol": 1, "token": token}))
        .await;
    let mut wrong = Phone::open(&address).await;
    assert!(!wrong
        .error("hello", json!({"protocol": 1, "token": "nope"}))
        .await
        .is_empty());
    let devices = c.request("remote.devices", json!({})).await.unwrap();
    assert_eq!(devices[0]["name"], "iPhone");
    assert!(devices[0]["lastUsed"].as_f64().unwrap() > 0.0);
    let stored = std::fs::read_to_string(h.data().join("state-dev/devices.json")).unwrap();
    assert!(!stored.contains(&token), "only a hash is kept");
}

#[tokio::test]
async fn web_pages_are_rejected() {
    let h = remote_host();
    let mut c = h.connect().await;
    let (address, _) = pairing(&mut c).await;
    let mut req = format!("ws://{address}/").into_client_request().unwrap();
    req.headers_mut()
        .insert("Origin", "https://evil.example".parse().unwrap());
    assert!(tokio_tungstenite::connect_async(req).await.is_err());
}

#[tokio::test]
async fn removing_a_device_cuts_it_off_at_once() {
    let h = remote_host();
    let mut c = h.connect().await;
    let (address, code) = pairing(&mut c).await;
    let (mut phone, token) = paired(&address, &code).await;
    let devices = c.request("remote.devices", json!({})).await.unwrap();
    c.request("remote.revoke", json!({"device": devices[0]["id"]}))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(phone.try_request("state", json!({})).await.is_none());
    let mut back = Phone::open(&address).await;
    assert!(!back
        .error("hello", json!({"protocol": 1, "token": token}))
        .await
        .is_empty());
}

#[tokio::test]
async fn a_phone_works_with_terminals_but_never_resizes_them() {
    let h = remote_host();
    let (address, code) = {
        let mut c = h.connect().await;
        pairing(&mut c).await
    };
    let (mut phone, _) = paired(&address, &code).await;

    let made = phone
        .request("workspace.create", json!({"cwd": h.work()}))
        .await;
    let tab = made["tab"].as_str().unwrap().to_string();
    tokio::time::sleep(Duration::from_secs(3)).await;
    phone
        .request(
            "term.send",
            json!({"tab": tab, "text": "'from-the-' + 'phone'"}),
        )
        .await;
    let end = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        let t = phone.request("term.text", json!({"tab": tab})).await;
        if t["text"].as_str().unwrap().contains("from-the-phone") {
            break;
        }
        assert!(std::time::Instant::now() < end);
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    phone.request("term.attach", json!({"tab": tab})).await;
    phone.request("state", json!({})).await;
    assert!(String::from_utf8_lossy(&phone.output).contains("from-the-phone"));
    assert!(!phone
        .error("term.resize", json!({"tab": tab, "cols": 40, "rows": 20}))
        .await
        .is_empty());
    for forbidden in [
        "setup.consent",
        "remote.pair",
        "host.shutdown",
        "account.add",
    ] {
        assert!(
            !phone.error(forbidden, json!({})).await.is_empty(),
            "{forbidden}"
        );
    }

    let mut c = h.connect().await;
    assert!(
        !state(&mut c).await["tabs"][&tab].is_null(),
        "shown right away"
    );
    phone.request("tab.close", json!({"tab": tab})).await;
    until(&mut c, "closed", |s| s["tabs"][&tab].is_null()).await;
}

#[tokio::test]
async fn an_old_app_gets_a_clear_message() {
    let h = remote_host();
    let mut c = h.connect().await;
    let (address, code) = pairing(&mut c).await;
    let mut p = Phone::open(&address).await;
    let e = p.error("hello", json!({"protocol": 0, "code": code})).await;
    assert!(e.contains("update"), "{e}");
}

#[tokio::test]
async fn a_phone_gets_the_conversation_and_the_questions_on_screen() {
    let h = remote_host();
    h.fake_claude();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    let (_, tab) = workspace(&h, &mut c).await;
    type_line(&mut c, &tab, "claude").await;
    expect_text(&mut c, &tab, "FAKE CLAUDE READY").await;
    until(&mut c, "agent", |s| s["tabs"][&tab]["agent"] == "claude").await;
    let (address, code) = pairing(&mut c).await;
    let (mut phone, _) = paired(&address, &code).await;
    let chat = phone.request("chat.get", json!({"tab": tab})).await;
    assert_eq!(chat["items"][0]["role"], "user");
    assert_eq!(chat["items"][0]["text"], "hello from the fake");
    assert!(chat["question"].is_null());

    let transcript = std::fs::read_dir(h.home().join(".claude/projects"))
        .unwrap()
        .flatten()
        .flat_map(|dir| std::fs::read_dir(dir.path()).unwrap().flatten())
        .next()
        .unwrap()
        .path();
    let line = json!({"type": "assistant",
        "message": {"content": [{"type": "text", "text": "a newer answer"}]}});
    let old = std::fs::read_to_string(&transcript).unwrap();
    std::fs::write(&transcript, format!("{old}{line}\n")).unwrap();
    let pushed = phone.pushed_chat("a newer answer").await.expect("pushed");
    assert_eq!(pushed["tab"], tab.as_str());

    type_line(&mut c, &tab, "/exit").await;
    expect_text(&mut c, &tab, "FAKE CLAUDE BYE").await;
    type_line(
        &mut c,
        &tab,
        "cls; 'Do you want to proceed?'; \"$([char]0x276F) 1. Yes\"; '  2. No'",
    )
    .await;
    let end = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        let chat = phone.request("chat.get", json!({"tab": tab})).await;
        if chat["question"]["text"] == "Do you want to proceed?" {
            assert_eq!(chat["question"]["choices"][1]["label"], "No");
            break;
        }
        assert!(std::time::Instant::now() < end, "{chat}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[tokio::test]
async fn a_phone_reads_a_plain_shell_as_text_and_gets_new_output() {
    let h = remote_host();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    let (address, code) = pairing(&mut c).await;
    let (mut phone, _) = paired(&address, &code).await;
    let chat = phone.request("chat.get", json!({"tab": tab})).await;
    assert_eq!(chat["items"][0]["role"], "output");
    type_line(&mut c, &tab, "'made ' + (6 * 7)").await;
    assert!(phone.pushed_chat("made 42").await.is_some(), "pushed");
}
