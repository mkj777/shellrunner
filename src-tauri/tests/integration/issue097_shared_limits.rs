#![cfg(windows)]

use crate::common::*;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use shellrunner_lib::identity;
use shellrunner_lib::proto::{Client, VERSION};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::Message;

/// When a request came and with which token.
type Seen = Arc<Mutex<Vec<(Instant, String)>>>;

/// A stand-in for the limit endpoint: the n-th answer says n percent.
fn usage_server() -> (String, Seen) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/usage", listener.local_addr().unwrap());
    let seen = Seen::default();
    let log = seen.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]).into_owned();
            let token = request
                .split("Bearer ")
                .nth(1)
                .and_then(|t| t.lines().next())
                .unwrap_or_default();
            let used = {
                let mut log = log.lock().unwrap();
                log.push((Instant::now(), token.to_string()));
                log.len()
            };
            answer_after(Duration::from_millis(200));
            let body = json!({
                "five_hour": {"utilization": used, "resets_at": "2099-01-01T00:00:00Z"},
                "seven_day": {"utilization": 3.0, "resets_at": "2099-01-05T00:00:00Z"}
            })
            .to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (url, seen)
}

const NEVER: u64 = 9_999_999_999_999;
const LONG_AGO: u64 = 1000;

fn login(h: &Host, folder: &str, token: &str, account: Option<&str>, expires: u64) {
    let mut oauth = json!({"accessToken": token, "expiresAt": expires, "subscriptionType": "max"});
    if let Some(account) = account {
        oauth["accountUuid"] = json!(account);
        oauth["organizationUuid"] = json!("secret-organization");
    }
    let file = h.claude_account(folder).join(".credentials.json");
    std::fs::write(file, json!({"claudeAiOauth": oauth}).to_string()).unwrap();
}

fn number(n: &Mutex<usize>) -> usize {
    let mut n = n.lock().unwrap();
    *n += 1;
    *n
}

fn by(seen: &Seen, token: &str) -> usize {
    let seen = seen.lock().unwrap();
    seen.iter().filter(|(_, t)| t == token).count()
}

async fn percent(c: &mut Client, folder: &str) -> Value {
    state(c).await["usage"][folder]["fiveHour"]["utilization"].clone()
}

async fn same_limits(a: &mut Client, b: &mut Client) {
    let end = Instant::now() + PATIENCE;
    loop {
        let shown = percent(a, ".claude").await;
        if shown.is_number() && shown == percent(b, ".claude").await {
            return;
        }
        assert!(Instant::now() < end, "both show the same values");
        pause().await;
    }
}

#[tokio::test]
async fn an_expired_login_shows_the_newer_limits_of_the_other_computer() {
    let (url, seen) = usage_server();
    let n = Mutex::new(0);
    let hosts = computers(2, |h| {
        h.set_env("SHELLRUNNER_USAGE_URL", &url);
        if number(&n) == 1 {
            login(h, ".claude", "token-a", Some("secret-account"), NEVER);
        } else {
            login(h, ".claude", "other", None, LONG_AGO);
            login(h, ".claude2", "token-b", Some("secret-account"), LONG_AGO);
        }
    });
    let mut a = hosts[0].connect().await;
    let mut b = hosts[1].connect().await;
    until(&mut a, "limits of a", |s| {
        s["usage"][".claude"]["fiveHour"]["utilization"] == 1.0
    })
    .await;
    until(&mut b, "expired at b", |s| {
        s["usage"][".claude2"]["error"].is_string() && s["usage"][".claude"]["error"].is_string()
    })
    .await;

    join(&mut b, &mut a).await;
    let s = until(&mut b, "the limits of a at b", |s| {
        s["usage"][".claude2"]["fiveHour"]["utilization"] == 1.0
    })
    .await;
    assert!(s["usage"][".claude2"]["error"].is_null(), "{}", s["usage"]);
    assert!(s["usage"][".claude2"]["owner"].is_null());
    assert!(
        s["usage"][".claude"]["fiveHour"].is_null() && s["usage"][".claude"]["error"].is_string(),
        "never matched by the folder's name: {}",
        s["usage"]
    );
    assert_eq!(by(&seen, "token-b"), 0);
}

#[tokio::test]
async fn a_login_both_get_while_linked_is_announced() {
    let (url, seen) = usage_server();
    let n = Mutex::new(0);
    let hosts = computers(2, |h| {
        h.set_env("SHELLRUNNER_USAGE_URL", &url);
        h.set_env("SHELLRUNNER_LIMITS_EVERY", "3");
        if number(&n) == 1 {
            login(h, ".claude", "token-a", None, NEVER);
        } else {
            login(h, ".claude", "token-b", None, LONG_AGO);
        }
    });
    let mut a = hosts[0].connect().await;
    let mut b = hosts[1].connect().await;
    join(&mut b, &mut a).await;
    until(&mut b, "a online", |s| s["peers"][0]["online"] == true).await;

    login(
        &hosts[0],
        ".claude",
        "token-a",
        Some("secret-account"),
        NEVER,
    );
    login(
        &hosts[1],
        ".claude",
        "token-b",
        Some("secret-account"),
        LONG_AGO,
    );
    until(&mut b, "the limits of a at b", |s| {
        s["usage"][".claude"]["fiveHour"]["utilization"].is_number()
    })
    .await;
    assert_eq!(by(&seen, "token-b"), 0);
}

#[tokio::test]
async fn one_computer_fetches_per_interval_and_each_does_when_alone() {
    const EVERY: f64 = 6.0;
    let (url, seen) = usage_server();
    let n = Mutex::new(0);
    let mut hosts = computers(2, |h| {
        h.set_env("SHELLRUNNER_USAGE_URL", &url);
        h.set_env("SHELLRUNNER_LIMITS_EVERY", &EVERY.to_string());
        let token = format!("token-{}", number(&n));
        login(h, ".claude", &token, Some("secret-account"), NEVER);
    });
    let mut a = hosts[0].connect().await;
    let mut b = hosts[1].connect().await;
    join(&mut b, &mut a).await;
    until(&mut a, "b online", |s| s["peers"][0]["online"] == true).await;
    same_limits(&mut a, &mut b).await;
    let_pass(Duration::from_secs(2)).await;

    let from = seen.lock().unwrap().len();
    let_pass(Duration::from_secs_f64(5.0 * EVERY)).await;
    let times: Vec<Instant> = seen.lock().unwrap()[from..].iter().map(|s| s.0).collect();
    assert!(times.len() >= 3, "still fetched: {}", times.len());
    for pair in times.windows(2) {
        let gap = (pair[1] - pair[0]).as_secs_f64();
        // If each fetched for itself, one of two gaps in a row would be half an interval or less.
        assert!(gap > EVERY / 2.0, "twice in one interval, {gap} s apart");
    }
    same_limits(&mut a, &mut b).await;

    drop(a);
    hosts[0].kill();
    until(&mut b, "a offline", |s| s["peers"][0]["online"] == false).await;
    let alone = by(&seen, "token-2");
    assert!(
        eventually(|| by(&seen, "token-2") >= alone + 2).await,
        "alone, b fetches for itself"
    );
}

#[tokio::test]
async fn a_click_fetches_at_once_although_the_other_computer_just_did() {
    let (url, seen) = usage_server();
    let n = Mutex::new(0);
    let mut hosts = computers(2, |h| {
        h.set_env("SHELLRUNNER_USAGE_URL", &url);
        let token = format!("token-{}", number(&n));
        login(h, ".claude", &token, Some("secret-account"), NEVER);
    });
    let mut a = hosts[0].connect().await;
    let mut b = hosts[1].connect().await;
    join(&mut b, &mut a).await;
    for c in [&mut a, &mut b] {
        until(c, "limits", |s| {
            s["usage"][".claude"]["fiveHour"]["utilization"].is_number()
        })
        .await;
    }
    let before = by(&seen, "token-2");

    drop(b);
    hosts[1].kill();
    hosts[1].run();
    let mut b = hosts[1].connect().await;
    until(&mut b, "a online", |s| s["peers"][0]["online"] == true).await;
    // Values that are newer by less than 2 seconds count as the same.
    let_pass(Duration::from_secs(4)).await;
    assert_eq!(by(&seen, "token-2"), before, "the limits are new enough");
    b.request("usage.refresh", json!({"account": ".claude"}))
        .await
        .unwrap();
    assert!(eventually(|| by(&seen, "token-2") == before + 1).await);
    let newest = seen.lock().unwrap().len() as f64;
    until(&mut a, "what b fetched, at a", |s| {
        s["usage"][".claude"]["fiveHour"]["utilization"] == newest
    })
    .await;
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Sends a request as another device and returns the whole answer.
async fn ask(ws: &mut Socket, method: &str, params: Value) -> Value {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let message = json!({"id": id, "method": method, "params": params});
    ws.send(Message::text(message.to_string())).await.unwrap();
    loop {
        let frame = tokio::time::timeout(PATIENCE, ws.next()).await;
        if let Message::Text(text) = frame.unwrap().unwrap().unwrap() {
            let v: Value = serde_json::from_str(text.as_str()).unwrap();
            if v["id"] == id {
                return v;
            }
        }
    }
}

/// Joins the group of `owner` as a device of this kind and logs in.
async fn member(owner: &mut Client, of: char, kind: &str) -> Socket {
    let device = device(of, "other", kind);
    let invited = invite(owner).await;
    let address = format!("ws://{}/", invited["address"].as_str().unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(&address).await.unwrap();
    let hello = json!({"protocol": VERSION, "code": invited["code"], "member": device.member});
    let joined = ask(&mut ws, "hello", hello).await;
    let server = joined["ok"]["id"].as_str().unwrap().to_string();

    let (mut ws, _) = tokio_tungstenite::connect_async(&address).await.unwrap();
    let mut auth = json!({"protocol": VERSION, "id": device.id, "to": server});
    let asked = ask(&mut ws, "hello", auth.clone()).await;
    let nonce = asked["ok"]["challenge"].as_str().unwrap();
    let greeting = identity::greeting(&server, &device.id, nonce);
    auth["signature"] = json!(identity::sign(&device.secret, &greeting));
    let answer = ask(&mut ws, "hello", auth).await;
    assert!(answer["error"].is_null(), "{answer}");
    ws
}

#[tokio::test]
async fn older_limits_never_replace_newer_ones_and_no_secret_is_sent() {
    let (url, _) = usage_server();
    let mut h = Host::dirs()
        .env("SHELLRUNNER_REMOTE_BIND", "127.0.0.1")
        .env("SHELLRUNNER_USAGE_URL", &url);
    login(&h, ".claude", "token-a", Some("secret-account"), NEVER);
    h.run();
    let mut c = h.connect().await;
    until(&mut c, "limits", |s| {
        s["usage"][".claude"]["fiveHour"]["utilization"] == 1.0
    })
    .await;

    let mut phone = member(&mut c, 'a', "phone").await;
    let refused = ask(&mut phone, "limits.sync", json!({})).await;
    assert!(refused["error"].as_str().unwrap().contains("Only"));

    let mut other = member(&mut c, 'b', "computer").await;
    let known = ask(&mut other, "limits.sync", json!({})).await["ok"].clone();
    let text = known.to_string();
    for secret in ["token", "secret-account", "secret-organization", "@"] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
    let account = known["accounts"][0].clone();
    assert_eq!(known["limits"][0]["account"], account);
    assert_eq!(known["limits"][0]["fiveHour"]["utilization"], 1.0);

    // The other computer's clock is an hour behind.
    let now = known["now"].as_f64().unwrap() - 3_600_000.0;
    let offer = |account: &Value, used: f64, age: f64| {
        json!({"now": now, "accounts": [account], "limits": [{
            "account": account, "fetchedAt": now - age,
            "fiveHour": {"utilization": used, "resetsAt": "2099-01-01T00:00:00Z"}}]})
    };
    ask(&mut other, "limits.sync", offer(&account, 70.0, 600_000.0)).await;
    assert_eq!(percent(&mut c, ".claude").await, 1.0, "older");
    ask(
        &mut other,
        "limits.sync",
        offer(&json!(".claude"), 80.0, 0.0),
    )
    .await;
    assert_eq!(percent(&mut c, ".claude").await, 1.0, "another account");
    ask(&mut other, "limits.sync", offer(&account, 90.0, -60_000.0)).await;
    assert_eq!(percent(&mut c, ".claude").await, 1.0, "from the future");
    let_pass(Duration::from_millis(2500)).await;
    ask(&mut other, "limits.sync", offer(&account, 60.0, 0.0)).await;
    assert_eq!(percent(&mut c, ".claude").await, 60.0, "newer");
}
