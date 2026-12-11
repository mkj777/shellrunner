use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::Instant;

/// Raised when a change breaks older windows or phones.
pub const VERSION: u32 = 3;

const MAX_FRAME: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    Json(Value),
    Output { tab: String, data: Vec<u8> },
}

impl Frame {
    /// The frame without the length prefix.
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Frame::Json(v) => {
                let mut out = vec![0u8];
                out.extend_from_slice(v.to_string().as_bytes());
                out
            }
            Frame::Output { tab, data } => {
                let mut out = vec![1u8, tab.len() as u8];
                out.extend_from_slice(tab.as_bytes());
                out.extend_from_slice(data);
                out
            }
        }
    }

    pub fn decode(bytes: &[u8]) -> Option<Frame> {
        match bytes.split_first()? {
            (0, rest) => serde_json::from_slice(rest).ok().map(Frame::Json),
            (1, rest) => {
                let (&len, rest) = rest.split_first()?;
                let (tab, data) = rest.split_at_checked(len as usize)?;
                Some(Frame::Output {
                    tab: String::from_utf8(tab.to_vec()).ok()?,
                    data: data.to_vec(),
                })
            }
            _ => None,
        }
    }
}

pub async fn write_frame<W: AsyncWrite + Unpin>(w: &mut W, frame: &Frame) -> std::io::Result<()> {
    let body = frame.encode();
    let mut out = (body.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(&body);
    w.write_all(&out).await?;
    w.flush().await
}

pub async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> std::io::Result<Frame> {
    let bad = |m: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, m.to_string());
    let len = r.read_u32_le().await? as usize;
    if len > MAX_FRAME {
        return Err(bad("frame too large"));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).await?;
    Frame::decode(&body).ok_or_else(|| bad("unknown frame"))
}

pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

pub async fn open_endpoint(endpoint: &str) -> std::io::Result<Box<dyn Stream>> {
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ClientOptions;
        let mut tries = 0;
        loop {
            match ClientOptions::new().open(endpoint) {
                Ok(pipe) => return Ok(Box::new(pipe)),
                Err(e) if e.raw_os_error() == Some(231) && tries < 100 => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                Err(e) => return Err(e),
            }
        }
    }
    #[cfg(unix)]
    {
        Ok(Box::new(tokio::net::UnixStream::connect(endpoint).await?))
    }
}

/// A connection to the session host that waits for each answer.
pub struct Client {
    reader: tokio::sync::mpsc::UnboundedReceiver<Frame>,
    writer: tokio::io::WriteHalf<Box<dyn Stream>>,
    next: u64,
    pub events: VecDeque<Value>,
    pub output: HashMap<String, Vec<u8>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Client {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Client {
    pub async fn connect(endpoint: &str) -> std::io::Result<Client> {
        let (mut read, writer) = tokio::io::split(open_endpoint(endpoint).await?);
        let (tx, reader) = tokio::sync::mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            while let Ok(frame) = read_frame(&mut read).await {
                if tx.send(frame).is_err() {
                    break;
                }
            }
        });
        Ok(Client {
            reader,
            writer,
            next: 0,
            events: VecDeque::new(),
            output: HashMap::new(),
            task,
        })
    }

    /// Reads one frame, keeping events and output; returns an answer.
    async fn pump(&mut self, until: Instant) -> Result<Option<Value>, String> {
        let frame = tokio::time::timeout_at(until, self.reader.recv())
            .await
            .map_err(|_| "timed out".to_string())?
            .ok_or("The session host closed the connection")?;
        match frame {
            Frame::Output { tab, data } => self.output.entry(tab).or_default().extend(data),
            Frame::Json(v) if v.get("id").is_some() => return Ok(Some(v)),
            Frame::Json(v) => self.events.push_back(v),
        }
        Ok(None)
    }

    pub async fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next += 1;
        let id = self.next;
        let msg = json!({"id": id, "method": method, "params": params});
        write_frame(&mut self.writer, &Frame::Json(msg))
            .await
            .map_err(|e| e.to_string())?;
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(answer) = self.pump(until).await? {
                if answer["id"] != json!(id) {
                    continue;
                }
                return match answer.get("error") {
                    Some(e) => Err(e.as_str().unwrap_or("error").to_string()),
                    None => Ok(answer["ok"].clone()),
                };
            }
        }
    }

    /// Reads until `done` is true or the time is up.
    pub async fn wait(&mut self, time: Duration, mut done: impl FnMut(&Client) -> bool) -> bool {
        let until = Instant::now() + time;
        loop {
            if done(self) {
                return true;
            }
            if self.pump(until).await.is_err() {
                return done(self);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        for f in [
            Frame::Json(json!({"id": 1, "method": "state"})),
            Frame::Output {
                tab: "p-1".into(),
                data: vec![0, 27, 255],
            },
        ] {
            assert_eq!(Frame::decode(&f.encode()), Some(f));
        }
        assert_eq!(Frame::decode(&[1, 9, b'a']), None);
        assert_eq!(Frame::decode(&[]), None);
    }
}
