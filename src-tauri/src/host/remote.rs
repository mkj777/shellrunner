use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::Message;

use super::{server::next_client, state_file, Core, Msg};
use crate::bus;
use crate::proto::Frame;

const PORT: u16 = 47615;
const CODE_LIVES: f64 = 300.0;
const CODE_TRIES: u8 = 5;

/// The name the user typed, unless it is empty or the device's own.
pub(super) fn label(typed: &str, own: &str) -> Option<String> {
    let typed: String = typed.trim().chars().take(60).collect();
    (!typed.is_empty() && typed != own).then_some(typed)
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: String,
    hash: String,
    pub last_used: f64,
    #[serde(default)]
    label: Option<String>,
}

#[derive(Default)]
pub struct Remote {
    devices: Vec<Device>,
    code: Option<(String, f64)>,
    wrong_codes: u8,
    address: Option<String>,
    error: Option<String>,
    listener: Option<tokio::task::JoinHandle<()>>,
    awake: Option<Awake>,
}

impl Remote {
    pub fn load() -> Remote {
        Remote {
            devices: bus::read_json(&state_file("devices.json")).unwrap_or_default(),
            ..Default::default()
        }
    }

    fn store(&self) {
        let _ = bus::write_json(&state_file("devices.json"), &self.devices);
    }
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

fn hash(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn tailscale(args: &[&str]) -> Option<String> {
    let exe = if cfg!(windows) {
        crate::shells::on_path("tailscale.exe")
            .unwrap_or_else(|| r"C:\Program Files\Tailscale\tailscale.exe".into())
    } else {
        crate::shells::on_path("tailscale")
            .unwrap_or_else(|| "/Applications/Tailscale.app/Contents/MacOS/Tailscale".into())
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok().filter(|o| o.status.success())?;
    String::from_utf8(out.stdout).ok()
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
        .filter(|p| p["Online"] == true && p["OS"] != "iOS")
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
    let _ = ws.close(None).await;
    let _ = tx.send(Msg::Disconnect(client));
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
    pub(super) fn pair(&mut self) -> Result<Value, String> {
        let address = self.remote.address.clone().ok_or("Remote access is off")?;
        let code = six_digits()?;
        self.remote.wrong_codes = 0;
        self.remote.code = Some((code.clone(), bus::now() + CODE_LIVES));
        let host = super::peers::computer_name();
        let url = format!("shellrunner://pair?address={address}&code={code}&name={host}");
        let qr = qrcode::QrCode::new(url.as_bytes())
            .map_err(|e| e.to_string())?
            .render::<qrcode::render::svg::Color>()
            .min_dimensions(220, 220)
            .build();
        Ok(json!({"address": address, "code": code, "url": url, "qr": qr, "expiresIn": CODE_LIVES}))
    }

    /// Lets a phone in with its token, or with a pairing code for a new one.
    pub(super) fn authenticate(&mut self, client: u64, params: &Value) -> Result<Value, String> {
        let now = bus::now();
        let mut token = None;
        let device = if let Some(given) = params["token"].as_str() {
            let hashed = hash(given);
            self.remote
                .devices
                .iter_mut()
                .find(|d| d.hash == hashed)
                .ok_or(super::peers::NOT_PAIRED)?
        } else {
            let code = params["code"].as_str().unwrap_or("");
            let valid = self
                .remote
                .code
                .as_ref()
                .is_some_and(|(c, until)| c == code && now < *until);
            if !valid {
                self.remote.wrong_codes = self.remote.wrong_codes.saturating_add(1);
                if self.remote.wrong_codes >= CODE_TRIES {
                    self.remote.code = None;
                }
                return Err("This pairing code does not work (any more)".into());
            }
            self.remote.code = None;
            let name: String = params["name"]
                .as_str()
                .unwrap_or("Phone")
                .chars()
                .filter(|c| !c.is_control())
                .take(60)
                .collect();
            let kind = match params["kind"].as_str() {
                Some("computer") => "computer",
                _ => "phone",
            };
            let (id, fresh) = self.add_device(&name, kind)?;
            token = Some(fresh);
            if let Some(c) = self.clients.get_mut(&client) {
                c.coded = true;
            }
            self.tell_windows("paired", json!({"name": name, "kind": kind}));
            self.remote
                .devices
                .iter_mut()
                .find(|d| d.id == id)
                .ok_or("No device")?
        };
        device.last_used = now;
        let id = device.id.clone();
        self.remote.store();
        if let Some(c) = self.clients.get_mut(&client) {
            c.device = Some(id);
        }
        self.state_dirty = true;
        Ok(json!({"token": token, "name": super::peers::computer_name()}))
    }

    /// Registers a device and returns its id and the token it gets in with.
    pub(super) fn add_device(
        &mut self,
        name: &str,
        kind: &str,
    ) -> Result<(String, String), String> {
        let (id, token) = (secret(8)?, secret(32)?);
        self.remote.devices.push(Device {
            id: id.clone(),
            name: name.into(),
            kind: kind.into(),
            hash: hash(&token),
            last_used: bus::now(),
            label: None,
        });
        self.remote.store();
        self.state_dirty = true;
        Ok((id, token))
    }

    pub(super) fn rename_device(&mut self, id: &str, name: &str) {
        if let Some(d) = self.remote.devices.iter_mut().find(|d| d.id == id) {
            d.name = name.into();
            self.remote.store();
            self.state_dirty = true;
        }
    }

    /// Names a device in the lists here; its own name stays for pairing again.
    pub(super) fn label_device(&mut self, id: &str, label: Option<String>) -> bool {
        let Some(d) = self.remote.devices.iter_mut().find(|d| d.id == id) else {
            return false;
        };
        d.label = label;
        self.remote.store();
        self.state_dirty = true;
        true
    }

    pub(super) fn name_device(&mut self, id: &str, name: &str) -> Result<(), String> {
        let device = self.remote.devices.iter().find(|d| d.id == id);
        let label = label(name, &device.ok_or("No such device")?.name);
        self.label_device(id, label);
        Ok(())
    }

    /// Id and name of the computer that just came in with a code; only once.
    pub(super) fn coded_computer(&mut self, client: u64) -> Option<(String, String)> {
        let c = self.clients.get_mut(&client)?;
        if !std::mem::take(&mut c.coded) {
            return None;
        }
        let id = c.device.clone()?;
        let device = self.remote.devices.iter().find(|d| d.id == id)?;
        (device.kind == "computer").then(|| (id, device.name.clone()))
    }

    /// Drops what an earlier pairing of the same computer left behind.
    pub(super) fn revoke_stale_computers(&mut self, name: &str, keep: &[String]) {
        let stale: Vec<String> = self
            .remote
            .devices
            .iter()
            .filter(|d| d.kind == "computer" && d.name == name && !keep.contains(&d.id))
            .map(|d| d.id.clone())
            .collect();
        stale.iter().for_each(|id| self.revoke(id));
    }

    pub(super) fn remote_address(&self) -> Option<String> {
        self.remote.address.clone()
    }

    pub(super) fn devices(&self) -> Value {
        let linked: Vec<String> = self.linked_devices().collect();
        self.remote
            .devices
            .iter()
            .map(|d| {
                let online = self
                    .clients
                    .values()
                    .any(|c| c.device.as_deref() == Some(d.id.as_str()));
                json!({"id": d.id, "name": d.label.as_ref().unwrap_or(&d.name), "kind": d.kind, "online": online,
                    "lastUsed": d.last_used, "linked": linked.contains(&d.id)})
            })
            .collect()
    }

    pub(super) fn is_computer_device(&self, id: &str) -> bool {
        self.remote
            .devices
            .iter()
            .any(|d| d.id == id && d.kind == "computer")
    }

    /// Notes when a device was last there.
    pub(super) fn left(&mut self, device: Option<String>) {
        let Some(id) = device else {
            return;
        };
        if let Some(d) = self.remote.devices.iter_mut().find(|d| d.id == id) {
            d.last_used = bus::now();
            self.remote.store();
        }
        self.state_dirty = true;
    }

    /// Forgets a device and cuts its connections.
    pub(super) fn revoke(&mut self, device: &str) {
        self.remote.devices.retain(|d| d.id != device);
        self.remote.store();
        self.state_dirty = true;
        self.clients
            .retain(|_, c| c.device.as_deref() != Some(device));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        }});
        assert_eq!(own_computers(&status), [format!("100.0.0.1:{PORT}")]);
        assert!(own_computers(&json!({"Peer": {"a": node(1, "100.0.0.1", json!({}))}})).is_empty());
    }
}
