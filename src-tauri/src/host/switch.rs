//! Accounts that somebody names: for a task that is handed out, for an agent's own session, or for
//! another agent, awake or asleep.

use std::path::Path;

use serde_json::{json, Value};

use super::agents::{account_of_kind, agent_name};
use super::Core;
use crate::accounts::Account;
use crate::bus::{self, PaneState};

/// Whether an agent goes on with the same session on `to`, instead of in a new conversation.
fn same_session(pane: &PaneState, to: &str) -> bool {
    pane.kind.as_deref().unwrap_or("claude") == "claude" && to.starts_with(".claude")
}

fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

impl Core {
    /// The visible account of that name, as the user sees it or as its folder is called.
    pub(super) fn account_named(&self, name: &str) -> Option<&Account> {
        let name = name.trim().to_lowercase();
        self.visible_accounts()
            .find(|a| self.settings.name_of(&a.id).to_lowercase() == name)
            .or_else(|| {
                self.visible_accounts().find(|a| {
                    let id = a.id.to_lowercase();
                    id == name
                        || id == format!(".{name}")
                        || bus::account_name(Some(&a.id)).to_lowercase() == name
                })
            })
    }

    pub(super) fn login_expired(&self, id: &str) -> bool {
        self.usage.by_account.get(id).is_some_and(|u| u.expired)
    }

    /// Until when an account is at its limit, by its usage or by an agent that ran into it.
    pub(super) fn full_account(&self, id: &str, now: f64) -> Option<f64> {
        let usage = self.usage.by_account.get(id);
        let met = self.exhausted.get(id).copied().filter(|until| *until > now);
        let used_up = usage.and_then(|u| crate::limits::full_until(u, now));
        met.into_iter().chain(used_up).reduce(f64::max)
    }

    /// The id of the account somebody named, or why nothing can run there. A named account counts
    /// as the user's own choice: it may be the main one, and "takes over" does not matter.
    pub(super) fn named_account(&self, name: &str, kind: Option<&str>) -> Result<String, String> {
        let fits = |a: &&Account| kind.is_none_or(|kind| a.kind == kind);
        let named = self.account_named(name);
        if let (Some("claude"), Some(other)) = (kind, named.filter(|a| !fits(a))) {
            return Err(format!(
                "There is no Claude account called \"{}\": it is one of {}, so pass provider {} with it.",
                name.trim(),
                agent_name(other.kind),
                other.kind
            ));
        }
        let Some(account) = named.filter(fits) else {
            let names: Vec<String> = self
                .visible_accounts()
                .filter(fits)
                .map(|a| self.settings.name_of(&a.id))
                .collect();
            let known = match names.len() {
                0 => String::new(),
                1 => format!(" The only one is {}.", names[0]),
                _ => format!(" There are {}.", listed(&names)),
            };
            let kind = kind.map(|kind| format!("{} account", agent_name(kind)));
            let kind = kind.as_deref().unwrap_or("account");
            return Err(format!(
                "There is no {kind} called \"{}\".{known}",
                name.trim()
            ));
        };
        if self.login_expired(&account.id) {
            let program = match account.kind {
                "codex" => "codex",
                _ => "claude",
            };
            return Err(format!(
                "The login of {} has expired: start {program} once.",
                self.settings.name_of(&account.id)
            ));
        }
        let now = bus::now();
        match self.full_account(&account.id, now) {
            Some(until) => Err(format!(
                "{} is at its usage limit and has room again in {}.",
                self.settings.name_of(&account.id),
                super::brief::say((until - now).max(0.0) as u64)
            )),
            None => Ok(account.id.clone()),
        }
    }

    /// The account `tab` can go on with, by its name or, without one, the one `pick` takes.
    fn way_to(&self, tab: &str, name: &str) -> Result<String, String> {
        let pane = self.bus.pane(tab).ok_or("This agent is not known yet.")?;
        if pane.kind.as_deref() == Some("opencode") {
            return Err("OpenCode has no accounts in shellrunner.".into());
        }
        let from = account_of_kind(pane.kind.as_deref(), pane.account.as_deref());
        let from_name = self.settings.name_of(&from);
        let stays = |why: String| format!("{why} The agent stays on {from_name}.");
        let to = match name.trim() {
            "" => {
                let (now, handed_out) = (bus::now(), self.is_handed_out(tab));
                self.pick(&from, now, handed_out).ok_or_else(|| {
                    let why = self.why_none(&from, handed_out, now);
                    stays(format!("No other account has room.{why}"))
                })?
            }
            name if self.account_named(name).is_some_and(|a| a.id == from) => {
                return Err(format!("The agent already runs on {from_name}."));
            }
            name => self.named_account(name, None).map_err(stays)?,
        };
        if let Some(h) = self.terms.get(tab).and_then(|t| t.handover.as_ref()) {
            return Err(format!(
                "The agent is on its way to {} already.",
                self.settings.name_of(&h.to)
            ));
        }
        if self.is_starting(tab) {
            return Ok(to);
        }
        if pane.status == "ended" {
            return Err(stays("It is just starting: try again in a moment.".into()));
        }
        if !pane
            .session_id
            .as_deref()
            .is_some_and(bus::valid_session_id)
        {
            return Err(stays(
                "shellrunner does not know its session yet: it needs a prompt first.".into(),
            ));
        }
        if self.asleep.contains(tab) && !same_session(&pane, &to) {
            return Err(stays(
                "It is asleep, and there it would begin a new conversation: send it a message to \
                 wake it, then try again."
                    .into(),
            ));
        }
        Ok(to)
    }

    /// The user moves a chat to another account.
    pub(super) fn switch_chat(&mut self, tab: &str, name: &str) -> Result<String, String> {
        let to = self.way_to(tab, name)?;
        self.move_agent(tab, &to, false)
    }

    /// Moves an agent to an account that `way_to` allowed, and says when it does.
    /// `goes_on` tells it to pick up its work there; otherwise it waits as it did before.
    fn move_agent(&mut self, tab: &str, to: &str, goes_on: bool) -> Result<String, String> {
        self.switch_asked.remove(tab);
        self.state_dirty = true;
        let pane = self.bus.pane(tab).ok_or("This agent is not known yet.")?;
        let to_name = self.settings.name_of(to);
        if self.is_starting(tab) {
            self.start_anew(tab, to)?;
            return Ok(format!(
                "It had not begun: it starts anew on {to_name}, with the same task in the same folder."
            ));
        }
        if self.asleep.contains(tab) {
            self.move_sleeper(tab, to);
            return Ok(format!(
                "It is asleep and wakes on {to_name}, with its conversation."
            ));
        }
        let mut event = serde_json::to_value(&pane).map_err(|e| e.to_string())?;
        event["target"] = json!(to);
        self.begin_handover(tab, &event, false);
        let term = self.terms.get_mut(tab).ok_or("There is no such agent.")?;
        let draft = term.input.has_draft();
        let handover = term.handover.as_mut().ok_or("The move could not start.")?;
        handover.quiet = !goes_on && same_session(&pane, to);
        Ok(match pane.status.as_str() {
            "working" | "asking" => {
                format!("It is working: it goes on on {to_name} once its turn has ended.")
            }
            _ if draft => {
                format!("It goes on on {to_name} once the text in its input is sent or cleared.")
            }
            _ => format!("It goes on on {to_name} now."),
        })
    }

    /// Points a sleeping Claude at another account; it is resumed there when it wakes.
    fn move_sleeper(&mut self, tab: &str, to: &str) {
        let dir = self.config_dir(to);
        let Some(t) = self.layout.tabs.get_mut(tab) else {
            return;
        };
        t.account = to.to_string();
        self.waits_on(tab, to);
        let Some(t) = self.layout.tabs.get_mut(tab) else {
            return;
        };
        let Some(agent) = t.agent.as_mut() else {
            return;
        };
        agent.config_dir = dir;
        let agent = agent.clone();
        let transcript = agent.transcript.as_deref().map(Path::new);
        if let (Some(file), Some(session)) = (transcript, agent.session.as_deref()) {
            if let Err(e) = crate::install::claim_session(to, file, session) {
                crate::log::note(&format!("could not hand the session to the account: {e}"));
            }
        }
        self.changed();
        self.save();
        self.put_to_sleep(tab);
    }

    /// An agent hands its own session over. Codex shares one process between its terminals, so
    /// there the helper names the terminal, which it knows from the session of the call.
    /// The terminal of the agent that asks for something about itself. Codex terminals of one account
    /// share a process, so for them the agent's own helper says which one it is.
    pub(super) fn asks_for_itself(&self, client: u64, claimed: &str) -> Result<String, String> {
        let codex = |p: &PaneState| p.kind.as_deref() == Some("codex");
        let shared =
            self.terms.contains_key(claimed) && self.bus.pane(claimed).is_some_and(|p| codex(&p));
        match shared {
            true => Ok(claimed.to_string()),
            false => self
                .caller(client, claimed)
                .ok_or("shellrunner could not tell who asks, so nothing was done.".into()),
        }
    }

    pub(super) fn hand_over(&mut self, client: u64, params: &Value) -> Result<Value, String> {
        let tab = self.asks_for_itself(client, params["pane"].as_str().unwrap_or(""))?;
        let to = self.way_to(&tab, params["account"].as_str().unwrap_or(""))?;
        let mut pane = self.bus.pane(&tab).unwrap_or_default();
        pane.note = params["note"].as_str().map(str::to_owned);
        self.bus.save_pane(&pane).map_err(|e| e.to_string())?;
        self.move_agent(&tab, &to, true)?;
        Ok(json!(format!(
            "Handover requested. End your turn now; shellrunner continues on {}.",
            self.settings.name_of(&to)
        )))
    }

    /// `control_agent` with switch: moves an agent the caller may steer, else asks the user.
    pub(super) fn switch_agent(
        &mut self,
        tab: &str,
        params: &Value,
        other_computer: bool,
    ) -> Result<Value, String> {
        let name = params["account"].as_str().unwrap_or("").trim();
        if name.is_empty() {
            return Err("Say in account where it goes on, by a name from account_limits.".into());
        }
        let to = self.way_to(tab, name)?;
        if !other_computer && self.may_steer(tab, params) {
            return Ok(json!({"note": self.move_agent(tab, &to, false)?}));
        }
        let to_name = self.settings.name_of(&to);
        self.switch_asked.insert(tab.to_string(), to);
        self.state_dirty = true;
        let here = self.workspace_name_of(tab).unwrap_or_default();
        let by = match other_computer {
            true => "An agent of another computer",
            false => "An agent",
        };
        let asks = format!("{by} asks to move this one to {to_name}");
        self.notify(Some(tab), &here, &asks);
        Ok(json!({"note": format!(
            "The user was asked in shellrunner to move it to {to_name}. Nothing happens until they confirm."
        )}))
    }

    /// The user's answer to `switch_agent`.
    pub(super) fn answer_switch(&mut self, tab: &str, moves: bool) -> Result<Value, String> {
        let asked = self.switch_asked.remove(tab);
        self.state_dirty = true;
        if moves {
            let to = asked.ok_or("Nobody asks for that any more")?;
            let to = self.way_to(tab, &to)?;
            self.move_agent(tab, &to, false)?;
        }
        Ok(json!({}))
    }

    /// An agent that waits for the end of its turn to move ran into its limit: it goes on with its
    /// work on the account it was to move to, or on any other if that is full too.
    pub(super) fn limit_before_switch(&mut self, tab: &str, now: f64) {
        let pending = self.terms.get(tab).and_then(|t| t.handover.as_ref());
        let Some(to) = pending
            .filter(|h| h.switching_to().is_none())
            .map(|h| h.to.clone())
        else {
            return;
        };
        let full = self.full_account(&to, now).is_some();
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        match term.handover.as_mut() {
            Some(h) if !full => {
                h.limit = true;
                h.quiet = false;
            }
            _ => term.handover = None,
        }
    }

    /// The turn is over and the agent is about to be ended. Returns why it stays after all.
    pub(super) fn before_exit(&mut self, tab: &str, now: f64) -> Option<String> {
        let h = self.terms.get(tab)?.handover.as_ref();
        if let Some(h) = h.filter(|h| !h.limit) {
            if self.full_account(&h.to, now).is_some() {
                return Some(format!(
                    "{} reached its usage limit in the meantime; the agent stays on {}.",
                    self.settings.name_of(&h.to),
                    self.settings.name_of(&h.from)
                ));
            }
        }
        let term = self.terms.get_mut(tab)?;
        // The new start takes model and effort from the pane; typed now they would hit the shell.
        term.typed.clear();
        term.later.clear();
        None
    }

    /// Wakes an agent that came up without a prompt for the messages that arrived meanwhile.
    pub(super) fn nudge_after_switch(&mut self, tab: &str) {
        if !self.bus.has_messages(tab) || self.post_messages(tab) {
            return;
        }
        if let Some(term) = self.terms.get_mut(tab) {
            term.input
                .queue("[shellrunner] New message.", true, bus::now());
        }
    }
}
