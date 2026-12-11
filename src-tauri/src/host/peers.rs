use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{state_file, Core, Msg};
use crate::bus;
use crate::peers::{Event, Handle, Paired};
use crate::proto::Frame;

/// What may be asked of another computer for one of its terminals or workspaces.
const FORWARDED: [&str; 15] = [
    "term.attach",
    "term.detach",
    "term.input",
    "term.resize",
    "term.send",
    "term.seen",
    "term.text",
    "chat.get",
    "tab.close",
    "tab.new",
    "tab.split",
    "tab.rename",
    "workspace.close",
    "workspace.rename",
    "workspace.create",
];
const IDS: [&str; 3] = ["tab", "workspace", "pane"];
pub(super) const NOT_PAIRED: &str = "This device is not paired";

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Saved {
    id: String,
    name: String,
    address: String,
    token: String,
    last_seen: f64,
    /// The device entry with which that computer uses this one.
    device: String,
    /// What the user calls that computer here, if not by its own name.
    #[serde(default)]
    label: Option<String>,
}

impl Saved {
    fn shown(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.name)
    }
}

pub struct Peer {
    saved: Saved,
    handle: Handle,
    task: tokio::task::JoinHandle<()>,
    online: bool,
    error: Option<String>,
    state: Value,
    /// Paired a moment ago and not yet announced to the windows.
    fresh: bool,
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The id a tab, pane or workspace of another computer has here.
fn here(peer: &str, id: &str) -> String {
    format!("@{peer}/{id}")
}

/// The computer an id belongs to and its id there.
fn there(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix('@')?.split_once('/')
}

fn rename(value: &mut Value, peer: &str) {
    if let Some(id) = value.as_str() {
        *value = json!(here(peer, id));
    }
}

fn rename_node(node: &mut Value, peer: &str) {
    for key in ["id", "active"] {
        if node.get(key).is_some() {
            rename(&mut node[key], peer);
        }
    }
    if let Some(tabs) = node.get_mut("tabs").and_then(Value::as_array_mut) {
        tabs.iter_mut().for_each(|t| rename(t, peer));
    }
    for key in ["a", "b"] {
        if node.get(key).is_some() {
            rename_node(&mut node[key], peer);
        }
    }
}

pub(super) fn computer_name() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(read_computer_name).clone()
}

fn read_computer_name() -> String {
    let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| {
        std::process::Command::new("hostname")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    });
    let name: String = name
        .trim()
        .trim_end_matches(".local")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    if name.is_empty() {
        "computer".into()
    } else {
        name
    }
}

/// The address and code in a pairing link.
fn parse_link(link: &str) -> Result<(String, String), String> {
    let query = link
        .strip_prefix("shellrunner://pair?")
        .ok_or("Enter the 6-digit code the other computer shows")?;
    let field = |name: &str| {
        query
            .split('&')
            .filter_map(|p| p.split_once('='))
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.to_string())
    };
    let address = field("address").ok_or("The link has no address")?;
    let code = field("code").ok_or("The link has no code")?;
    Ok((address, code))
}

fn as_code(input: &str) -> Option<String> {
    let digits: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
}

/// Offers the code to every computer; the one that shows it answers with a token.
async fn find(code: String, back: Option<Value>) -> Result<Paired, String> {
    let addresses = tokio::task::spawn_blocking(super::remote::tailnet_peers)
        .await
        .map_err(|e| e.to_string())?;
    if addresses.is_empty() {
        return Err("No other computer is online in your Tailscale network".into());
    }
    let mut tries = tokio::task::JoinSet::new();
    for address in addresses {
        let (code, back) = (code.clone(), back.clone());
        tries.spawn(async move { crate::peers::pair(address, code, computer_name(), back).await });
    }
    while let Some(done) = tries.join_next().await {
        if let Ok(Ok(found)) = done {
            return Ok(found);
        }
    }
    Err("No computer shows this code (any more)".into())
}

impl Core {
    fn link(&mut self, saved: Saved, fresh: bool) {
        let tx = self.tx.clone();
        let id = saved.id.clone();
        let (handle, task) =
            crate::peers::spawn(&self.runtime, saved.address.clone(), saved.token.clone(), {
                let tx = std::sync::Mutex::new(tx);
                move |event| {
                    let id = id.clone();
                    if let Ok(tx) = tx.lock() {
                        let _ =
                            tx.send(Msg::Run(Box::new(move |core| core.peer_event(&id, event))));
                    }
                }
            });
        self.peers.insert(
            saved.id.clone(),
            Peer {
                saved,
                handle,
                task,
                online: false,
                error: None,
                state: Value::Null,
                fresh,
            },
        );
        self.peers_dirty = true;
    }

    pub(super) fn start_peers(&mut self) {
        let saved: Vec<Saved> = bus::read_json(&state_file("peers.json")).unwrap_or_default();
        for peer in saved {
            self.link(peer, false);
        }
    }

    fn save_peers(&self) {
        let saved: Vec<&Saved> = self.peers.values().map(|p| &p.saved).collect();
        let _ = bus::write_json(&state_file("peers.json"), &saved);
    }

    /// Pairs with the computer that showed the code; answers once that worked.
    pub(super) fn add_peer(
        &mut self,
        client: u64,
        request: Value,
        input: &str,
    ) -> Result<(), String> {
        let input = input.trim();
        let target = match as_code(input) {
            Some(code) => (None, code),
            None => {
                let (address, code) = parse_link(input)?;
                (Some(address), code)
            }
        };
        let before = (self.settings.remote, self.settings.sync);
        self.settings.remote = true;
        self.settings.sync = true;
        self.save_settings();
        if self.remote_address().is_none() {
            self.start_remote();
        }
        let (device, secret) = self.add_device("computer", "computer")?;
        let back = self
            .remote_address()
            .map(|address| json!({"address": address, "token": secret}));
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let paired = match target {
                (None, code) => find(code, back).await,
                (Some(address), code) => {
                    crate::peers::pair(address, code, computer_name(), back).await
                }
            };
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                let result = match paired {
                    Ok(other) => core.paired_with(other, device),
                    Err(error) => {
                        core.revoke(&device);
                        core.restore_access(before);
                        Err(error)
                    }
                };
                core.answer(client, request, result);
            })));
        });
        Ok(())
    }

    fn restore_access(&mut self, (remote, sync): (bool, bool)) {
        self.settings.remote = remote;
        self.settings.sync = sync;
        self.save_settings();
        if !remote {
            self.stop_remote();
        }
    }

    fn paired_with(&mut self, other: Paired, device: String) -> Result<Value, String> {
        let device = if other.both {
            self.rename_device(&device, &other.name);
            device
        } else {
            self.revoke(&device);
            String::new()
        };
        self.paired(other.address, other.name, other.token, device)
    }

    /// Takes the way back from the computer that just entered the code shown here.
    pub(super) fn pair_back(&mut self, client: u64, params: &Value) -> Result<Value, String> {
        let (device, name) = self.coded_computer(client).ok_or("Enter a code first")?;
        let field = |key: &str| params[key].as_str().ok_or("The way back is incomplete");
        let (address, token) = (field("address")?.to_owned(), field("token")?.to_owned());
        self.settings.sync = true;
        self.save_settings();
        self.paired(address, name, token, device)
    }

    fn paired(
        &mut self,
        address: String,
        name: String,
        token: String,
        device: String,
    ) -> Result<Value, String> {
        let old: Vec<String> = self
            .peers
            .values()
            .filter(|p| p.saved.address == address)
            .map(|p| p.saved.id.clone())
            .collect();
        let mut label = None;
        for id in old {
            label = label.or_else(|| self.peers.get(&id).and_then(|p| p.saved.label.clone()));
            let replaced = self.peers.get(&id).map(|p| p.saved.device.clone());
            self.remove_peer(&id);
            if let Some(replaced) = replaced.filter(|d| !d.is_empty() && *d != device) {
                self.revoke(&replaced);
            }
        }
        if !device.is_empty() {
            let linked: Vec<String> = self.linked_devices().chain([device.clone()]).collect();
            self.revoke_stale_computers(&name, &linked);
        }
        let id = super::remote::secret(6)?;
        let saved = Saved {
            id: id.clone(),
            name,
            address,
            token,
            last_seen: bus::now(),
            device,
            label,
        };
        if let Some(label) = saved.label.clone() {
            self.label_device(&saved.device, Some(label));
        }
        self.link(saved, true);
        self.save_peers();
        Ok(json!({"peer": id}))
    }

    pub(super) fn linked_devices(&self) -> impl Iterator<Item = String> + '_ {
        self.peers
            .values()
            .map(|p| p.saved.device.clone())
            .filter(|d| !d.is_empty())
    }

    /// Names a paired computer here, in both directions of the pairing.
    pub(super) fn rename_peer(&mut self, id: &str, name: &str) -> Result<(), String> {
        let peer = self.peers.get_mut(id).ok_or("No such computer")?;
        peer.saved.label = super::remote::label(name, &peer.saved.name);
        let (device, label) = (peer.saved.device.clone(), peer.saved.label.clone());
        self.label_device(&device, label);
        self.save_peers();
        self.state_dirty = true;
        Ok(())
    }

    /// Ends both directions of the pairing with a computer.
    pub(super) fn forget_peer(&mut self, id: &str) {
        let device = self.peers.get(id).map(|p| p.saved.device.clone());
        self.remove_peer(id);
        if let Some(device) = device.filter(|d| !d.is_empty()) {
            self.revoke(&device);
        }
    }

    pub(super) fn forget_device(&mut self, device: &str) {
        let peers: Vec<String> = self
            .peers
            .values()
            .filter(|p| p.saved.device == device)
            .map(|p| p.saved.id.clone())
            .collect();
        peers.iter().for_each(|id| self.remove_peer(id));
        self.revoke(device);
    }

    pub(super) fn online_links(&self) -> Vec<(String, Handle)> {
        self.peers
            .values()
            .filter(|p| p.online)
            .map(|p| (p.saved.id.clone(), p.handle.clone()))
            .collect()
    }

    pub(super) fn remove_peer(&mut self, id: &str) {
        let _ = std::fs::remove_file(state_file("sync").join(format!("{id}.json")));
        self.peers.remove(id);
        self.drop_attachments(id);
        self.save_peers();
        self.peers_dirty = true;
    }

    fn drop_attachments(&mut self, peer: &str) {
        let prefix = here(peer, "");
        for c in self.clients.values_mut() {
            c.attached.retain(|t| !t.starts_with(&prefix));
        }
    }

    /// Lets go of the other computers' terminals that only this client showed.
    pub(super) fn leave_peers(&mut self, client: u64) {
        let Some(c) = self.clients.get_mut(&client) else {
            return;
        };
        let shown: Vec<String> = c
            .attached
            .iter()
            .filter(|t| there(t).is_some())
            .cloned()
            .collect();
        c.attached.retain(|t| there(t).is_none());
        for tab in shown {
            if self.clients.values().any(|c| c.attached.contains(&tab)) {
                continue;
            }
            let Some((id, theirs)) = there(&tab) else {
                continue;
            };
            if let Some(peer) = self.peers.get(id) {
                drop(peer.handle.request("term.detach", json!({"tab": theirs})));
            }
        }
    }

    /// An event for the windows of this computer.
    pub(super) fn tell_windows(&self, name: &str, data: Value) {
        let frame = Frame::Json(json!({"event": name, "data": data}));
        for c in self.clients.values().filter(|c| c.greeted && !c.remote) {
            let _ = c.out.send(frame.clone());
        }
    }

    fn peer_event(&mut self, id: &str, event: Event) {
        let Some(peer) = self.peers.get_mut(id) else {
            return;
        };
        match event {
            Event::Online => {
                peer.online = true;
                peer.error = None;
                peer.saved.last_seen = bus::now();
                self.peers_dirty = true;
                let linked = std::mem::take(&mut peer.fresh)
                    .then(|| json!({"peer": peer.saved.id, "name": peer.saved.shown()}));
                if let Some(data) = linked {
                    self.tell_windows("linked", data);
                }
                self.sync_now(None);
            }
            Event::Offline(why) => {
                if why == NOT_PAIRED && !peer.saved.device.is_empty() {
                    return self.forget_peer(id);
                }
                if !peer.online && peer.error.as_deref() == Some(&why) {
                    return;
                }
                if peer.online {
                    peer.saved.last_seen = bus::now();
                }
                peer.online = false;
                peer.error = Some(why);
                peer.state = Value::Null;
                self.drop_attachments(id);
                self.save_peers();
                self.peers_dirty = true;
            }
            Event::Output { tab, data } => {
                let tab = here(id, &tab);
                let frame = Frame::Output {
                    tab: tab.clone(),
                    data,
                };
                for c in self.clients.values() {
                    if c.attached.contains(&tab) {
                        let _ = c.out.send(frame.clone());
                    }
                }
            }
            Event::Json(mut message) => {
                let name = message["event"].as_str().unwrap_or("").to_string();
                let mut data = message["data"].take();
                match name.as_str() {
                    "resized" => {
                        rename(&mut data["tab"], id);
                        let frame = Frame::Json(json!({"event": name, "data": data}));
                        for c in self.clients.values() {
                            if data["tab"].as_str().is_some_and(|t| c.attached.contains(t)) {
                                let _ = c.out.send(frame.clone());
                            }
                        }
                    }
                    "state" => {
                        peer.state = data;
                        self.peers_dirty = true;
                    }
                    "notify" | "message" | "delivered" => {
                        if data["tab"].is_string() {
                            rename(&mut data["tab"], id);
                        }
                        if name == "notify" {
                            let title = data["title"].as_str().unwrap_or("shellrunner");
                            data["title"] = json!(format!("{title} · {}", peer.saved.shown()));
                        }
                        self.tell_windows(&name, data);
                    }
                    _ => {}
                }
            }
        }
    }

    /// Adds the paired computers and their terminals to the state of this window.
    pub(super) fn add_peers(&self, state: &mut Value) {
        let mut peers: Vec<&Peer> = self.peers.values().collect();
        peers.sort_by(|a, b| (a.saved.shown(), &a.saved.id).cmp(&(b.saved.shown(), &b.saved.id)));
        let mut out = Vec::new();
        for peer in peers {
            let id = &peer.saved.id;
            let mut workspaces = peer.state["workspaces"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            for w in &mut workspaces {
                rename(&mut w["id"], id);
                rename_node(&mut w["root"], id);
            }
            if let Some(tabs) = peer.state["tabs"].as_object() {
                for (tab, value) in tabs {
                    let mut value = value.clone();
                    value["peer"] = json!(id);
                    state["tabs"][here(id, tab)] = value;
                }
            }
            out.push(json!({
                "id": id,
                "name": peer.saved.shown(),
                "online": peer.online,
                "windows": !peer.state["home"].as_str().is_some_and(|h| h.starts_with('/')),
                "lastSeen": peer.saved.last_seen,
                "error": peer.error,
                "workspaces": workspaces,
            }));
        }
        state["peers"] = Value::Array(out);
        state["computer"] = json!(computer_name());
    }

    /// Answers a request about another computer's terminal, now or once that
    /// computer did. `false` if the request is about this computer.
    pub(super) fn forward(&mut self, client: u64, request: &Value) -> Result<bool, String> {
        let method = request["method"].as_str().unwrap_or("");
        let params = &request["params"];
        let named = IDS
            .iter()
            .find_map(|k| params[*k].as_str().and_then(there).map(|(p, _)| p));
        let asked = (method == "workspace.create")
            .then(|| params["peer"].as_str())
            .flatten();
        let Some(id) = named.or(asked).map(str::to_owned) else {
            return Ok(false);
        };
        let tab = params["tab"].as_str().filter(|t| there(t).is_some());
        if method == "focus" {
            if let Some(c) = self.clients.get_mut(&client) {
                c.focus = tab.map(str::to_owned);
            }
            if let (Some(peer), Some((_, theirs))) = (self.peers.get(&id), tab.and_then(there)) {
                drop(peer.handle.request("term.seen", json!({"tab": theirs})));
            }
            self.answer(client, request.clone(), Ok(Value::Null));
            return Ok(true);
        }
        if !FORWARDED.contains(&method) {
            return Err("Only that computer can do this".into());
        }
        if let (Some(tab), Some(c)) = (tab, self.clients.get_mut(&client)) {
            match method {
                "term.attach" => drop(c.attached.insert(tab.to_string())),
                "term.detach" => drop(c.attached.remove(tab)),
                _ => {}
            }
        }
        if method == "term.detach"
            && tab.is_some_and(|tab| self.clients.values().any(|c| c.attached.contains(tab)))
        {
            self.answer(client, request.clone(), Ok(Value::Null));
            return Ok(true);
        }
        let peer = self
            .peers
            .get(&id)
            .filter(|p| p.online)
            .ok_or("That computer is not reachable")?;
        let mut sent = params.clone();
        for key in IDS {
            if let Some((_, theirs)) = params[key].as_str().and_then(there) {
                sent[key] = json!(theirs);
            }
        }
        if let Some(fields) = sent.as_object_mut() {
            fields.remove("peer");
        }
        let answer = peer.handle.request(method, sent);
        let tx = self.tx.clone();
        let request = request.clone();
        self.runtime.spawn(async move {
            let mut result = answer
                .await
                .unwrap_or_else(|_| Err("That computer is not reachable".into()));
            if let Ok(ok) = &mut result {
                for key in ["tab", "workspace"] {
                    if ok.get(key).is_some_and(Value::is_string) {
                        rename(&mut ok[key], &id);
                    }
                }
            }
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.answer(client, request, result);
            })));
        });
        Ok(true)
    }
}
