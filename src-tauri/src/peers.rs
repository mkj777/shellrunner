use futures_util::{SinkExt, Stream, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{client_async, WebSocketStream};

use crate::proto::{Frame, VERSION};

/// A computer that stays silent this long counts as offline.
const SILENCE: Duration = Duration::from_secs(4);
const PATIENCE: Duration = Duration::from_secs(10);

type Answer = Result<Value, String>;
type Socket = WebSocketStream<Heard>;
type Request = (String, Value, oneshot::Sender<Answer>);

pub enum Event {
    Online,
    Offline(String),
    Json(Value),
    Output { tab: String, data: Vec<u8> },
}

/// Sends requests to another computer over its link.
#[derive(Clone)]
pub struct Handle {
    tx: mpsc::UnboundedSender<Request>,
}

impl Handle {
    /// Queues the request right away.
    pub fn request(&self, method: &str, params: Value) -> oneshot::Receiver<Answer> {
        let (answer, receiver) = oneshot::channel();
        let _ = self.tx.send((method.to_string(), params, answer));
        receiver
    }
}

/// A connection that notes when bytes last arrived.
struct Heard {
    stream: TcpStream,
    at: Instant,
}

impl AsyncRead for Heard {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let done = Pin::new(&mut self.stream).poll_read(cx, buf);
        if buf.filled().len() > before {
            self.at = Instant::now();
        }
        done
    }
}

impl AsyncWrite for Heard {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

async fn open(address: &str) -> Result<Socket, String> {
    let connecting = async {
        let stream = TcpStream::connect(address).await.ok()?;
        let heard = Heard {
            stream,
            at: Instant::now(),
        };
        client_async(format!("ws://{address}/"), heard).await.ok()
    };
    match tokio::time::timeout(Duration::from_secs(3), connecting).await {
        Ok(Some((socket, _))) => Ok(socket),
        _ => Err("Not reachable".into()),
    }
}

fn message(id: u64, method: &str, params: Value) -> Message {
    Message::text(json!({"id": id, "method": method, "params": params}).to_string())
}

async fn read<S>(socket: &mut S) -> Option<Message>
where
    S: Stream<Item = Result<Message, Error>> + Unpin,
{
    socket.next().await?.ok()
}

/// Says hello and returns what the other computer answered.
async fn hello(socket: &mut Socket, mut auth: Value) -> Answer {
    auth["protocol"] = json!(VERSION);
    auth["kind"] = json!("computer");
    let gone = || "The connection was closed".to_string();
    socket
        .send(message(1, "hello", auth))
        .await
        .map_err(|_| gone())?;
    answer_to(socket, 1).await
}

async fn answer_to(socket: &mut Socket, id: u64) -> Answer {
    let gone = || "The connection was closed".to_string();
    let answer = async {
        while let Some(incoming) = read(socket).await {
            let Message::Text(text) = incoming else {
                continue;
            };
            let v: Value = serde_json::from_str(text.as_str()).map_err(|e| e.to_string())?;
            if v["id"] == id {
                return match v["error"].as_str() {
                    Some(e) => Err(e.to_string()),
                    None => Ok(v["ok"].clone()),
                };
            }
        }
        Err(gone())
    };
    tokio::time::timeout(PATIENCE, answer)
        .await
        .map_err(|_| "No answer".to_string())?
}

pub struct Paired {
    pub address: String,
    pub name: String,
    pub token: String,
    /// Whether the other computer can use this one as well.
    pub both: bool,
}

/// Trades a pairing code for a lasting token and hands `back`, the way to this
/// computer, to the one that accepted the code.
pub async fn pair(
    address: String,
    code: String,
    name: String,
    back: Option<Value>,
) -> Result<Paired, String> {
    let mut socket = open(&address).await?;
    let ok = hello(&mut socket, json!({"code": code, "name": name})).await?;
    let token = ok["token"].as_str().ok_or("The computer gave no token")?;
    let mut both = false;
    if let Some(back) = back {
        let sent = socket.send(message(2, "peer.back", back)).await;
        both = sent.is_ok() && answer_to(&mut socket, 2).await.is_ok();
    }
    let _ = socket.close(None).await;
    Ok(Paired {
        name: ok["name"].as_str().unwrap_or(&address).to_owned(),
        token: token.to_owned(),
        address,
        both,
    })
}

/// One connection, from hello until it breaks.
async fn session(
    address: &str,
    token: &str,
    queued: &mut mpsc::UnboundedReceiver<Request>,
    on: &(impl Fn(Event) + Send + Sync),
    pending: &mut HashMap<u64, oneshot::Sender<Answer>>,
) -> Result<(), String> {
    let mut socket = open(address).await?;
    hello(&mut socket, json!({"token": token})).await?;
    while let Ok((_, _, answer)) = queued.try_recv() {
        let _ = answer.send(Err("The computer was not reachable".into()));
    }
    on(Event::Online);
    let lost = || "Not reachable".to_string();
    let state_id = 2;
    let mut next = state_id;
    socket
        .send(message(state_id, "state", json!({})))
        .await
        .map_err(|_| lost())?;
    let mut beat = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            incoming = socket.next() => {
                let Some(Ok(incoming)) = incoming else { return Err(lost()) };
                match incoming {
                    Message::Text(text) => {
                        let Ok(mut v) = serde_json::from_str::<Value>(text.as_str()) else {
                            continue;
                        };
                        match v["id"].as_u64() {
                            Some(id) if id == state_id => {
                                on(Event::Json(json!({"event": "state", "data": v["ok"].take()})));
                            }
                            Some(id) => {
                                if let Some(answer) = pending.remove(&id) {
                                    let _ = answer.send(match v["error"].as_str() {
                                        Some(e) => Err(e.to_string()),
                                        None => Ok(v["ok"].take()),
                                    });
                                }
                            }
                            None => on(Event::Json(v)),
                        }
                    }
                    Message::Binary(body) => {
                        let mut frame = vec![1u8];
                        frame.extend_from_slice(&body);
                        if let Some(Frame::Output { tab, data }) = Frame::decode(&frame) {
                            on(Event::Output { tab, data });
                        }
                    }
                    _ => {}
                }
            }
            request = queued.recv() => {
                let Some((method, params, answer)) = request else { return Ok(()) };
                next += 1;
                pending.insert(next, answer);
                socket.send(message(next, &method, params)).await.map_err(|_| lost())?;
            }
            _ = beat.tick() => {
                if socket.get_ref().at.elapsed() > SILENCE {
                    return Err(lost());
                }
                socket.send(Message::Ping(Default::default())).await.map_err(|_| lost())?;
            }
        }
    }
}

/// Keeps a link to a paired computer until the task is ended.
pub fn spawn(
    runtime: &tokio::runtime::Handle,
    address: String,
    token: String,
    on: impl Fn(Event) + Send + Sync + 'static,
) -> (Handle, tokio::task::JoinHandle<()>) {
    let (tx, mut queued) = mpsc::unbounded_channel();
    let task = runtime.spawn(async move {
        loop {
            let mut pending = HashMap::new();
            let ended = session(&address, &token, &mut queued, &on, &mut pending).await;
            for (_, answer) in pending.drain() {
                let _ = answer.send(Err("The connection to the computer was lost".into()));
            }
            while let Ok((_, _, answer)) = queued.try_recv() {
                let _ = answer.send(Err("The computer is not reachable".into()));
            }
            match ended {
                Ok(()) => return,
                Err(why) => on(Event::Offline(why)),
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    });
    (Handle { tx }, task)
}
