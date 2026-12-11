//! The own devices: who is a member, joining, leaving and keeping the list the same everywhere.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

use super::{state_file, Core, Msg};
use crate::bus;

pub(super) const NOT_MEMBER: &str = "This device is not paired";
pub(super) const REMOVED: &str = "This device was removed from the group";

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// Where a computer listens; empty for a phone.
    pub address: String,
    /// The hash of the token this device gets in with.
    pub hash: String,
    /// Counts the changes the device made to its own entry.
    pub rev: u64,
}

impl Member {
    pub fn computer(&self) -> bool {
        self.kind == "computer"
    }

    /// The entry as another device sent it, if it is one.
    fn checked(mut self) -> Option<Member> {
        let hex = |s: &str, len: usize| s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit());
        let address =
            self.address.is_empty() || self.address.parse::<std::net::SocketAddr>().is_ok();
        let kind = self.kind == "computer" || self.kind == "phone";
        self.name = self
            .name
            .chars()
            .filter(|c| !c.is_control())
            .take(60)
            .collect();
        (hex(&self.id, 16) && hex(&self.hash, 64) && address && kind).then_some(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Group {
    /// This computer's member id; empty if it is in no group.
    pub me: String,
    pub token: String,
    pub members: Vec<Member>,
    pub removed: Vec<String>,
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
}

#[derive(Default)]
pub struct Devices {
    pub group: Group,
    pub known: HashMap<String, Known>,
    joining: bool,
}

impl Devices {
    pub fn load() -> Devices {
        // Pairings of earlier builds.
        let _ = std::fs::remove_file(state_file("peers.json"));
        let _ = std::fs::remove_file(state_file("devices.json"));
        Devices {
            group: bus::read_json(&state_file("group.json")).unwrap_or_default(),
            known: bus::read_json(&state_file("known.json")).unwrap_or_default(),
            joining: false,
        }
    }

    pub fn save(&self) {
        let file = state_file("group.json");
        let _ = bus::write_json(&file, &self.group);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
        }
        let _ = bus::write_json(&state_file("known.json"), &self.known);
    }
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
        return Err("No other computer is online in your Tailscale network".into());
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
    fn own_member(&self, id: &str, token: &str) -> Member {
        Member {
            id: id.into(),
            name: super::peers::computer_name(),
            kind: "computer".into(),
            address: self.remote_address().unwrap_or_default(),
            hash: super::remote::hash(token),
            rev: 1,
        }
    }

    /// Tells the others when this computer's name or address changed.
    pub(super) fn update_own_entry(&mut self) {
        let Some(address) = self.remote_address() else {
            return;
        };
        let name = super::peers::computer_name();
        let me = self.devices.group.me.clone();
        let Some(own) = self.devices.group.members.iter_mut().find(|m| m.id == me) else {
            return;
        };
        if own.address == address && own.name == name {
            return;
        }
        (own.address, own.name) = (address, name);
        own.rev += 1;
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

    /// Takes in the device that entered the code shown here.
    pub(super) fn admit(&mut self, params: &Value) -> Result<(String, Value), String> {
        let sent: Member =
            serde_json::from_value(params["member"].clone()).map_err(|_| "Incomplete")?;
        let member = Member { rev: 1, ..sent }.checked().ok_or("Incomplete")?;
        let group = &self.devices.group;
        if group.member(&member.id).is_some() || group.removed.contains(&member.id) {
            return Err("This device already joined once".into());
        }
        let (id, name, computer) = (member.id.clone(), member.name.clone(), member.computer());
        self.devices.group.members.push(member);
        if computer {
            self.settings.sync = true;
            self.save_settings();
            self.announce(&id);
        }
        self.group_changed();
        self.tell_windows(
            "paired",
            json!({"name": name, "kind": params["member"]["kind"]}),
        );
        let mut out = self.devices.group.roster();
        out["id"] = json!(self.devices.group.me);
        out["name"] = json!(super::peers::computer_name());
        Ok((id, out))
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
            let (id, token) = (super::remote::secret(8)?, super::remote::secret(32)?);
            let own = self.own_member(&id, &token);
            self.devices.group = Group {
                me: id,
                token,
                members: vec![own],
                removed: Vec::new(),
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
        let (id, token) = (super::remote::secret(8)?, super::remote::secret(32)?);
        let before = (self.settings.remote, self.settings.sync);
        self.settings.remote = true;
        self.settings.sync = true;
        self.save_settings();
        self.retry_remote();
        if self.remote_address().is_none() {
            let error = self.remote_error();
            self.restore_access(before);
            return Err(error);
        }
        let me = json!(self.own_member(&id, &token));
        self.devices.joining = true;
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let found = find(code, me).await;
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.devices.joining = false;
                let result = match found {
                    Ok((by, roster)) => core.joined(id, token, &by, &roster),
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
        token: String,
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
            token,
            members: vec![own],
            removed: Vec::new(),
        };
        group.merge(members, removed);
        self.drop_links();
        self.devices.group = group;
        self.announce(by);
        self.group_changed();
        Ok(json!({"peer": by}))
    }

    fn restore_access(&mut self, (remote, sync): (bool, bool)) {
        self.settings.remote = remote;
        self.settings.sync = sync;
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
        self.devices.group = Group::default();
        self.devices.known.clear();
        self.clients.retain(|_, c| !c.remote);
        self.devices.save();
        self.state_dirty = true;
        self.peers_dirty = true;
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
        self.devices.save();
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

    fn member(id: char) -> Member {
        Member {
            id: id.to_string().repeat(16),
            name: id.to_string(),
            kind: "computer".into(),
            address: "127.0.0.1:1".into(),
            hash: id.to_string().repeat(64),
            rev: 1,
        }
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
    fn only_a_newer_entry_replaces_one_and_never_the_own() {
        let (a, mut b) = (member('a'), member('b'));
        let mut mine = Group {
            me: a.id.clone(),
            members: vec![a.clone(), b.clone()],
            ..Default::default()
        };
        b.address = "127.0.0.1:2".into();
        assert!(!mine.merge(vec![b.clone()], vec![]));
        b.rev = 2;
        assert!(mine.merge(vec![b.clone()], vec![]));
        let mut other = a.clone();
        (other.rev, other.name) = (9, "not me".into());
        assert!(!mine.merge(vec![other], vec![]));
        assert!(!mine.merge(vec![Member::default()], vec![]));
    }

    #[test]
    fn a_code_is_six_digits() {
        assert_eq!(as_code(" 123 456 "), Some("123456".into()));
        assert_eq!(as_code("12345"), None);
    }
}
