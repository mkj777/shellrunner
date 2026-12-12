//! The agents of the group's computers: asking the others, and answering them.

use serde_json::{json, Value};
use std::time::Duration;

use super::{Core, Msg};
use crate::bus::{self, Message, SYSTEM};

/// The longest message another computer can put into a terminal here.
const LONGEST: usize = 20_000;

/// Text of another computer, without what a terminal would read as keys.
fn plain(text: &str, longest: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(longest)
        .collect()
}

fn line(text: &str) -> String {
    plain(text, 200).replace(['\n', '\t'], " ")
}

/// The computer and pane of an agent id of the form `@computer/pane`.
fn there(id: &str) -> Result<(String, String), String> {
    id.strip_prefix('@')
        .and_then(|id| id.split_once('/'))
        .map(|(peer, pane)| (peer.to_string(), pane.to_string()))
        .ok_or_else(|| format!("No agent {id:?}. See list_agents."))
}

impl Core {
    /// Answers a helper's question about agents elsewhere, once the other computers did.
    pub(super) fn ask_others(&mut self, client: u64, request: Value) {
        let params = request["params"].clone();
        match request["method"].as_str() {
            Some("agents.list") => self.list_others(client, request),
            Some("agents.send") => {
                let asked = there(params["to"].as_str().unwrap_or(""));
                self.ask_one(
                    client,
                    request,
                    asked,
                    "peer.deliver",
                    move |pane| json!({"pane": pane, "message": params["message"]}),
                );
            }
            _ => {
                let asked = there(params["agent"].as_str().unwrap_or(""));
                self.ask_one(
                    client,
                    request,
                    asked,
                    "peer.transcript",
                    move |pane| json!({"pane": pane, "last": params["last"]}),
                );
            }
        }
    }

    fn ask_one(
        &mut self,
        client: u64,
        request: Value,
        asked: Result<(String, String), String>,
        method: &'static str,
        params: impl FnOnce(&str) -> Value,
    ) {
        let link = asked.and_then(|(peer, pane)| {
            self.online_links()
                .into_iter()
                .find(|(id, _)| *id == peer)
                .map(|(_, link)| (link, pane))
                .ok_or_else(|| "That computer is not reachable. Nothing was sent.".to_string())
        });
        let (link, pane) = match link {
            Ok(found) => found,
            Err(e) => return self.answer(client, request, Err(e)),
        };
        let answer = link.request(method, params(&pane));
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let result = tokio::time::timeout(Duration::from_secs(10), answer)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_else(|| Err("That computer is not reachable".into()));
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.answer(client, request, result);
            })));
        });
    }

    fn list_others(&mut self, client: u64, request: Value) {
        let links = self.online_links();
        let group = &self.devices.group;
        let computers: Vec<_> = group
            .members
            .iter()
            .filter(|m| m.id != group.me && m.computer())
            .map(|m| {
                let answer = links
                    .iter()
                    .find(|(id, _)| *id == m.id)
                    .map(|(_, link)| link.request("peer.agents", json!({})));
                let system = self.devices.known.get(&m.id).and_then(|k| k.system.clone());
                (m.id.clone(), self.member_name(&m.id), system, answer)
            })
            .collect();
        let own = self.computer_name();
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let (mut listed, mut agents) = (Vec::new(), Vec::new());
            for (id, name, system, answer) in computers {
                let reachable = answer.is_some();
                let theirs = match answer {
                    Some(answer) => tokio::time::timeout(Duration::from_secs(5), answer)
                        .await
                        .ok()
                        .and_then(Result::ok),
                    None => None,
                };
                let (takes, theirs) = match theirs {
                    Some(Ok(v)) => (
                        v["takes"] == true,
                        v["agents"].as_array().cloned().unwrap_or_default(),
                    ),
                    _ => (false, Vec::new()),
                };
                for mut agent in theirs {
                    agent["id"] = json!(format!("@{id}/{}", agent["id"].as_str().unwrap_or("")));
                    agent["computer"] = json!(name);
                    agent["system"] = json!(system);
                    agent["takes_messages"] = json!(takes);
                    agents.push(agent);
                }
                listed.push(
                    json!({"name": name, "system": system, "reachable": reachable,
                    "takes_messages": takes}),
                );
            }
            let result = json!({"computer": own, "computers": listed, "agents": agents});
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.answer(client, request, Ok(result));
            })));
        });
    }

    /// What another computer of the group may ask about the agents here.
    pub(super) fn answer_peer(
        &mut self,
        client: u64,
        method: &str,
        params: &Value,
    ) -> Result<Value, String> {
        if !self.is_computer(client) {
            return Err("Only computers of the group may ask".into());
        }
        let takes = self.settings.agents_from_others;
        let agents = self.bus.agents();
        if method == "peer.agents" {
            let names = self.bus.names();
            let agents: Vec<Value> = agents
                .iter()
                .map(|a| {
                    let mut agent = crate::agent_cli::describe(&names, a);
                    if let Some(fields) = agent.as_object_mut().filter(|_| !takes) {
                        fields.remove("last_prompt");
                    }
                    agent
                })
                .collect();
            return Ok(json!({"takes": takes, "system": SYSTEM, "agents": agents}));
        }
        if !takes {
            return Err(format!(
                "{} does not take messages from agents of other computers",
                self.computer_name()
            ));
        }
        let pane = params["pane"].as_str().unwrap_or("");
        let agent = agents
            .iter()
            .find(|a| a.pane == pane)
            .ok_or("No such agent on that computer. See list_agents.")?;
        if method == "peer.transcript" {
            let last = params["last"].as_u64().unwrap_or(10).clamp(1, 50) as usize;
            let path = agent.transcript.as_deref().ok_or("No transcript yet.")?;
            let text = crate::agent_cli::transcript_tail(std::path::Path::new(path), last);
            return Ok(json!({"text": text}));
        }
        let sender = self
            .clients
            .get(&client)
            .and_then(|c| c.device.clone())
            .ok_or("Unknown computer")?;
        let sent: Message =
            serde_json::from_value(params["message"].clone()).map_err(|_| "No message")?;
        if !bus::valid_id(&sent.from) {
            return Err("No sender".into());
        }
        let system = self
            .devices
            .known
            .get(&sender)
            .and_then(|k| k.system.clone());
        let name = line(&self.member_name(&sender));
        let message = Message {
            from: format!("@{sender}/{}", sent.from),
            from_account: line(&sent.from_account),
            from_folder: line(&sent.from_folder),
            text: plain(&sent.text, LONGEST),
            at: bus::now(),
            workspace: sent.workspace.as_deref().map(line),
            computer: Some(match system {
                Some(system) => format!("{name}, {system}"),
                None => name,
            }),
        };
        self.bus.send(pane, &message).map_err(|e| e.to_string())?;
        Ok(json!({}))
    }
}
