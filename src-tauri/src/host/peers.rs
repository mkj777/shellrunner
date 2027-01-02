use serde_json::{json, Value};
use std::collections::HashSet;

use super::group::{LEFT, REMOVED};
use super::{state_file, Core, Msg};
use crate::peers::{Event, Handle};
use crate::proto::Frame;

/// What may be asked of another computer for one of its terminals or workspaces.
const FORWARDED: [&str; 16] = [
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
    "workspace.close_alone",
    "workspace.rename",
    "workspace.create",
];
const IDS: [&str; 3] = ["tab", "workspace", "pane"];

/// The link to another computer of the group.
pub struct Peer {
    address: String,
    handle: Handle,
    task: tokio::task::JoinHandle<()>,
    online: bool,
    error: Option<String>,
    state: Value,
    /// The logins it shares limits for.
    shares: HashSet<String>,
}

impl Peer {
    pub(super) fn online(&self) -> bool {
        self.online
    }

    pub(super) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The pull requests whose agents that computer tells of red checks.
    pub(super) fn answered(&self) -> impl Iterator<Item = &str> {
        answered_in(&self.state)
    }

    /// Its workspace whose agent works on the pull request at `url`.
    pub(super) fn workspace_for(&self, url: &str) -> Option<&Value> {
        let of = |w: &&Value| {
            let answers = w["answersFor"].as_array().into_iter().flatten();
            w["pullRequest"]["url"] == url || answers.into_iter().any(|u| u == url)
        };
        self.state["workspaces"].as_array()?.iter().find(of)
    }

    /// Those it has told an agent to solve the conflict of (`solving`) or left to the user
    /// (`gaveUp`).
    pub(super) fn conflicts(&self, key: &str) -> impl Iterator<Item = &str> {
        let urls = self.state["conflicts"][key].as_array();
        urls.into_iter().flatten().filter_map(Value::as_str)
    }
}

/// Those of its agents, and those it starts a fresh agent for.
fn answered_in(state: &Value) -> impl Iterator<Item = &str> {
    let workspaces = state["workspaces"].as_array().into_iter().flatten();
    let gone = state["answersFor"].as_array().into_iter().flatten();
    workspaces
        .flat_map(|w| w["answersFor"].as_array().into_iter().flatten())
        .chain(gone)
        .filter_map(Value::as_str)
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

/// The operating system of this computer, by the name the windows know it.
pub(super) fn own_system() -> Option<&'static str> {
    match std::env::consts::OS {
        "macos" => Some("macOS"),
        "windows" => Some("Windows"),
        _ => None,
    }
}

/// The operating system of the computer that sent `state`; an earlier version tells it only by
/// its home folder.
fn system_in(state: &Value) -> Option<&'static str> {
    if let Some(said) = state.get("system") {
        let known = ["macOS", "Windows"];
        return known.into_iter().find(|name| said == name);
    }
    match state["home"].as_str()? {
        "" => None,
        home if home.starts_with('/') => Some("macOS"),
        _ => Some("Windows"),
    }
}

pub(crate) fn system_name() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(read_computer_name).clone()
}

fn read_computer_name() -> String {
    let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| {
        crate::proc::command("hostname")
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

impl Core {
    /// What the user calls this computer.
    pub(super) fn computer_name(&self) -> String {
        match self.settings.computer_name.as_str() {
            "" => system_name(),
            name => name.to_string(),
        }
    }

    fn link(&mut self, id: &str, address: String) {
        let tx = std::sync::Mutex::new(self.tx.clone());
        let member = id.to_string();
        let group = &self.devices.group;
        let (handle, task) = crate::peers::spawn(
            &self.runtime,
            address.clone(),
            crate::peers::Login {
                me: group.me.clone(),
                secret: group.secret.clone(),
                to: member.clone(),
            },
            move |event| {
                let id = member.clone();
                if let Ok(tx) = tx.lock() {
                    let _ = tx.send(Msg::Run(Box::new(move |core| core.peer_event(&id, event))));
                }
            },
        );
        self.peers.insert(
            id.to_string(),
            Peer {
                address,
                handle,
                task,
                online: false,
                error: None,
                state: Value::Null,
                shares: HashSet::new(),
            },
        );
        self.peers_dirty = true;
    }

    /// Another computer that is online and sent `state`.
    #[cfg(test)]
    pub(super) fn put_peer(&mut self, id: &str, state: Value) {
        self.link(id, String::new());
        let peer = self.peers.get_mut(id).unwrap();
        (peer.online, peer.state) = (true, state);
    }

    /// Keeps one link to every other computer of the group, and no other.
    pub(super) fn link_members(&mut self) {
        let group = &self.devices.group;
        let wanted: Vec<(String, String)> = group
            .members
            .iter()
            .filter(|m| m.id != group.me && m.computer() && !m.address.is_empty())
            .map(|m| (m.id.clone(), m.address.clone()))
            .collect();
        let gone: Vec<String> = self
            .peers
            .keys()
            .filter(|id| !wanted.iter().any(|(w, _)| w == *id))
            .cloned()
            .collect();
        for id in gone {
            let _ = std::fs::remove_file(state_file("sync").join(format!("{id}.json")));
            self.unlink(&id);
        }
        for (id, address) in wanted {
            if self.peers.get(&id).is_none_or(|p| p.address != address) {
                self.unlink(&id);
                self.link(&id, address);
            }
        }
    }

    fn unlink(&mut self, id: &str) {
        if self.peers.remove(id).is_some() {
            self.drop_attachments(id);
            self.peers_dirty = true;
        }
    }

    pub(super) fn drop_links(&mut self) {
        let ids: Vec<String> = self.peers.keys().cloned().collect();
        ids.iter().for_each(|id| self.unlink(id));
    }

    /// Has the windows say that a computer is connected, once it is.
    pub(super) fn announce(&mut self, id: &str) {
        self.announced.insert(id.to_string());
    }

    /// Whether a computer of the group sends the state of a shellrunner with chef sessions.
    pub(super) fn peer_runs_older(&self, id: &str) -> bool {
        self.peers
            .get(id)
            .is_some_and(|p| p.state.get("chef").is_some())
    }

    pub(super) fn online_links(&self) -> Vec<(String, Handle)> {
        self.peers
            .iter()
            .filter(|(_, p)| p.online)
            .map(|(id, p)| (id.clone(), p.handle.clone()))
            .collect()
    }

    pub(super) fn set_shares(&mut self, id: &str, shares: HashSet<String>) {
        if let Some(peer) = self.peers.get_mut(id) {
            peer.shares = shares;
        }
    }

    /// The computers that are online and share the limits of a login.
    pub(super) fn links_sharing(&self, owner: &str) -> Vec<(String, Handle)> {
        let mut links = self.online_links();
        links.retain(|(id, _)| self.peers.get(id).is_some_and(|p| p.shares.contains(owner)));
        links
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
                let link = peer.handle.clone();
                self.seen_member(id);
                self.peers_dirty = true;
                self.send_roster(link.clone());
                self.sync_limits(vec![(id.to_string(), link)]);
                if self.announced.remove(id) {
                    let data = json!({"peer": id, "name": self.member_name(id)});
                    self.tell_windows("linked", data);
                }
                self.sync_now(None);
            }
            Event::Offline(why) => {
                if why == REMOVED {
                    return self.clear_group();
                }
                if why == LEFT {
                    return self.member_left(id);
                }
                if !peer.online && peer.error.as_deref() == Some(&why) {
                    return;
                }
                let was_online = peer.online;
                peer.online = false;
                peer.error = Some(why);
                peer.state = Value::Null;
                peer.shares.clear();
                self.drop_attachments(id);
                if was_online {
                    self.seen_member(id);
                }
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
                let shown = self.member_name(id);
                let Some(peer) = self.peers.get_mut(id) else {
                    return;
                };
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
                        if let Some(system) = system_in(&data) {
                            self.devices.keep_system(id, system);
                        }
                        peer.state = data;
                        self.peers_dirty = true;
                    }
                    "notify" => {
                        if data["tab"].is_string() {
                            rename(&mut data["tab"], id);
                        }
                        if name == "notify" {
                            let title = data["title"].as_str().unwrap_or("shellrunner");
                            data["title"] = json!(format!("{title} · {shown}"));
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
        let mut peers: Vec<(String, &String, &Peer)> = self
            .peers
            .iter()
            .map(|(id, p)| (self.member_name(id), id, p))
            .collect();
        peers.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
        let mut out = Vec::new();
        for (name, id, peer) in peers {
            let mut workspaces = peer.state["workspaces"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            for w in &mut workspaces {
                rename(&mut w["id"], id);
                rename(&mut w["parent"], id);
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
                "name": name,
                "system": self.devices.known.get(id).and_then(|k| k.system.as_ref()),
                "online": peer.online,
                "windows": !peer.state["home"].as_str().is_some_and(|h| h.starts_with('/')),
                "lastSeen": self.devices.known.get(id).map_or(0.0, |k| k.last_seen),
                "error": peer.error,
                "workspaces": workspaces,
            }));
        }
        state["peers"] = Value::Array(out);
        state["computer"] = json!(self.computer_name());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_answers_for_pull_requests_with_and_without_an_agent() {
        let state = json!({"workspaces": [{"answersFor": ["a"]}, {}], "answersFor": ["b"]});
        assert_eq!(answered_in(&state).collect::<Vec<_>>(), ["a", "b"]);
        let older = json!({"workspaces": [{"answersFor": ["a"]}]});
        assert_eq!(answered_in(&older).collect::<Vec<_>>(), ["a"]);
    }

    #[test]
    fn the_system_is_what_a_computer_says_or_its_home_folder_shows() {
        for (state, system) in [
            (
                json!({"system": "macOS", "home": "/Users/a"}),
                Some("macOS"),
            ),
            (json!({"system": null, "home": "/home/a"}), None),
            (json!({"system": "Plan 9", "home": "/usr/a"}), None),
            (json!({"home": "/Users/a"}), Some("macOS")),
            (json!({"home": "C:\\Users\\a"}), Some("Windows")),
            (json!({"home": ""}), None),
            (json!({}), None),
        ] {
            assert_eq!(system_in(&state), system, "{state}");
        }
    }
}
