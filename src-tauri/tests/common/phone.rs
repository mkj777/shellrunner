//! A phone that is paired with a host over its remote access.

use super::*;
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

pub struct Phone {
    pub ws: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    pub next: u64,
    pub output: Vec<u8>,
}

impl Phone {
    pub async fn open(address: &str) -> Phone {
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
    pub async fn try_request(&mut self, method: &str, params: Value) -> Option<Value> {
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
    pub async fn pushed_chat(&mut self, text: &str) -> Option<Value> {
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

    pub async fn request(&mut self, method: &str, params: Value) -> Value {
        let v = self.try_request(method, params).await.expect("connected");
        assert!(v.get("error").is_none(), "{method}: {v}");
        v["ok"].clone()
    }

    /// Types a line into a terminal as its user would.
    pub async fn types(&mut self, tab: &str, line: &str) {
        for data in [line, "\r"] {
            let typed = json!({"tab": tab, "data": data, "user": true});
            self.request("term.input", typed).await;
        }
    }

    pub async fn error(&mut self, method: &str, params: Value) -> String {
        let v = self.try_request(method, params).await.expect("connected");
        v["error"].as_str().unwrap_or_default().to_string()
    }
}

pub fn phone_device() -> Device {
    device('a', "iPhone", "phone")
}

pub fn joining(code: &str) -> Value {
    json!({"protocol": VERSION, "code": code, "member": phone_device().member})
}

pub async fn paired(address: &str, code: &str) -> Phone {
    let mut p = Phone::open(address).await;
    p.request("hello", joining(code)).await;
    p
}
