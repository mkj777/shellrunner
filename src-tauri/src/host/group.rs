//! The own devices: who is a member, joining, leaving and keeping the list the same everywhere.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

use super::{state_file, Core, Msg};
use crate::{bus, identity};

pub(super) const NOT_MEMBER: &str = "This device is not paired";
pub(super) const REMOVED: &str = "This device was removed from the group";
pub(super) const LEFT: &str = "This computer left the group";
/// How long a computer that entered a code has to prove its key.
const PENDING: f64 = 300.0;

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// Where a computer listens; empty for a phone.
    pub address: String,
    /// The public key this device proves itself with.
    pub key: String,
    /// Counts the changes the device made to its own entry.
    pub rev: u64,
    /// The device's signature of this entry.
    pub sig: String,
}

impl Member {
    pub fn computer(&self) -> bool {
        self.kind == "computer"
    }

    fn signed_text(&self) -> String {
        identity::entry(
            &self.id,
            &self.kind,
            &self.key,
            self.rev,
            &self.address,
            &self.name,
        )
    }

    /// The entry signed with the private key of its device.
    pub(super) fn signed(mut self, secret: &str) -> Member {
        self.sig = identity::sign(secret, &self.signed_text()).unwrap_or_default();
        self
    }

    /// The entry as another device sent it, if its own device signed it.
    fn checked(self) -> Option<Member> {
        let address =
            self.address.is_empty() || self.address.parse::<std::net::SocketAddr>().is_ok();
        let kind = self.kind == "computer" || self.kind == "phone";
        let name = self.name.chars().count() <= 60 && !self.name.chars().any(char::is_control);
        (address
            && kind
            && name
            && self.id == identity::id(&self.key)
            && identity::verify(&self.key, &self.signed_text(), &self.sig))
        .then_some(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Group {
    /// This computer's member id; empty if it is in no group.
    pub me: String,
    /// This computer's private key.
    pub secret: String,
    pub members: Vec<Member>,
    pub removed: Vec<String>,
    /// The ids this computer had in groups it left.
    pub left: Vec<String>,
}

impl Group {
    pub fn member(&self, id: &str) -> Option<&Member> {
        self.members.iter().find(|m| m.id == id)
    }

    pub fn joined(&self) -> bool {
        self.members.iter().any(|m| m.id != self.me)
    }

    pub fn remove(&mut self, id: &str) {
        if !self.removed.iter().any(|r| r == id) {
            self.removed.push(id.to_string());
        }
        self.members.retain(|m| m.id != id);
    }

    /// Takes in what another member knows. A removed id never comes back.
    pub fn merge(&mut self, members: Vec<Member>, removed: Vec<String>) -> bool {
        let mut changed = false;
        for id in removed {
            if !self.removed.contains(&id) {
                self.remove(&id);
                changed = true;
            }
        }
        for member in members.into_iter().filter_map(Member::checked) {
            if member.id == self.me || self.removed.contains(&member.id) {
                continue;
            }
            match self.members.iter_mut().find(|m| m.id == member.id) {
                Some(known) if member.rev > known.rev => *known = member,
                Some(_) => continue,
                None => self.members.push(member),
            }
            changed = true;
        }
        changed
    }

    /// What the other members get.
    pub fn roster(&self) -> Value {
        json!({"members": self.members, "removed": self.removed})
    }
}

/// What this computer alone remembers about a member.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Known {
    pub label: Option<String>,
    pub last_seen: f64,
    pub system: Option<String>,
}

#[derive(Default)]
pub struct Devices {
    pub group: Group,
    pub known: HashMap<String, Known>,
    /// Computers that entered a code and have not proven their key, with the
    /// time they have for it.
    pub pending: HashMap<String, (Member, f64)>,
    joining: bool,
}

impl Devices {
    pub fn load() -> Devices {
        // Pairings of earlier builds.
        let _ = std::fs::remove_file(state_file("peers.json"));
        let _ = std::fs::remove_file(state_file("devices.json"));
        let mut group: Group = bus::read_json(&state_file("group.json")).unwrap_or_default();
        if !group.me.is_empty() && group.secret.is_empty() {
            group = Group::default();
        }
        Devices {
            group,
            known: bus::read_json(&state_file("known.json")).unwrap_or_default(),
            pending: HashMap::new(),
            joining: false,
        }
    }

    pub fn save(&self) {
        let _ = write_private(&state_file("group.json"), &self.group);
        self.save_known();
    }

    /// Keeps the operating system of a member, also for when it is offline.
    pub fn keep_system(&mut self, id: &str, system: &str) {
        let known = self.known.entry(id.to_string()).or_default();
        if known.system.as_deref() != Some(system) {
            known.system = Some(system.into());
            self.save_known();
        }
    }

    fn save_known(&self) {
        let _ = bus::write_json(&state_file("known.json"), &self.known);
    }
}

/// Like `bus::write_json`, for a file no other user may read at any moment.
fn write_private<T: Serialize>(path: &std::path::Path, data: &T) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", bus::unique()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(&tmp)?
        .write_all(&serde_json::to_vec_pretty(data)?)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

pub(super) fn roster_of(value: &Value) -> (Vec<Member>, Vec<String>) {
    let read = |key: &str| value[key].clone();
    (
        serde_json::from_value(read("members")).unwrap_or_default(),
        serde_json::from_value(read("removed")).unwrap_or_default(),
    )
}

fn as_code(input: &str) -> Option<String> {
    let digits: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
}

/// Offers the code to every computer; the one that shows it takes this one in.
async fn find(code: String, me: Value) -> Result<(String, Value), String> {
    let addresses = tokio::task::spawn_blocking(super::remote::tailnet_peers)
        .await
        .map_err(|e| e.to_string())?;
    if addresses.is_empty() {
        return Err("No other computer is online with your Tailscale account".into());
    }
    let mut tries = tokio::task::JoinSet::new();
    for address in addresses {
        let (code, me) = (code.clone(), me.clone());
        tries.spawn(async move { crate::peers::join(address, code, me).await });
    }
    let mut refused = None;
    while let Some(done) = tries.join_next().await {
        match done {
            Ok(Ok(answer)) => {
                let by = answer["id"].as_str().unwrap_or_default().to_string();
                return Ok((by, answer));
            }
            Ok(Err(e)) if e.contains("update") => refused = Some(e),
            _ => {}
        }
    }
    Err(refused.unwrap_or_else(|| "No computer shows this code (any more)".into()))
}

impl Core {
    fn own_member(&self, secret: &str) -> Result<Member, String> {
        let key = identity::key(secret).ok_or("The key is unreadable")?;
        let member = Member {
            id: identity::id(&key),
            name: self.computer_name().chars().take(60).collect(),
            kind: "computer".into(),
            address: self.remote_address().unwrap_or_default(),
            key,
            rev: 1,
            sig: String::new(),
        };
        Ok(member.signed(secret))
    }

    /// Tells the others when this computer's name or address changed.
    pub(super) fn update_own_entry(&mut self) {
        let current = self.remote_address();
        let name: String = self.computer_name().chars().take(60).collect();
        let me = self.devices.group.me.clone();
        let secret = self.devices.group.secret.clone();
        let Some(own) = self.devices.group.members.iter_mut().find(|m| m.id == me) else {
            return;
        };
        let address = current.unwrap_or_else(|| own.address.clone());
        if own.address == address && own.name == name {
            return;
        }
        (own.address, own.name) = (address, name);
        own.rev += 1;
        *own = own.clone().signed(&secret);
        self.devices.save();
        self.push_roster();
    }

    /// Saves a changed member list and acts on it.
    pub(super) fn group_changed(&mut self) {
        self.devices.save();
        let group = &self.devices.group;
        self.clients.retain(|_, c| {
            !c.remote
                || c.device
                    .as_deref()
                    .is_none_or(|id| group.member(id).is_some())
        });
        self.link_members();
        self.push_roster();
        self.state_dirty = true;
    }

    pub(super) fn push_roster(&mut self) {
        for (_, link) in self.online_links() {
            self.send_roster(link);
        }
    }

    /// Gives one computer the member list and takes what it knows.
    pub(super) fn send_roster(&self, link: crate::peers::Handle) {
        let answer = link.request("group.sync", self.devices.group.roster());
        let tx = self.tx.clone();
        let mine = self.devices.group.me.clone();
        self.runtime.spawn(async move {
            if let Ok(Ok(theirs)) = answer.await {
                let _ = tx.send(Msg::Run(Box::new(move |core| {
                    if core.devices.group.me == mine {
                        core.take_roster(&theirs);
                    }
                })));
            }
        });
    }

    fn take_roster(&mut self, theirs: &Value) {
        let (members, removed) = roster_of(theirs);
        if !self.devices.group.merge(members, removed) {
            return;
        }
        if self.devices.group.removed.contains(&self.devices.group.me) {
            return self.clear_group();
        }
        self.group_changed();
    }

    /// A computer of the group told this one what it knows.
    pub(super) fn group_sync(&mut self, client: u64, request: Value) {
        if !self.is_computer(client) {
            let error = "Only a computer of the group may do this".to_string();
            return self.answer(client, request, Err(error));
        }
        let (members, removed) = roster_of(&request["params"]);
        let changed = self.devices.group.merge(members, removed);
        self.answer(client, request, Ok(self.devices.group.roster()));
        if self.devices.group.removed.contains(&self.devices.group.me) {
            self.clear_group();
        } else if changed {
            self.group_changed();
        }
    }

    /// Takes in the device that entered the code shown here. A computer counts
    /// as a member once it comes back and proves its key, so that one that never
    /// got the answer leaves nothing behind.
    pub(super) fn admit(&mut self, params: &Value) -> Result<(String, Value), String> {
        let sent: Member =
            serde_json::from_value(params["member"].clone()).map_err(|_| "Incomplete")?;
        let member = sent.checked().ok_or("Incomplete")?;
        let group = &self.devices.group;
        if group.me.is_empty() {
            return Err("This computer left its group: show a new code".into());
        }
        if group.member(&member.id).is_some() || group.removed.contains(&member.id) {
            return Err("This device already joined once".into());
        }
        let id = member.id.clone();
        let mut out = group.roster();
        if member.computer() {
            let until = bus::now() + PENDING;
            if let Some(list) = out["members"].as_array_mut() {
                list.push(json!(member));
            }
            self.devices.pending.insert(id.clone(), (member, until));
        } else {
            self.take_in(member);
            out = self.devices.group.roster();
        }
        out["id"] = json!(self.devices.group.me);
        out["name"] = json!(self.computer_name());
        Ok((id, out))
    }

    /// Makes a device a member of the group.
    pub(super) fn take_in(&mut self, member: Member) {
        let (id, name, kind) = (member.id.clone(), member.name.clone(), member.kind.clone());
        let computer = member.computer();
        self.devices.group.members.push(member);
        if computer {
            self.save_settings();
            self.announce(&id);
        }
        self.group_changed();
        self.tell_windows("paired", json!({"name": name, "kind": kind}));
    }

    /// Shows a code for one more device; the first one starts the group.
    pub(super) fn invite(&mut self) -> Result<Value, String> {
        self.settings.remote = true;
        self.save_settings();
        self.retry_remote();
        if self.remote_address().is_none() {
            return Err(self.remote_error());
        }
        if self.devices.group.me.is_empty() {
            let secret = identity::secret()?;
            let own = self.own_member(&secret)?;
            self.devices.group = Group {
                me: own.id.clone(),
                secret,
                members: vec![own],
                removed: Vec::new(),
                left: std::mem::take(&mut self.devices.group.left),
            };
            self.group_changed();
        }
        self.show_code()
    }

    /// Joins the group of the computer that shows the code; answers once that worked.
    pub(super) fn join_group(
        &mut self,
        client: u64,
        request: Value,
        input: &str,
    ) -> Result<(), String> {
        let code = as_code(input).ok_or("Enter the 6-digit code the other computer shows")?;
        if self.devices.group.joined() {
            return Err("This computer is already in a group: leave it first".into());
        }
        if self.devices.joining {
            return Err("Already joining".into());
        }
        let secret = identity::secret()?;
        let before = self.settings.remote;
        self.settings.remote = true;
        self.save_settings();
        self.retry_remote();
        if self.remote_address().is_none() {
            let error = self.remote_error();
            self.restore_access(before);
            return Err(error);
        }
        let own = self.own_member(&secret)?;
        let me = json!(own);
        self.devices.joining = true;
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let found = find(code, me).await;
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.devices.joining = false;
                let result = match found {
                    Ok((by, roster)) => core.joined(own.id, secret, &by, &roster),
                    Err(error) => {
                        core.restore_access(before);
                        Err(error)
                    }
                };
                core.answer(client, request, result);
            })));
        });
        Ok(())
    }

    fn joined(
        &mut self,
        id: String,
        secret: String,
        by: &str,
        roster: &Value,
    ) -> Result<Value, String> {
        let (members, removed) = roster_of(roster);
        let own = members
            .iter()
            .find(|m| m.id == id)
            .cloned()
            .ok_or("The computer did not take this one in")?;
        let mut group = Group {
            me: id,
            secret,
            members: vec![own],
            removed: Vec::new(),
            left: std::mem::take(&mut self.devices.group.left),
        };
        group.merge(members, removed);
        self.drop_links();
        self.devices.group = group;
        self.announce(by);
        self.group_changed();
        Ok(json!({"peer": by}))
    }

    fn restore_access(&mut self, remote: bool) {
        self.settings.remote = remote;
        self.save_settings();
        if !remote {
            self.stop_remote();
        }
    }

    /// Removes another device for the whole group.
    pub(super) fn remove_member(&mut self, id: &str) -> Result<(), String> {
        if id == self.devices.group.me {
            return Err("Leave the group instead".into());
        }
        self.devices.group.member(id).ok_or("No such device")?;
        self.devices.group.remove(id);
        self.devices.known.remove(id);
        self.group_changed();
        Ok(())
    }

    /// Takes this computer out of its group, telling the others first.
    pub(super) fn leave_group(&mut self, client: u64, request: Value) {
        let me = self.devices.group.me.clone();
        if me.is_empty() {
            return self.answer(client, request, Ok(Value::Null));
        }
        self.end_code();
        self.devices.group.left.push(me.clone());
        self.devices.group.remove(&me);
        let roster = self.devices.group.roster();
        let told: Vec<_> = self
            .online_links()
            .into_iter()
            .map(|(_, link)| link.request("group.sync", roster.clone()))
            .collect();
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            for answer in told {
                let _ = tokio::time::timeout(Duration::from_secs(3), answer).await;
            }
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                if core.devices.group.me == me {
                    core.clear_group();
                }
                core.answer(client, request, Ok(Value::Null));
            })));
        });
    }

    /// Forgets the group, after this computer left it or was removed.
    pub(super) fn clear_group(&mut self) {
        self.drop_links();
        self.end_code();
        let left = std::mem::take(&mut self.devices.group.left);
        self.devices.group = Group {
            left,
            ..Group::default()
        };
        self.devices.pending.clear();
        self.devices.known.clear();
        self.clients.retain(|_, c| !c.remote);
        self.devices.save();
        self.state_dirty = true;
        self.peers_dirty = true;
    }

    /// A computer of the group left it while this one was not there to hear it.
    pub(super) fn member_left(&mut self, id: &str) {
        if self.devices.group.member(id).is_none() {
            return;
        }
        self.devices.group.remove(id);
        self.devices.known.remove(id);
        self.group_changed();
    }

    pub(super) fn rename_member(&mut self, id: &str, name: &str) -> Result<(), String> {
        let own = &self.devices.group.member(id).ok_or("No such device")?.name;
        let label = super::remote::label(name, own);
        self.devices.known.entry(id.to_string()).or_default().label = label;
        self.devices.save();
        self.state_dirty = true;
        self.peers_dirty = true;
        Ok(())
    }

    /// What the user calls a member here.
    pub(super) fn member_name(&self, id: &str) -> String {
        let label = self.devices.known.get(id).and_then(|k| k.label.clone());
        label
            .or_else(|| self.devices.group.member(id).map(|m| m.name.clone()))
            .unwrap_or_default()
    }

    pub(super) fn is_computer(&self, client: u64) -> bool {
        self.clients
            .get(&client)
            .and_then(|c| c.device.as_deref())
            .and_then(|id| self.devices.group.member(id))
            .is_some_and(|m| m.computer())
    }

    /// Notes when a member was last there.
    pub(super) fn seen_member(&mut self, id: &str) {
        self.devices
            .known
            .entry(id.to_string())
            .or_default()
            .last_seen = bus::now();
        self.devices.save_known();
        self.state_dirty = true;
    }

    /// The other members, as the windows show them.
    pub(super) fn members(&self) -> Value {
        let group = &self.devices.group;
        let mut others: Vec<Value> = group
            .members
            .iter()
            .filter(|m| m.id != group.me)
            .map(|m| {
                let peer = self.peers.get(&m.id);
                let connected = self
                    .clients
                    .values()
                    .any(|c| c.device.as_deref() == Some(m.id.as_str()));
                let online = peer.map_or(connected, |p| p.online());
                json!({
                    "id": m.id,
                    "name": self.member_name(&m.id),
                    "kind": m.kind,
                    "address": m.address,
                    "online": online,
                    "lastSeen": self.devices.known.get(&m.id).map_or(0.0, |k| k.last_seen),
                    "error": peer.and_then(|p| p.error()),
                })
            })
            .collect();
        others.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        Value::Array(others)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed(of: char) -> String {
        of.to_string().repeat(64)
    }

    fn member(of: char) -> Member {
        let key = identity::key(&seed(of)).unwrap();
        Member {
            id: identity::id(&key),
            name: of.to_string(),
            kind: "computer".into(),
            address: "127.0.0.1:1".into(),
            key,
            rev: 1,
            sig: String::new(),
        }
        .signed(&seed(of))
    }

    #[test]
    fn a_removed_member_never_comes_back() {
        let (a, b, c) = (member('a'), member('b'), member('c'));
        let mut mine = Group {
            me: a.id.clone(),
            members: vec![a.clone()],
            ..Default::default()
        };
        assert!(mine.merge(vec![b.clone(), c.clone()], vec![]));
        assert!(mine.merge(vec![], vec![c.id.clone()]));
        assert!(!mine.merge(vec![a.clone(), b.clone(), c.clone()], vec![]));
        assert_eq!(mine.members.len(), 2);
    }

    #[test]
    fn only_a_newer_entry_of_the_device_itself_replaces_one_and_never_the_own() {
        let (a, mut b) = (member('a'), member('b'));
        let mut mine = Group {
            me: a.id.clone(),
            members: vec![a.clone(), b.clone()],
            ..Default::default()
        };
        b.address = "127.0.0.1:2".into();
        b.rev = 2;
        assert!(!mine.merge(vec![b.clone()], vec![]), "not signed");
        assert!(
            !mine.merge(vec![b.clone().signed(&seed('c'))], vec![]),
            "signed by another"
        );
        let mut taken = member('c');
        taken.id = b.id.clone();
        taken.rev = u64::MAX;
        assert!(!mine.merge(vec![taken.signed(&seed('c'))], vec![]));
        assert!(mine.merge(vec![b.clone().signed(&seed('b'))], vec![]));
        assert_eq!(mine.member(&b.id).unwrap().address, "127.0.0.1:2");
        let mut other = a.clone();
        (other.rev, other.name) = (9, "not me".into());
        assert!(!mine.merge(vec![other.signed(&seed('a'))], vec![]));
        assert!(!mine.merge(vec![Member::default()], vec![]));
    }

    #[test]
    fn a_code_is_six_digits() {
        assert_eq!(as_code(" 123 456 "), Some("123456".into()));
        assert_eq!(as_code("12345"), None);
    }
}
