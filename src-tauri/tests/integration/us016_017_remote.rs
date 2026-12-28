#![cfg(windows)]

use crate::common;
use crate::common::*;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use shellrunner_lib::identity;
use shellrunner_lib::proto::VERSION;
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
            let frame = tokio::time::timeout(common::PATIENCE, self.ws.next())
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
        let end = std::time::Instant::now() + common::PATIENCE;
        while std::time::Instant::now() < end {
            let frame = tokio::time::timeout(common::PATIENCE, self.ws.next())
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

#[tokio::test]
async fn the_computer_says_whether_tailscale_is_ready_before_anything_connects() {
    for (set, expected) in [("", "ready"), ("off", "off"), ("missing", "missing")] {
        let mut h = Host::dirs()
            .env("SHELLRUNNER_REMOTE_BIND", "127.0.0.1")
            .env("SHELLRUNNER_TAILSCALE", set);
        h.run();
        let mut c = h.connect().await;
        let status = c.request("tailscale.status", json!({})).await.unwrap();
        assert_eq!(status["state"], expected, "{status}");
        assert!(
            status["install"].as_str().unwrap().contains("ailscale"),
            "{status}"
        );
    }
}

#[tokio::test]
async fn a_missing_tailscale_is_named_but_does_not_count_as_something_to_set_up() {
    let mut h = Host::dirs().env("SHELLRUNNER_TAILSCALE", "missing");
    h.run();
    let mut c = h.connect().await;
    let status = c.request("setup.status", json!({})).await.unwrap();
    let all = status["requirements"].as_array().unwrap();
    let find = |name: &str| {
        all.iter()
            .find(|r| r["name"].as_str().unwrap().starts_with(name))
            .unwrap()
    };
    assert_eq!(find("Tailscale")["found"], false, "{status}");
    assert_eq!(find("Tailscale")["optional"], true, "{status}");
    assert_eq!(find("Git")["optional"], false, "{status}");
}

/// Returns the address and a fresh code for one more device.
async fn pairing(c: &mut shellrunner_lib::proto::Client) -> (String, String) {
    let p = invite(c).await;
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

fn phone_device() -> Device {
    device('a', "iPhone", "phone")
}

fn joining(code: &str) -> Value {
    json!({"protocol": VERSION, "code": code, "member": phone_device().member})
}

impl Phone {
    /// Says who it is and signs what `server` asks it to with `secret`.
    async fn log_in(&mut self, server: &str, id: &str, secret: &str) -> Value {
        let mut auth = json!({"protocol": VERSION, "id": id, "to": server});
        let asked = self.try_request("hello", auth.clone()).await.unwrap();
        let Some(nonce) = asked["ok"]["challenge"].as_str() else {
            return asked;
        };
        let greeting = identity::greeting(server, id, nonce);
        auth["signature"] = json!(identity::sign(secret, &greeting));
        self.try_request("hello", auth).await.unwrap()
    }
}

/// The computer's own member id, from its group file.
fn server_id(h: &Host) -> String {
    let stored = std::fs::read_to_string(h.data().join("state-dev/group.json")).unwrap();
    let group: Value = serde_json::from_str(&stored).unwrap();
    group["me"].as_str().unwrap().to_string()
}

async fn paired(address: &str, code: &str) -> Phone {
    let mut p = Phone::open(address).await;
    p.request("hello", joining(code)).await;
    p
}

#[tokio::test]
async fn remote_access_is_off_until_switched_on() {
    let h = remote_host();
    let mut c = h.connect().await;
    let s = state(&mut c).await;
    assert_eq!(s["remote"]["enabled"], false);
    assert!(s["remote"]["address"].is_null());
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

    let mut phone = paired(&address, &code).await;
    phone.request("state", json!({})).await;

    let mut again = Phone::open(&address).await;
    assert!(again.error("hello", joining(&code)).await.contains("code"));

    let server = server_id(&h);
    let me = phone_device();
    let mut back = Phone::open(&address).await;
    let answer = back.log_in(&server, &me.id, &me.secret).await;
    assert!(answer["ok"]["members"].is_array(), "{answer}");
    let other = device('b', "other", "phone");
    let mut wrong = Phone::open(&address).await;
    let answer = wrong.log_in(&server, &me.id, &other.secret).await;
    assert!(
        answer["error"].is_string(),
        "another key is not let in: {answer}"
    );
    let s = state(&mut c).await;
    assert_eq!(s["members"][0]["name"], "iPhone");
    assert!(s["members"][0]["lastSeen"].as_f64().unwrap() > 0.0);
    let stored = std::fs::read_to_string(h.data().join("state-dev/group.json")).unwrap();
    assert!(!stored.contains(&me.secret), "only its public key is known");
}

#[tokio::test]
async fn a_refusal_arrives_even_when_more_is_sent_after_it() {
    let h = remote_host();
    let mut c = h.connect().await;
    let (address, _) = pairing(&mut c).await;
    for _ in 0..10 {
        let mut phone = Phone::open(&address).await;
        let hello = json!({"id": 0, "method": "hello", "params": {"protocol": 0}});
        let more = json!({"id": 9, "method": "state", "params": {}});
        phone
            .ws
            .send(Message::text(hello.to_string()))
            .await
            .unwrap();
        let_pass(Duration::from_millis(100)).await;
        let _ = phone.ws.send(Message::text(more.to_string())).await;
        let_pass(Duration::from_millis(100)).await;
        let mut answer = phone.ws.next().await;
        while matches!(answer, Some(Ok(Message::Ping(_)))) {
            answer = phone.ws.next().await;
        }
        assert!(
            matches!(&answer, Some(Ok(Message::Text(t))) if t.as_str().contains("error")),
            "{answer:?}"
        );
    }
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
    let mut phone = paired(&address, &code).await;
    let id = state(&mut c).await["members"][0]["id"].clone();
    c.request("group.remove", json!({"member": id}))
        .await
        .unwrap();
    let end = std::time::Instant::now() + common::PATIENCE;
    while phone.try_request("state", json!({})).await.is_some() {
        assert!(std::time::Instant::now() < end, "it is still let in");
        common::pause().await;
    }
    let me = phone_device();
    let mut back = Phone::open(&address).await;
    let answer = back.log_in(&server_id(&h), &me.id, &me.secret).await;
    assert!(
        answer["error"].as_str().unwrap().contains("removed"),
        "{answer}"
    );
}

#[tokio::test]
async fn a_phone_invites_and_leaves_but_removes_nobody() {
    let h = remote_host();
    let mut c = h.connect().await;
    let (address, code) = pairing(&mut c).await;
    let mut phone = paired(&address, &code).await;
    let more = phone.request("group.invite", json!({})).await;
    assert_eq!(more["code"].as_str().unwrap().len(), 6);
    assert!(!phone
        .error("group.remove", json!({"member": "00000000000000ab"}))
        .await
        .is_empty());
    assert_eq!(state(&mut c).await["members"].as_array().unwrap().len(), 1);
    phone.request("group.leave", json!({})).await;
    until(&mut c, "left", |s| {
        s["members"].as_array().unwrap().is_empty()
    })
    .await;
}

#[tokio::test]
async fn a_phone_cannot_change_the_computers_setup() {
    let h = remote_host();
    let (address, code) = {
        let mut c = h.connect().await;
        pairing(&mut c).await
    };
    let mut phone = paired(&address, &code).await;
    for method in ["desktop.add", "desktop.remove", "desktop.status"] {
        assert!(
            !phone.error(method, json!({"tab": "p-x"})).await.is_empty(),
            "{method}"
        );
    }
}

#[tokio::test]
async fn a_phone_answers_a_held_call_and_another_computer_does_not() {
    let h = remote_host();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    let blocked = |command: &str| {
        json!({"pane": tab, "session": "s1", "cwd": "C:/", "tool": "Bash",
            "input": {"command": command}, "reason": "[Git Destructive]"})
    };
    c.request("calls.blocked", blocked("git push -f"))
        .await
        .unwrap();

    let (address, code) = pairing(&mut c).await;
    let other = device('b', "studio", "computer");
    let mut computer = Phone::open(&address).await;
    computer
        .request(
            "hello",
            json!({"protocol": VERSION, "code": code, "member": other.member}),
        )
        .await;
    let seen = computer.request("state", json!({})).await;
    let id = seen["calls"][0]["id"].clone();
    let refused = computer
        .error("calls.decide", json!({"id": id, "yes": true}))
        .await;
    assert!(refused.contains("Only the user"), "{refused}");

    let (address, code) = pairing(&mut c).await;
    let mut phone = paired(&address, &code).await;
    let seen = phone.request("state", json!({})).await;
    let call = &seen["calls"][0];
    assert_eq!(call["call"], "git push -f");
    assert_eq!(call["reason"], "[Git Destructive]");
    phone
        .request("calls.decide", json!({"id": id, "yes": true}))
        .await;
    assert_eq!(state(&mut c).await["calls"], json!([]));
    for (command, passes) in [
        ("git push -f origin", false),
        ("git push -f", true),
        ("git push -f", false),
    ] {
        let answer = c.request("calls.pass", blocked(command)).await.unwrap();
        assert_eq!(answer["allow"], passes, "{command}");
    }
}

#[tokio::test]
async fn a_phone_works_with_terminals_but_never_resizes_them() {
    let h = remote_host();
    let (address, code) = {
        let mut c = h.connect().await;
        pairing(&mut c).await
    };
    let mut phone = paired(&address, &code).await;

    let made = phone
        .request("workspace.create", json!({"cwd": h.work()}))
        .await;
    let tab = made["tab"].as_str().unwrap().to_string();
    let end = std::time::Instant::now() + common::PATIENCE;
    loop {
        let t = phone.request("term.text", json!({"tab": tab})).await;
        if t["text"].as_str().is_some_and(|t| t.contains("> ")) {
            break;
        }
        assert!(std::time::Instant::now() < end, "no shell: {t}");
        common::pause().await;
    }
    phone
        .request(
            "term.send",
            json!({"tab": tab, "text": "'from-the-' + 'phone'"}),
        )
        .await;
    let end = std::time::Instant::now() + common::PATIENCE;
    loop {
        let t = phone.request("term.text", json!({"tab": tab})).await;
        if t["text"].as_str().unwrap().contains("from-the-phone") {
            break;
        }
        assert!(std::time::Instant::now() < end);
        pause().await;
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
        "group.remove",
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
    let e = p.error("hello", json!({"protocol": 1, "code": code})).await;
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
    let mut phone = paired(&address, &code).await;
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
        "cls; 'Do you want to proceed?'; \"$([char]0x276F) 1. Yes\"; '  2. No'; Read-Host",
    )
    .await;
    let end = std::time::Instant::now() + common::PATIENCE;
    loop {
        let chat = phone.request("chat.get", json!({"tab": tab})).await;
        if chat["question"]["text"] == "Do you want to proceed?" {
            assert_eq!(chat["question"]["choices"][1]["label"], "No");
            break;
        }
        assert!(std::time::Instant::now() < end, "{chat}");
        pause().await;
    }
}

#[tokio::test]
async fn a_phone_reads_a_plain_shell_as_text_and_gets_new_output() {
    let h = remote_host();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    let (address, code) = pairing(&mut c).await;
    let mut phone = paired(&address, &code).await;
    let chat = phone.request("chat.get", json!({"tab": tab})).await;
    assert_eq!(chat["items"][0]["role"], "output");
    type_line(&mut c, &tab, "'made ' + (6 * 7)").await;
    assert!(phone.pushed_chat("made 42").await.is_some(), "pushed");
}
