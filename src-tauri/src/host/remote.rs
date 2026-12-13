use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::Message;

use super::{server::next_client, Core, Msg};
use crate::proto::Frame;
use crate::{bus, identity};

const PORT: u16 = if cfg!(debug_assertions) { 47616 } else { 47615 };
const CODE_LIVES: f64 = 300.0;
const CODE_TRIES: u8 = 5;

/// What the QR code holds; the name is percent-encoded.
fn pairing_url(address: &str, code: &str, name: &str) -> String {
    let name: String = name
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("shellrunner://pair?address={address}&code={code}&name={name}")
}

/// The name the user typed, unless it is empty or the device's own.
pub(super) fn label(typed: &str, own: &str) -> Option<String> {
    let typed: String = typed.trim().chars().take(60).collect();
    (!typed.is_empty() && typed != own).then_some(typed)
}

#[derive(Default)]
pub struct Remote {
    code: Option<(String, f64)>,
    wrong_codes: u8,
    address: Option<String>,
    error: Option<String>,
    listener: Option<tokio::task::JoinHandle<()>>,
    awake: Option<Awake>,
}

pub(super) fn secret(bytes: usize) -> Result<String, String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

fn six_digits() -> Result<String, String> {
    let n = getrandom::u32().map_err(|e| e.to_string())?;
    Ok(format!("{:06}", n % 1_000_000))
}

fn tailscale_exe() -> std::path::PathBuf {
    if cfg!(windows) {
        crate::shells::on_path("tailscale.exe")
            .unwrap_or_else(|| r"C:\Program Files\Tailscale\tailscale.exe".into())
    } else {
        crate::shells::on_path("tailscale")
            .unwrap_or_else(|| "/Applications/Tailscale.app/Contents/MacOS/Tailscale".into())
    }
}

fn tailscale(args: &[&str]) -> Option<String> {
    let mut cmd = std::process::Command::new(tailscale_exe());
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok().filter(|o| o.status.success())?;
    String::from_utf8(out.stdout).ok()
}

pub(super) fn tailscale_installed() -> bool {
    if cfg!(debug_assertions) && std::env::var("SHELLRUNNER_TAILSCALE").as_deref() == Ok("missing")
    {
        return false;
    }
    tailscale_exe().exists()
}

/// Whether devices can be connected from here: "ready", "off" or "missing".
pub(super) fn tailscale_state() -> &'static str {
    if cfg!(debug_assertions) {
        match std::env::var("SHELLRUNNER_TAILSCALE").as_deref() {
            Ok("off") => return "off",
            Ok("missing") => return "missing",
            _ => {}
        }
        if std::env::var_os("SHELLRUNNER_REMOTE_BIND").is_some() {
            return "ready";
        }
    }
    if !tailscale_installed() {
        return "missing";
    }
    let status: Option<Value> =
        tailscale(&["status", "--json"]).and_then(|text| serde_json::from_str(&text).ok());
    match status {
        Some(status) if status["BackendState"] == "Running" => "ready",
        _ => "off",
    }
}

/// The addresses of the other online computers in the tailnet.
pub(super) fn tailnet_peers() -> Vec<String> {
    if let Some(list) = std::env::var("SHELLRUNNER_PEERS")
        .ok()
        .filter(|_| cfg!(debug_assertions))
    {
        return list.split(',').map(str::to_owned).collect();
    }
    let status: Value = tailscale(&["status", "--json"])
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    own_computers(&status)
}

/// The online computers of the same Tailscale user; shared and foreign nodes are left out.
fn own_computers(status: &Value) -> Vec<String> {
    let me = &status["Self"]["UserID"];
    status["Peer"]
        .as_object()
        .into_iter()
        .flat_map(|peers| peers.values())
        .filter(|p| !me.is_null() && p["UserID"] == *me && p["ShareeNode"] != true)
        .filter(|p| p["Online"] == true && p["OS"] != "iOS" && p["OS"] != "android")
        .filter_map(|p| p["TailscaleIPs"][0].as_str())
        .map(|ip| format!("{ip}:{PORT}"))
        .collect()
}

fn tailscale_address() -> Result<std::net::SocketAddr, String> {
    if let Some(bind) = std::env::var("SHELLRUNNER_REMOTE_BIND")
        .ok()
        .filter(|_| cfg!(debug_assertions))
    {
        return bind
            .parse()
            .or_else(|_| bind.parse().map(|ip| std::net::SocketAddr::new(ip, 0)))
            .map_err(|_| "Invalid address".to_string());
    }
    tailscale(&["ip", "-4"])
        .and_then(|out| out.lines().next()?.trim().parse().ok())
        .map(|ip| std::net::SocketAddr::new(ip, PORT))
        .ok_or_else(|| "Tailscale is not running on this computer".to_string())
}

/// Keeps the computer from sleeping until dropped.
struct Awake {
    #[cfg(windows)]
    _stop: std::sync::mpsc::Sender<()>,
    #[cfg(unix)]
    child: Option<std::process::Child>,
}

#[cfg(windows)]
fn keep_awake() -> Awake {
    use windows_sys::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
    };
    let (stop, rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        let _ = rx.recv();
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    });
    Awake { _stop: stop }
}

#[cfg(unix)]
fn keep_awake() -> Awake {
    Awake {
        child: std::process::Command::new("caffeinate")
            .args(["-i", "-w", &std::process::id().to_string()])
            .spawn()
            .ok(),
    }
}

#[cfg(unix)]
impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(c) = self.child.as_mut() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Browsers send an Origin header; the app does not.
#[allow(clippy::result_large_err)]
fn no_web_pages(req: &Request, res: Response) -> Result<Response, ErrorResponse> {
    if req.headers().contains_key("origin") {
        let mut no = ErrorResponse::new(None);
        *no.status_mut() = tokio_tungstenite::tungstenite::http::StatusCode::FORBIDDEN;
        return Err(no);
    }
    Ok(res)
}

async fn serve_client(stream: tokio::net::TcpStream, tx: Sender<Msg>) {
    let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(stream, no_web_pages).await else {
        return;
    };
    let client = next_client();
    let (out, mut queued) = tokio::sync::mpsc::unbounded_channel::<Frame>();
    let connect = Msg::Connect {
        client,
        out,
        remote: true,
    };
    if tx.send(connect).is_err() {
        return;
    }
    let mut patience = Duration::from_secs(30);
    let mut heard = Instant::now();
    let mut beat = tokio::time::interval(Duration::from_secs(2));
    loop {
        tokio::select! {
            _ = beat.tick() => {
                if heard.elapsed() > patience
                    || ws.send(Message::Ping(Default::default())).await.is_err()
                {
                    break;
                }
            }
            frame = queued.recv() => {
                let message = match frame {
                    Some(Frame::Json(v)) => Message::text(v.to_string()),
                    Some(output) => Message::binary(output.encode().split_off(1)),
                    None => break,
                };
                let began = Instant::now();
                if ws.send(message).await.is_err() {
                    break;
                }
                heard += began.elapsed();
            }
            incoming = ws.next() => {
                let Some(Ok(message)) = incoming else { break };
                heard = Instant::now();
                if let Message::Text(text) = message {
                    let Ok(message) = serde_json::from_str::<Value>(text.as_str()) else {
                        continue;
                    };
                    if message["method"] == "hello" && message["params"]["kind"] == "computer" {
                        patience = Duration::from_secs(6);
                    }
                    if tx.send(Msg::Request { client, message }).is_err() {
                        break;
                    }
                }
            }
        }
    }
    let _ = tx.send(Msg::Disconnect(client));
    let _ = ws.close(None).await;
    // Reads on until the other side closes: closing with unread data would lose the last answer.
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        while matches!(ws.next().await, Some(Ok(_))) {}
    })
    .await;
}

impl Core {
    pub(super) fn start_remote(&mut self) {
        self.stop_remote();
        let result = tailscale_address().and_then(|bind| {
            let listener = std::net::TcpListener::bind(bind).map_err(|e| e.to_string())?;
            listener.set_nonblocking(true).map_err(|e| e.to_string())?;
            let address = listener.local_addr().map_err(|e| e.to_string())?;
            let _guard = self.runtime.enter();
            let listener =
                tokio::net::TcpListener::from_std(listener).map_err(|e| e.to_string())?;
            let tx = self.tx.clone();
            let task = self.runtime.spawn(async move {
                loop {
                    match listener.accept().await {
                        Ok((stream, _)) => drop(tokio::spawn(serve_client(stream, tx.clone()))),
                        Err(_) => tokio::time::sleep(Duration::from_secs(1)).await,
                    }
                }
            });
            Ok((address.to_string(), task))
        });
        match result {
            Ok((address, task)) => {
                self.remote.address = Some(address);
                self.remote.listener = Some(task);
                self.remote.awake = Some(keep_awake());
                self.update_own_entry();
            }
            Err(e) => self.remote.error = Some(e),
        }
        self.state_dirty = true;
    }

    pub(super) fn retry_remote(&mut self) {
        if self.settings.remote && self.remote.listener.is_none() {
            self.start_remote();
        }
    }

    pub(super) fn stop_remote(&mut self) {
        if let Some(task) = self.remote.listener.take() {
            task.abort();
        }
        self.remote.address = None;
        self.remote.error = None;
        self.remote.code = None;
        self.remote.awake = None;
        self.clients.retain(|_, c| !c.remote);
        self.state_dirty = true;
    }

    pub(super) fn remote_state(&self) -> Value {
        json!({
            "enabled": self.settings.remote,
            "address": self.remote.address,
            "error": self.remote.error,
        })
    }

    /// A one-time code and its QR code for a new device.
    pub(super) fn show_code(&mut self) -> Result<Value, String> {
        let address = self.remote.address.clone().ok_or("Remote control is off")?;
        let code = six_digits()?;
        self.remote.wrong_codes = 0;
        self.remote.code = Some((code.clone(), bus::now() + CODE_LIVES));
        let host = self.computer_name();
        let url = pairing_url(&address, &code, &host);
        let qr = qrcode::QrCode::new(url.as_bytes())
            .map_err(|e| e.to_string())?
            .render::<qrcode::render::svg::Color>()
            .min_dimensions(220, 220)
            .build();
        Ok(json!({"address": address, "code": code, "url": url, "qr": qr, "expiresIn": CODE_LIVES}))
    }

    pub(super) fn end_code(&mut self) {
        self.remote.code = None;
    }

    /// Takes a code once; too many wrong ones end it.
    fn use_code(&mut self, code: &str) -> bool {
        let valid = self
            .remote
            .code
            .as_ref()
            .is_some_and(|(c, until)| c == code && bus::now() < *until);
        if valid {
            self.remote.code = None;
        } else {
            self.remote.wrong_codes = self.remote.wrong_codes.saturating_add(1);
            if self.remote.wrong_codes >= CODE_TRIES {
                self.remote.code = None;
            }
        }
        valid
    }

    /// Lets a member in once it signed the challenge it was given, or a new
    /// device with a code.
    pub(super) fn authenticate(&mut self, client: u64, params: &Value) -> Result<Value, String> {
        let (id, out) = match params["id"].as_str() {
            Some(id) => match self.prove(client, id, params)? {
                Some(out) => (id.to_string(), out),
                None => return self.challenge(client),
            },
            None => {
                if !self.use_code(params["code"].as_str().unwrap_or("")) {
                    return Err("This pairing code does not work (any more)".into());
                }
                self.admit(params)?
            }
        };
        let member = self.devices.group.member(&id).is_some();
        if let Some(c) = self.clients.get_mut(&client).filter(|_| member) {
            c.device = Some(id.clone());
        }
        if member {
            self.seen_member(&id);
        }
        Ok(out)
    }

    fn challenge(&mut self, client: u64) -> Result<Value, String> {
        let nonce = secret(32)?;
        if let Some(c) = self.clients.get_mut(&client) {
            c.nonce = Some(nonce.clone());
        }
        Ok(json!({"challenge": nonce}))
    }

    /// The group's list if the signature is the member's, nothing without one.
    fn prove(&mut self, client: u64, id: &str, params: &Value) -> Result<Option<Value>, String> {
        let group = &self.devices.group;
        let to = params["to"].as_str().unwrap_or_default();
        if !to.is_empty() && to != group.me {
            let left = group.left.iter().any(|l| l == to);
            let why = if left {
                super::group::LEFT
            } else {
                super::group::NOT_MEMBER
            };
            return Err(why.into());
        }
        if group.removed.iter().any(|r| r == id) {
            return Err(super::group::REMOVED.into());
        }
        let Some(signature) = params["signature"].as_str() else {
            return Ok(None);
        };
        let now = bus::now();
        self.devices.pending.retain(|_, (_, until)| *until > now);
        let member = self.devices.group.member(id);
        let pending = self.devices.pending.get(id).map(|(m, _)| m);
        let nonce = self.clients.get_mut(&client).and_then(|c| c.nonce.take());
        let proven = member
            .or(pending)
            .filter(|m| m.id != self.devices.group.me)
            .zip(nonce)
            .is_some_and(|(m, nonce)| {
                let greeting = identity::greeting(&self.devices.group.me, id, &nonce);
                identity::verify(&m.key, &greeting, signature)
            });
        if !proven {
            return Err(super::group::NOT_MEMBER.into());
        }
        if let Some((member, _)) = self.devices.pending.remove(id) {
            self.take_in(member);
        }
        let mut out = self.devices.group.roster();
        out["id"] = json!(self.devices.group.me);
        out["name"] = json!(self.computer_name());
        Ok(Some(out))
    }

    pub(super) fn remote_address(&self) -> Option<String> {
        self.remote.address.clone()
    }

    pub(super) fn remote_error(&self) -> String {
        let error = self.remote.error.clone();
        error.unwrap_or_else(|| "Remote control is off".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_computer_name_fits_into_the_pairing_link() {
        assert_eq!(
            pairing_url("100.0.0.1:47615", "012345", "Max’s Mac & Co"),
            "shellrunner://pair?address=100.0.0.1:47615&code=012345&name=Max%E2%80%99s%20Mac%20%26%20Co"
        );
    }

    #[test]
    fn a_code_is_offered_only_to_the_own_computers() {
        let node = |user: u64, ip: &str, extra: Value| {
            let mut node =
                json!({"UserID": user, "Online": true, "OS": "macOS", "TailscaleIPs": [ip]});
            for (key, value) in extra.as_object().into_iter().flatten() {
                node[key] = value.clone();
            }
            node
        };
        let status = json!({"Self": {"UserID": 1}, "Peer": {
            "a": node(1, "100.0.0.1", json!({})),
            "b": node(2, "100.0.0.2", json!({})),
            "c": node(1, "100.0.0.3", json!({"ShareeNode": true})),
            "d": node(1, "100.0.0.4", json!({"Online": false})),
            "e": node(1, "100.0.0.5", json!({"OS": "iOS"})),
            "f": node(1, "100.0.0.6", json!({"OS": "android"})),
        }});
        assert_eq!(own_computers(&status), [format!("100.0.0.1:{PORT}")]);
        assert!(own_computers(&json!({"Peer": {"a": node(1, "100.0.0.1", json!({}))}})).is_empty());
    }
}
