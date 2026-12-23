//! The agents of the group's computers: asking the others, and answering them.

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::time::Duration;

use super::providers::{self, listed, method_for, provider, too_old, Other, Prepare};
use super::{Core, Msg};
use crate::bus::{self, Message, SYSTEM};

use crate::model::DESKTOP;
use crate::processes::Processes;

/// How the first prompt of a started agent begins.
pub(super) const NEW_TASK: &str = "[shellrunner] New task from";

/// The longest message another computer can put into a terminal here.
const LONGEST: usize = 20_000;

/// Text of another computer, without what a terminal would read as keys.
fn plain(text: &str, longest: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(longest)
        .collect()
}

/// Whether the conversation in a transcript began with a task from another agent.
fn began_as_task(transcript: &Path) -> bool {
    let Ok(file) = std::fs::File::open(transcript) else {
        return false;
    };
    let first = BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .filter_map(|l| serde_json::from_str::<Value>(&l).ok())
        .find(|r| r["type"] == "user" && r["isMeta"] != true);
    first.is_some_and(|r| {
        let said = &r["message"]["content"];
        let said = said.as_str().or_else(|| said[0]["text"].as_str());
        said.is_some_and(|s| s.starts_with(NEW_TASK))
    })
}

fn line(text: &str) -> String {
    plain(text, 200).replace(['\n', '\t'], " ")
}

/// An answer of a computer that still has chef sessions, with what to do about it.
fn older(error: String) -> String {
    if error.to_lowercase().contains("chef session") {
        format!("{error} That computer runs an older shellrunner with chef sessions: update shellrunner there.")
    } else {
        error
    }
}

/// The computer and pane of an agent id of the form `@computer/pane`.
fn there(id: &str) -> Result<(String, String), String> {
    id.strip_prefix('@')
        .and_then(|id| id.split_once('/'))
        .map(|(peer, pane)| (peer.to_string(), pane.to_string()))
        .ok_or_else(|| format!("No agent {id:?}. See list_agents."))
}

fn valid_effort(e: &str) -> bool {
    ["low", "medium", "high", "xhigh", "max"].contains(&e)
}

pub(crate) fn valid_model(m: &str) -> bool {
    (1..=40).contains(&m.len())
        && !m.starts_with('-')
        && m.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '[' | ']'))
}

/// An agent that may be started, with everything checked that can be refused.
pub(super) struct Start {
    message: Message,
    /// Claude, Codex or Antigravity.
    pub(super) kind: &'static str,
    pub(super) folder: String,
    pub(super) worktree: Option<String>,
    name: Option<String>,
    pub(super) model: String,
    effort: String,
    account: String,
    tools: Vec<String>,
    skills: Vec<String>,
    /// The MCP servers of a lean Claude.
    servers: Option<Value>,
    /// The MCP servers a light Codex or Antigravity keeps.
    mcp: Vec<String>,
    lite: bool,
    /// The task it is started for.
    pub(super) task: Option<String>,
    /// Whether that task is a helper's part of a task of another computer.
    pub(super) helper: bool,
}

impl Start {
    /// What has to be done off the host's loop before it is launched, if anything.
    pub(super) fn prepare(&self) -> Option<Prepare> {
        let asks = self.kind == "antigravity" && !self.model.is_empty();
        let model = asks.then(|| (self.model.clone(), self.effort.clone()));
        (self.worktree.is_some() || model.is_some()).then(|| Prepare {
            folder: self.folder.clone(),
            branch: self.worktree.clone(),
            existing: self.helper,
            model,
        })
    }
}

impl Core {
    /// The processes from a local caller up to the shell of the terminal it runs in, if any.
    pub(super) fn caller_chain(&self, client: u64) -> Vec<(u32, String)> {
        let Some(pid) = self
            .clients
            .get(&client)
            .filter(|c| !c.remote)
            .and_then(|c| c.pid)
        else {
            return Vec::new();
        };
        let shells: HashSet<u32> = self
            .terms
            .values()
            .filter_map(|t| t.pty.as_ref()?.pid)
            .collect();
        let procs = Processes::now();
        let is_shell = |pid: u32| shells.contains(&pid);
        let shell_of = |chain: &[(u32, String)]| chain.last().map(|p| p.0).filter(|p| is_shell(*p));
        let chain = procs.up(pid, is_shell, false);
        if shell_of(&chain).is_some() {
            return chain;
        }
        // A clock that was set back makes a child look older than its parent. So where only the ids
        // lead to a terminal, the system says whether the caller belongs to it.
        let claimed = procs.up(pid, is_shell, true);
        let inside = |shell| crate::cpu::is_inside(crate::keeper::pid(), shell, pid);
        match shell_of(&claimed).is_some_and(inside) {
            true => claimed,
            false => chain,
        }
    }

    /// The terminal a local connection comes from, told by its processes, never by what it says.
    pub(super) fn caller_pane(&self, client: u64) -> Option<String> {
        let (shell, _) = self.caller_chain(client).pop()?;
        self.terms
            .iter()
            .find(|(_, t)| t.pty.as_ref().and_then(|p| p.pid) == Some(shell))
            .map(|(tab, _)| tab.clone())
    }

    /// The caller's pane; test builds may name it themselves, as their helpers run outside terminals.
    pub(super) fn caller(&self, client: u64, claimed: &str) -> Option<String> {
        self.caller_pane(client).or_else(|| {
            let trusted = cfg!(debug_assertions)
                && std::env::var("SHELLRUNNER_TRUST_CLAIMED").as_deref() == Ok("1");
            (trusted && bus::valid_id(claimed) && self.terms.contains_key(claimed))
                .then(|| claimed.to_string())
        })
    }

    /// The message as the host vouches for it: of the sender only the text is kept.
    pub(super) fn stamp(&self, client: u64, claimed: &Value) -> Result<Message, String> {
        let claimed: Message =
            serde_json::from_value(claimed.clone()).map_err(|_| "No message".to_string())?;
        let text = plain(&claimed.text, 5 * LONGEST);
        let Some(pane) = self.caller(client, &claimed.from) else {
            if self.is_desktop(client, &claimed.from) {
                return Ok(Message {
                    from: DESKTOP.into(),
                    from_account: "Claude desktop app".into(),
                    from_folder: String::new(),
                    text,
                    at: bus::now(),
                    workspace: None,
                    computer: None,
                });
            }
            return Err(
                "shellrunner could not tell which terminal this comes from, so nothing was sent."
                    .into(),
            );
        };
        let state = self.bus.pane(&pane).unwrap_or_default();
        let tab = self.layout.tabs.get(&pane);
        let account = match state.kind.as_deref() {
            kind if bus::no_hooks(kind) => bus::account_name(Some(
                state
                    .account
                    .as_deref()
                    .unwrap_or(bus::default_account(kind)),
            )),
            _ => bus::account_name(
                state
                    .account
                    .as_deref()
                    .or(tab.map(|t| t.account.as_str()).filter(|a| !a.is_empty())),
            ),
        };
        let folder = state
            .cwd
            .or_else(|| tab.map(|t| t.cwd.clone()))
            .unwrap_or_default();
        Ok(Message {
            from: pane.clone(),
            from_account: account,
            from_folder: crate::agent_cli::tilde(&folder),
            text,
            at: bus::now(),
            workspace: self.workspace_name_of(&pane),
            computer: None,
        })
    }

    /// Answers a helper's question about agents elsewhere, once the other computers did.
    pub(super) fn ask_others(&mut self, client: u64, mut request: Value) {
        if matches!(
            request["method"].as_str(),
            Some("agents.send" | "agents.start")
        ) {
            match self.stamp(client, &request["params"]["message"]) {
                Ok(message) => request["params"]["message"] = json!(message),
                Err(e) => return self.answer(client, request, Err(e)),
            }
        }
        if request["method"] == "agents.control" {
            let claimed = request["params"]["caller"].as_str().unwrap_or("");
            let caller = if self.is_desktop(client, claimed) {
                "desktop".to_string()
            } else {
                self.caller(client, claimed).unwrap_or_default()
            };
            request["params"]["caller"] = json!(caller);
        }
        if let Err(e) = self.refuse_task_agent(&request) {
            return self.answer(client, request, Err(e));
        }
        let params = request["params"].clone();
        let remote = |key: &str| params[key].as_str().is_some_and(|id| id.starts_with('@'));
        let by = match request["method"].as_str() {
            Some("agents.send") if remote("to") => params["message"]["from"].as_str(),
            Some("agents.start") => params["message"]["from"].as_str(),
            Some("agents.control") if remote("agent") => match params["caller"].as_str() {
                Some("desktop") => Some(DESKTOP),
                caller => caller,
            },
            _ => None,
        };
        if let Some(by) = by {
            request["params"]["desktop"] = json!(by == DESKTOP);
        }
        let params = request["params"].clone();
        match request["method"].as_str() {
            Some("agents.list") => self.list_others(client, request),
            Some("agents.start") => self.start_somewhere(client, request),
            Some("agents.control") => {
                let agent = params["agent"].as_str().unwrap_or("").to_string();
                if agent.starts_with('@') {
                    let asked = there(&agent);
                    return self.ask_one(client, request, asked, "peer.control", move |pane| {
                        json!({"pane": pane, "action": params["action"], "scope": params["scope"], "name": params["name"], "model": params["model"], "effort": params["effort"], "account": params["account"]})
                    });
                }
                let result = self.control(&agent, &params, false);
                self.answer(client, request, result);
            }
            Some("agents.handover") => {
                let result = self.hand_over(client, &params);
                self.answer(client, request, result);
            }
            Some("agents.send") if !params["to"].as_str().unwrap_or("").starts_with('@') => {
                let result = self.deliver_here(&params);
                self.answer(client, request, result);
            }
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
                    move |pane| json!({"pane": pane, "last": params["last"], "details": params["details"]}),
                );
            }
        }
    }

    /// Refuses a message when the two agents already wrote each other 10 times in 10 minutes.
    fn guard_loop(&mut self, from: &str, to: &str) -> Result<(), String> {
        const LIMIT: usize = 10;
        let now = bus::now();
        for log in self.sent.values_mut() {
            log.retain(|t| now - t < 600.0);
        }
        self.sent.retain(|_, log| !log.is_empty());
        let count = |s: &HashMap<(String, String), Vec<f64>>, a: &str, b: &str| {
            s.get(&(a.to_string(), b.to_string())).map_or(0, Vec::len)
        };
        if count(&self.sent, from, to) >= LIMIT && count(&self.sent, to, from) >= LIMIT {
            return Err(format!(
                "You and {to} wrote each other {LIMIT} times in the last 10 minutes. Stop, and ask the user how to go on."
            ));
        }
        self.sent
            .entry((from.to_string(), to.to_string()))
            .or_default()
            .push(now);
        Ok(())
    }

    /// Puts a stamped message into the inbox of an agent on this computer.
    fn deliver_here(&mut self, params: &Value) -> Result<Value, String> {
        let message: Message =
            serde_json::from_value(params["message"].clone()).map_err(|_| "No message")?;
        let to = params["to"].as_str().unwrap_or("");
        let agent = self
            .bus
            .pane(to)
            .filter(|p| {
                p.status != "ended" && (self.terms.contains_key(to) || self.asleep.contains(to))
            })
            .ok_or_else(|| format!("No agent {to:?}. See list_agents."))?;
        if agent.pane == message.from {
            return Err("That is you.".into());
        }
        self.guard_loop(&message.from, to)?;
        let message = Message {
            workspace: None,
            ..message
        };
        self.bus.send(to, &message).map_err(|e| e.to_string())?;
        Ok(json!({}))
    }

    /// Starts an agent here, or has the named computer of the group start one.
    fn start_somewhere(&mut self, client: u64, request: Value) {
        let mut params = request["params"].clone();
        let name = params["computer"].as_str().unwrap_or("").trim().to_string();
        let group = &self.devices.group;
        let peer = group
            .members
            .iter()
            .filter(|m| m.id != group.me && m.computer())
            .map(|m| m.id.clone())
            .find(|id| self.member_name(id).eq_ignore_ascii_case(&name));
        let own = peer.is_none() && name.eq_ignore_ascii_case(&self.computer_name());
        if name.is_empty() || own {
            if params["folder"]
                .as_str()
                .is_none_or(|f| f.trim().is_empty())
            {
                params["folder"] = params["here"].clone();
            }
            let Ok(message) = serde_json::from_value::<Message>(params["message"].clone()) else {
                return self.answer(client, request, Err("No task".into()));
            };
            return self.start_agent(client, request, &params, message);
        }
        let link = peer
            .ok_or_else(|| format!("There is no computer {name:?}. See list_agents."))
            .and_then(|peer| {
                self.online_links()
                    .into_iter()
                    .find(|(id, _)| *id == peer)
                    .ok_or_else(|| {
                        "That computer is not reachable. Nothing was started.".to_string()
                    })
            });
        let (peer, link) = match link {
            Ok(found) => found,
            Err(e) => return self.answer(client, request, Err(e)),
        };
        let within = match params["worktree"].as_str() {
            None | Some("") => 20,
            Some(_) => 90,
        };
        let method = match method_for("peer.start", &params) {
            Ok(method) => method,
            Err(e) => return self.answer(client, request, Err(e)),
        };
        let asked = json!({"provider": params["provider"]});
        let answer = link.request(method, params);
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let result = tokio::time::timeout(Duration::from_secs(within), answer)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_else(|| Err("That computer is not reachable".into()))
                .map_err(|e| too_old(older(e), &asked))
                .map(|mut started| {
                    let id = started["id"].as_str().unwrap_or("");
                    started["id"] = json!(format!("@{peer}/{id}"));
                    started
                });
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.answer(client, request, result);
            })));
        });
    }

    /// Stops the turn of an agent here, renames its workspace or tab, or asks the user to close it.
    fn control(
        &mut self,
        tab: &str,
        params: &Value,
        other_computer: bool,
    ) -> Result<Value, String> {
        let has_agent = self.layout.tabs.get(tab).is_some_and(|t| t.agent.is_some());
        if has_agent && self.asleep.contains(tab) {
            match params["action"].as_str() {
                Some("sleep") => {
                    return Ok(json!({"note": "It is asleep already and wakes on a message."}))
                }
                Some("stop") | Some("set") => {
                    return Err(
                        "It is asleep: send it a message to wake it, then try again.".into(),
                    )
                }
                _ => {}
            }
        } else if !has_agent || !self.terms.contains_key(tab) {
            return Err("No such agent here. See list_agents.".into());
        }
        let name = line(params["name"].as_str().unwrap_or(""))
            .trim()
            .to_string();
        match params["action"].as_str() {
            Some("switch") => self.switch_agent(tab, params, other_computer),
            Some("stop") => {
                if let Some(term) = self.terms.get_mut(tab) {
                    term.write("\x1b");
                }
                Ok(
                    json!({"note": "Escape was pressed in the agent. If it still works, it was not interruptible right now."}),
                )
            }
            Some("rename") => {
                if name.is_empty() {
                    return Err("The name is empty.".into());
                }
                let name: String = name.chars().take(60).collect();
                if params["scope"] == "tab" {
                    let t = self
                        .layout
                        .tabs
                        .get_mut(tab)
                        .ok_or("There is no such tab")?;
                    t.name = Some(name);
                } else {
                    let (ws, _) = self.layout.place_of(tab).ok_or("There is no such tab")?;
                    self.layout.workspace_mut(&ws)?.custom_name = Some(name);
                }
                self.changed();
                self.save();
                Ok(json!({}))
            }
            Some("close") if !other_computer && self.may_close_at_once(tab, params) => {
                let session = self
                    .layout
                    .tabs
                    .get(tab)
                    .and_then(|t| t.agent.as_ref()?.session.clone());
                self.drop_tab(tab);
                self.save();
                Ok(json!({
                    "note": "The agent and its terminal are closed and its memory is free. Its folder and files are untouched.",
                    "session": session
                }))
            }
            Some("close") => {
                let caller = params["caller"].as_str().unwrap_or("").to_string();
                let caller = if other_computer {
                    format!("another computer {caller}")
                } else {
                    caller
                };
                let now = bus::now();
                let joins = !caller.is_empty()
                    && self
                        .close_asked
                        .values()
                        .any(|(at, by)| *by == caller && now - at < super::CLOSE_BATCH);
                self.close_asked.insert(tab.to_string(), (now, caller));
                self.state_dirty = true;
                if !joins {
                    let here = self.workspace_name_of(tab).unwrap_or_default();
                    let by = if other_computer {
                        "An agent of another computer"
                    } else {
                        "An agent"
                    };
                    self.notify(Some(tab), &here, &format!("{by} asks to close this one"));
                }
                Ok(
                    json!({"note": "The user was asked in shellrunner to close it. Nothing happens until they confirm; the folder and its files stay untouched."}),
                )
            }
            Some("sleep")
                if !other_computer
                    && self.may_close_at_once(tab, params)
                    && self.is_resting(tab) =>
            {
                self.put_to_sleep_now(tab);
                Ok(json!({
                    "note": "The agent sleeps and its memory is free. A message, a click or remote access wakes it with its session."
                }))
            }
            Some("sleep") => {
                let term = self.terms.get_mut(tab).ok_or("There is no such tab")?;
                term.sleep_asked = Some(bus::now());
                self.state_dirty = true;
                let here = self.workspace_name_of(tab).unwrap_or_default();
                let by = if other_computer {
                    "An agent of another computer"
                } else {
                    "An agent"
                };
                self.notify(
                    Some(tab),
                    &here,
                    &format!("{by} asks to put this one to sleep"),
                );
                Ok(
                    json!({"note": "The user was asked in shellrunner to put it to sleep. Nothing happens until they confirm."}),
                )
            }
            Some("set") => {
                let model = params["model"].as_str().map(str::trim).unwrap_or("");
                let effort = params["effort"].as_str().map(str::trim).unwrap_or("");
                if model.is_empty() && effort.is_empty() {
                    return Err("Say a model or an effort to set.".into());
                }
                if !model.is_empty() && !valid_model(model) {
                    return Err(format!("{model:?} is not a model name"));
                }
                if !effort.is_empty() && !valid_effort(effort) {
                    return Err(format!(
                        "{effort:?} is not an effort: use low, medium, high, xhigh or max"
                    ));
                }
                let mut pane = self.bus.pane(tab).ok_or("This agent is not known yet.")?;
                if pane.kind.as_deref().is_some_and(|k| k != "claude") {
                    return Err("Model and effort can only be set on Claude agents.".into());
                }
                let mut commands = Vec::new();
                if !model.is_empty() {
                    pane.model = Some(model.into());
                    commands.push(format!("/model {model}"));
                }
                if !effort.is_empty() {
                    pane.effort = Some(effort.into());
                    commands.push(format!("/effort {effort}"));
                }
                let _ = self.bus.save_pane(&pane);
                let term = self.terms.get_mut(tab).ok_or("There is no such tab")?;
                let idle = pane.status == "idle" && term.handover.is_none();
                if idle {
                    let now = bus::now();
                    for (i, c) in commands.into_iter().enumerate() {
                        term.typed.push((now + 2.0 * i as f64, c));
                    }
                    Ok(json!({"note": "Typed into the agent now."}))
                } else {
                    term.later.extend(commands);
                    Ok(
                        json!({"note": "It is working or changes its account: the commands are typed when its turn ends. A takeover or resume keeps the choice."}),
                    )
                }
            }
            _ => Err("Unknown action. Use stop, rename, sleep, close, set or switch.".into()),
        }
    }

    /// The other tabs whose closing the same caller asked for within a few seconds of `tab`.
    pub(super) fn close_batch(&self, tab: &str) -> Vec<String> {
        let Some((at, by)) = self.close_asked.get(tab).filter(|(_, by)| !by.is_empty()) else {
            return Vec::new();
        };
        let mut batch: Vec<String> = self
            .close_asked
            .iter()
            .filter(|(t, (when, who))| {
                t.as_str() != tab && who == by && (when - at).abs() < super::CLOSE_BATCH
            })
            .map(|(t, _)| t.clone())
            .collect();
        batch.sort();
        batch
    }

    /// Whether the caller, as the host found it, may close `tab` without asking the user, once its
    /// agent rests or sleeps: the Claude desktop app, the agent that started it, or, for any agent
    /// that was started by another one, a session the user opened.
    fn may_close_at_once(&self, tab: &str, params: &Value) -> bool {
        let resting = self.asleep.contains(tab) || self.is_resting(tab);
        resting && self.may_steer(tab, params)
    }

    /// Whether the caller may act on the agent in `tab` without asking the user.
    pub(super) fn may_steer(&self, tab: &str, params: &Value) -> bool {
        match params["caller"].as_str().unwrap_or("") {
            "" => false,
            "desktop" => true,
            caller => {
                let its_own = self
                    .bus
                    .pane(tab)
                    .is_some_and(|p| p.starter.as_deref() == Some(caller));
                its_own || self.was_started(tab) && self.opened_by_user(caller)
            }
        }
    }

    /// Whether another agent or the Claude desktop app started the agent in `tab`, and the user did
    /// not take it: pinned its workspace or made its terminal a workspace of their own.
    fn was_started(&self, tab: &str) -> bool {
        let noted = self.layout.tabs.get(tab).map(|t| t.started_by.is_some());
        noted == Some(true) && !self.is_pinned(tab) && !self.taken_by_user(tab)
    }

    /// Whether the user opened the session in `tab`: nothing the host knows says that it was started.
    /// Versions before 0.5.0 noted no starter; there the first prompt of the conversation tells.
    fn opened_by_user(&self, tab: &str) -> bool {
        let Some(t) = self.layout.tabs.get(tab) else {
            return false;
        };
        let pane = self.bus.pane(tab).unwrap_or_default();
        let started = t.started_by.is_some()
            || pane.started_by.is_some()
            || pane.starter.is_some()
            || self.works_on_task(tab);
        let kept = t.agent.as_ref().and_then(|a| a.transcript.as_deref());
        !started
            && ![pane.transcript.as_deref(), kept]
                .into_iter()
                .flatten()
                .any(|path| began_as_task(Path::new(path)))
    }

    /// Starts an agent and answers the request. `by` is the agent of this computer that asks.
    /// A worktree is made off the host's loop, as it waits for the remote.
    fn start_agent(&mut self, client: u64, request: Value, params: &Value, message: Message) {
        let start = match self.plan_start(params, message) {
            Ok(start) => start,
            Err(e) => return self.answer(client, request, Err(e)),
        };
        let Some(prepare) = start.prepare() else {
            let result = self.launch_start(start, None);
            return self.answer(client, request, result);
        };
        let tx = self.tx.clone();
        self.runtime.spawn_blocking(move || {
            let made = prepare.run();
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                let made = made.map_err(|e| core.guide.explain(start.kind, &start.model, e));
                let result = made.and_then(|made| core.launch_start(start, made));
                core.answer(client, request, result);
            })));
        });
    }

    /// Checks what a new agent is asked to be, without starting or making anything.
    pub(super) fn plan_start(&self, params: &Value, message: Message) -> Result<Start, String> {
        let here = self.computer_name();
        if !self.settings.consented {
            return Err(format!(
                "shellrunner's hooks are not set up on {here}: choose Set up in its settings"
            ));
        }
        if message.text.trim().is_empty() {
            return Err("The task is empty.".into());
        }
        let folder = params["folder"].as_str().unwrap_or("").trim();
        let folder = match folder.strip_prefix("~") {
            Some(rest) => self.home.clone() + rest,
            None => folder.to_string(),
        };
        if folder.is_empty() || !std::path::Path::new(&folder).is_dir() {
            return Err(format!("There is no folder {folder:?} on {here}"));
        }
        let filled = |key: &str| {
            let value = params[key].as_str().map(str::trim);
            value.filter(|v| !v.is_empty()).map(str::to_owned)
        };
        let kind = provider(params)?;
        if kind != "claude" {
            let Other {
                model,
                effort,
                account,
                mcp,
                lite,
            } = self.plan_other(kind, params, &folder)?;
            return Ok(Start {
                message,
                kind,
                folder,
                worktree: filled("worktree"),
                name: filled("name"),
                model,
                effort,
                account,
                tools: Vec::new(),
                skills: Vec::new(),
                servers: None,
                mcp,
                lite,
                task: None,
                helper: false,
            });
        }
        let model = match params["model"].as_str().map(str::trim) {
            None | Some("") => "sonnet",
            Some(m) if valid_model(m) => m,
            Some(m) => return Err(format!("{m:?} is not a model name")),
        };
        if let Some(gone) = self.guide.refuses(model) {
            return Err(gone);
        }
        let effort = match params["effort"].as_str().map(str::trim) {
            None | Some("") => "medium",
            Some("default") => "",
            Some(e) if valid_effort(e) => e,
            Some(e) => {
                return Err(format!(
                    "{e:?} is not an effort: use low, medium, high, xhigh or max"
                ))
            }
        };
        let account = self.account_for(params["account"].as_str().unwrap_or("").trim())?;
        let lite = match params["profile"].as_str().map(str::trim) {
            None | Some("") | Some("lite") => true,
            Some("full") => false,
            Some(p) => return Err(format!("{p:?} is not a profile: use lite or full")),
        };
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
        let mcp = listed(params, "mcp", plain)?;
        let mut tools = listed(params, "tools", |c| {
            c.is_ascii_alphanumeric() || "_-:*().@/".contains(c)
        })?;
        let skills = listed(params, "skills", plain)?;
        if !lite && (!mcp.is_empty() || !tools.is_empty() || !skills.is_empty()) {
            return Err("mcp, tools and skills only apply to the lite profile".into());
        }
        if lite && tools.is_empty() {
            tools = super::agents::working_tools();
        }
        let servers = if lite {
            Some(crate::install::lean_mcp_servers(
                &account,
                &mcp,
                &self.settings.shared_mcp,
            )?)
        } else {
            None
        };
        let worktree = filled("worktree");
        if worktree.is_some() && !self.share_trust(&account, &folder) {
            return Err(format!(
                "Claude does not trust {folder:?} yet, so no worktree is made there: open Claude in it once and accept the trust question."
            ));
        }
        Ok(Start {
            message,
            kind,
            folder,
            worktree,
            name: filled("name"),
            model: model.to_string(),
            effort: effort.to_string(),
            account,
            tools,
            skills,
            servers,
            mcp,
            lite,
            task: None,
            helper: false,
        })
    }

    /// Opens a workspace with a new agent: a Claude finds its task in its inbox, any other in a
    /// file its first prompt names.
    pub(super) fn launch_start(
        &mut self,
        start: Start,
        made: Option<crate::worktree::Made>,
    ) -> Result<Value, String> {
        let here = self.computer_name();
        let Start {
            mut message,
            kind,
            folder,
            worktree,
            name,
            model,
            effort,
            account,
            tools,
            skills,
            servers,
            mcp,
            lite,
            task,
            helper,
        } = start;
        let claude = kind == "claude";
        let folder = made.as_ref().map_or(folder, |m| m.path.clone());
        let created = self.create_workspace(&json!({
            "account": if claude { account.clone() } else { self.default_account() },
            "cwd": folder,
            "name": name,
        }))?;
        let tab = created["tab"].as_str().unwrap_or("").to_string();
        let from = message
            .workspace
            .clone()
            .or_else(|| self.workspace_name_of(&message.from))
            .unwrap_or_else(|| "another agent".into());
        if let Some(t) = self.layout.tabs.get_mut(&tab) {
            t.account = account.clone();
            t.started_by = Some(from.clone());
            t.own_tree = made
                .as_ref()
                .filter(|_| task.is_none())
                .map(|m| crate::model::OwnTree {
                    repo: m.repo.clone(),
                    path: m.path.clone(),
                    branch: worktree.unwrap_or_default(),
                    at: crate::bus::now(),
                });
        }
        if let Some(ws) = created["workspace"].as_str() {
            self.layout.workspace_mut(ws)?.starter = Some(message.from.clone());
        }
        self.changed();
        self.save();
        if let Some(id) = &task {
            message.text.push_str(&self.task_rules(id));
        }
        let mut pane = self.bus.pane(&tab).unwrap_or_default();
        pane.pane = tab.clone();
        pane.profile = Some(if lite { "lite" } else { "full" }.into());
        pane.skills = skills;
        if !claude {
            // Known as ended until its process is found, like one that takes over.
            pane.kind = Some(kind.into());
            pane.chosen_for = Some(kind.into());
            pane.status = "ended".into();
        }
        pane.mcp = mcp;
        let _ = self.bus.save_pane(&pane);
        let mut light = Vec::new();
        if claude {
            light = self.light_args(&tab)?;
            self.bus.send(&tab, &message).map_err(|e| e.to_string())?;
        }
        let mut pane = self.bus.pane(&tab).unwrap_or_default();
        pane.pane = tab.clone();
        pane.model = Some(model.clone()).filter(|m| !m.is_empty());
        pane.effort = Some(effort.clone()).filter(|e| !e.is_empty());
        pane.task = task;
        pane.helper = helper;
        pane.started_by = Some(from.clone());
        if let Some(servers) = &servers {
            pane.mcp_config = Some(providers::write_servers(&tab, servers)?);
            pane.tools = Some(tools.join(",")).filter(|t| !t.is_empty());
        }
        pane.starter = Some(message.from.clone());
        let _ = self.bus.save_pane(&pane);
        let trusted = match claude {
            true => self.share_trust(&account, &folder),
            false => self.trusts(kind, &account, &folder),
        };
        let (var, value, argv) = match claude {
            true => {
                let mut argv = vec!["claude".to_string(), format!("{NEW_TASK} {from}.")];
                argv.extend(super::agents::chosen_flags(&pane));
                argv.extend(light);
                ("CLAUDE_CONFIG_DIR", self.config_dir(&account), argv)
            }
            false => match self.first_line(&tab, kind, &account, &pane, &folder, &message) {
                Ok(line) => line,
                Err(e) => {
                    self.drop_tab(&tab);
                    self.save();
                    return Err(e);
                }
            },
        };
        let line = crate::term::command_line(cfg!(windows), None, var, value.as_deref(), &argv);
        let term = self
            .terms
            .get_mut(&tab)
            .ok_or("The terminal did not start")?;
        term.write(&line);
        term.enters.push(bus::now() + 0.2);
        term.starting = !claude;
        let mut started = json!({"id": tab, "computer": here});
        let mut notes = Vec::new();
        if let Some(made) = made {
            started["worktree"] = json!(made.path);
            started["base"] = json!({"branch": made.base, "commit": made.commit});
            notes.extend(made.note);
        }
        if !trusted {
            term.waiting = true;
            self.state_dirty = true;
            notes.push(format!(
                "{} first asks on {here} whether it may trust the folder; the task starts once that is answered.",
                super::agents::agent_name(kind)
            ));
        }
        if !notes.is_empty() {
            started["note"] = json!(notes.join(" "));
        }
        Ok(started)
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
        let mut sent = params(&pane);
        sent["desktop"] = request["params"]["desktop"].clone();
        let answer = link.request(method, sent);
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let result = tokio::time::timeout(Duration::from_secs(10), answer)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_else(|| Err("That computer is not reachable".into()))
                .map_err(older);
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
                let (takes, old, theirs) = match theirs {
                    Some(Ok(v)) => (
                        v["takes"] == true,
                        v.get("chef").is_some(),
                        v["agents"].as_array().cloned().unwrap_or_default(),
                    ),
                    _ => (false, false, Vec::new()),
                };

                for mut agent in theirs {
                    agent["id"] = json!(format!("@{id}/{}", agent["id"].as_str().unwrap_or("")));
                    agent["computer"] = json!(name);
                    agent["system"] = json!(system);
                    agent["takes_messages"] = json!(takes);
                    agents.push(agent);
                }
                let mut computer = json!({"name": name, "system": system, "reachable": reachable,
                    "takes_messages": takes});
                if old {
                    computer["note"] = json!("It runs an older shellrunner: update shellrunner there before handing it tasks.");
                }
                listed.push(computer);
            }
            let result = json!({"computer": own, "computers": listed, "agents": agents});
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.answer(client, request, Ok(result));
            })));
        });
    }

    /// Whether agents of the computer behind `client` may act here.
    pub(super) fn lets_in(&self, client: u64) -> Result<(), String> {
        if !self.is_computer(client) {
            return Err("Only computers of the group may ask".into());
        }
        if !self.settings.agents_from_others {
            return Err(format!(
                "{} does not take messages from agents of other computers",
                self.computer_name()
            ));
        }
        Ok(())
    }

    /// Starts an agent another computer of the group asks for.
    pub(super) fn start_for_peer(&mut self, client: u64, request: Value) {
        let params = request["params"].clone();
        let message = self
            .lets_in(client)
            .and_then(|()| self.message_of(client, &params["message"]));
        let message = match message {
            Ok(message) => message,
            Err(e) => return self.answer(client, request, Err(e)),
        };
        let text = |key: &str| line(params[key].as_str().unwrap_or(""));
        let asked = json!({"folder": text("folder"), "account": text("account"),
            "name": text("name"), "worktree": text("worktree"),
            "model": text("model"), "effort": text("effort"), "provider": text("provider"),
            "profile": text("profile"), "mcp": params["mcp"], "tools": params["tools"]});
        self.start_agent(client, request, &asked, message);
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
        self.lets_in(client)?;
        if method == "peer.subscribe" {
            return Err(format!(
                "{} runs a newer shellrunner without subscriptions: nobody waits for an agent there. Update shellrunner on this computer too.",
                self.computer_name()
            ));
        }
        if method == "peer.control" {
            let pane = params["pane"].as_str().unwrap_or("").to_string();
            return self.control(&pane, params, true);
        }
        let pane = params["pane"].as_str().unwrap_or("");
        let agent = agents
            .iter()
            .find(|a| a.pane == pane)
            .ok_or("No such agent on that computer. See list_agents.")?;
        if method == "peer.transcript" && params["details"] == true {
            return Ok(crate::agent_cli::agent_details(agent));
        }
        if method == "peer.transcript" {
            let last = params["last"].as_u64().unwrap_or(10).clamp(1, 50) as usize;
            let path = agent.transcript.as_deref().ok_or("No transcript yet.")?;
            let text = crate::agent_cli::transcript_tail(std::path::Path::new(path), last);
            return Ok(json!({"text": text}));
        }
        let message = self.message_of(client, &params["message"])?;
        self.bus.send(pane, &message).map_err(|e| e.to_string())?;
        Ok(json!({}))
    }

    /// A message of another computer's agent, made safe for this one.
    fn message_of(&self, client: u64, sent: &Value) -> Result<Message, String> {
        let sender = self
            .clients
            .get(&client)
            .and_then(|c| c.device.clone())
            .ok_or("Unknown computer")?;
        let sent: Message = serde_json::from_value(sent.clone()).map_err(|_| "No message")?;
        if !bus::valid_id(&sent.from) {
            return Err("No sender".into());
        }
        let system = self
            .devices
            .known
            .get(&sender)
            .and_then(|k| k.system.clone());
        let name = line(&self.member_name(&sender));
        Ok(Message {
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
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conversation_that_began_with_a_task_is_known() {
        let dir = std::env::temp_dir().join(format!("shellrunner-began-{}", bus::unique()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("session.jsonl");
        let began = |first: Value| {
            let lines = [
                json!({"type": "mode"}),
                json!({"type": "user", "isMeta": true, "message": {"content": "a hook"}}),
                json!({"type": "user", "message": {"content": first}}),
                json!({"type": "user", "message": {"content": "[shellrunner] New task from x."}}),
            ];
            std::fs::write(&file, lines.map(|l| l.to_string()).join("\n")).unwrap();
            began_as_task(&file)
        };
        assert!(began(json!("[shellrunner] New task from lead.")));
        assert!(began(
            json!([{"type": "text", "text": "[shellrunner] New task from lead."}])
        ));
        assert!(!began(json!("Fix the login")));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!began_as_task(&file));
    }
}
