//! Agents whose account is full and that no other account could take over: they wait for the
//! reset, also asleep and across restarts, and then go on.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::agents::{account_of_kind, agent_name};
use super::usage::Asked;
use super::Core;
use crate::bus::{self, PaneState};

/// Seconds an agent may take to come up, or to begin once it was told to go on.
const BEGINS_WITHIN: f64 = 180.0;
/// Seconds an agent rests after its last sign before it is told something.
const RESTS: f64 = 3.0;
/// Rounds of the host lie further apart than this only if the computer slept.
const SLEPT: f64 = 30.0;
/// A limit met this soon after the agent was told to go on had not reset for it.
const REFUSED_WITHIN: f64 = 600.0;
const RETRY_AFTER: f64 = 1800.0;
const RETRY_AT_MOST: f64 = 6.0 * 3600.0;

const GO_ON: &str = "Your usage limit has reset. Go on with the work it stopped and do not repeat \
what is already done. If nothing is open, just say so.";

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub(super) struct Wait {
    account: String,
    session: Option<String>,
    /// Until when its own account is full.
    full: f64,
    /// When it goes on, there or on another account.
    pub(super) until: f64,
    /// How often in a row it was told to go on and found the limit still full.
    refused: u32,
    not_before: f64,
    /// Its process ended since: what that one had planned no longer counts.
    restarted: bool,
    woken: Option<f64>,
    sent: Option<f64>,
    /// When it began to work after it was told to.
    running: Option<f64>,
    /// A move to another account failed, so only its own reset counts.
    stays: bool,
    /// The user was told that it does not go on.
    told: bool,
    /// The user called it off.
    off: bool,
}

pub(super) struct Resets {
    waits: HashMap<String, Wait>,
    /// Since when an account that somebody waits for has room.
    free: HashMap<String, f64>,
    looked: f64,
    /// When the computer or the host last came up.
    awake: f64,
}

/// Seconds after a reset, or after the computer slept, before an agent is told to go on.
fn settles() -> f64 {
    crate::paths::reset_settles_secs()
}

/// Seconds within which the limits should confirm the reset, or Claude Code go on by itself if it
/// said it would.
fn proven_within() -> f64 {
    4.0 * settles()
}

impl Resets {
    pub(super) fn load(bus: &bus::Bus) -> Resets {
        Resets {
            waits: bus::read_json(&bus.waits_path()).unwrap_or_default(),
            free: HashMap::new(),
            looked: 0.0,
            awake: 0.0,
        }
    }

    /// The accounts that were full when the last host ended.
    pub(super) fn full(&self, now: f64) -> HashMap<String, f64> {
        let mut full: HashMap<String, f64> = HashMap::new();
        for wait in self.waits.values().filter(|w| w.full > now) {
            let until = full.entry(wait.account.clone()).or_default();
            *until = until.max(wait.full);
        }
        full
    }
}

/// What Claude Code noted in the conversation about going on after its last full limit.
#[derive(Debug, PartialEq)]
enum Plan {
    None,
    GoesOn,
    Cancelled,
}

fn plan_in(transcript: &str) -> Plan {
    let mut plan = Plan::None;
    for line in transcript.lines() {
        let limit = line.contains("\"isApiErrorMessage\":true") && line.contains("\"rate_limit\"");
        if !limit && !line.contains("ontinu") {
            continue;
        }
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if record["isApiErrorMessage"] == true && record["error"] == "rate_limit" {
            // Another refusal while it waits changes nothing about the plan.
            if plan == Plan::Cancelled {
                plan = Plan::None;
            }
            continue;
        }
        if record["type"] != "system" {
            continue;
        }
        let said = record["content"].as_str().unwrap_or("");
        let by_user = ["/rate-limit-options to wait again", "was turned off"];
        if said.contains("continue automatically at") || said.contains("continuing automatically") {
            plan = Plan::GoesOn;
        } else if said.starts_with("Automatic continue") {
            plan = match by_user.iter().any(|part| said.contains(part)) {
                true => Plan::Cancelled,
                false => Plan::None,
            };
        } else if said.contains("Continuing automatically") {
            plan = Plan::None;
        }
    }
    plan
}

fn no_hooks(pane: &PaneState) -> bool {
    bus::no_hooks(pane.kind.as_deref())
}

impl Core {
    /// When the agent in a terminal goes on, if it waits for a reset.
    pub(super) fn goes_on_at(&self, tab: &str) -> Option<f64> {
        let wait = self.resets.waits.get(tab)?;
        (!wait.off && wait.sent.is_none() && wait.until > 0.0).then_some(wait.until)
    }

    /// Whether the agent was told to go on after a reset and has not begun yet.
    pub(super) fn told_to_go_on(&self, tab: &str) -> bool {
        let wait = self.resets.waits.get(tab);
        wait.is_some_and(|w| w.sent.is_some() && w.running.is_none())
    }

    fn save_waits(&mut self) {
        let _ = bus::write_json(&self.bus.waits_path(), &self.resets.waits);
        self.state_dirty = true;
    }

    /// Whether a full limit stopped work here that has to go on: not that of a task which was
    /// handed in or which waits for an answer of the user.
    fn has_work(&self, tab: &str) -> bool {
        let over = self.works_on_task(tab) && self.task_of(tab).is_none();
        !over && !self.asks_user(tab)
    }

    /// The agent ran into a full limit, maybe right after it was told to go on.
    pub(super) fn waits_for_reset(&mut self, tab: &str, pane: &PaneState, now: f64) {
        if !self.has_work(tab) {
            return;
        }
        let account = account_of_kind(pane.kind.as_deref(), pane.account.as_deref());
        let before = self.resets.waits.get(tab).filter(|w| !w.off);
        let told = before.and_then(|w| w.sent);
        let refused = match before {
            Some(w) if told.is_some_and(|at| now - at < REFUSED_WITHIN) => w.refused + 1,
            Some(w) if told.is_none() && w.account == account => w.refused,
            _ => 0,
        };
        let not_before = match (told, before) {
            (Some(_), _) if refused > 0 => {
                let pause = RETRY_AFTER * f64::from(1u32 << (refused - 1).min(4));
                now + pause.min(RETRY_AT_MOST)
            }
            (None, Some(w)) => w.not_before,
            _ => 0.0,
        };
        let wait = Wait {
            session: pane.session_id.clone(),
            refused,
            not_before,
            stays: before.is_some_and(|w| w.stays && w.account == account),
            account,
            ..Wait::default()
        };
        self.resets.waits.insert(tab.to_string(), wait);
        self.reckon(tab, now);
        self.save_waits();
    }

    pub(super) fn stop_waiting(&mut self, tab: &str) {
        if self.resets.waits.remove(tab).is_some() {
            self.save_waits();
        }
    }

    /// A sleeping agent was moved to another account and waits for that one now.
    pub(super) fn waits_on(&mut self, tab: &str, account: &str) {
        self.note_wait(tab, |w| {
            w.account = account.into();
            (w.full, w.not_before, w.stays) = (0.0, 0.0, false);
        });
    }

    /// A move to another account failed: the agent waits for its own reset.
    pub(super) fn waits_here(&mut self, tab: &str) {
        if let Some(wait) = self.resets.waits.get_mut(tab) {
            wait.stays = true;
            self.save_waits();
        }
    }

    /// The status of an agent changed: whoever works or asks waits no longer.
    pub(super) fn wait_turned(&mut self, tab: &str, status: &str, now: f64) {
        let Some(wait) = self.resets.waits.get_mut(tab) else {
            return;
        };
        match status {
            "working" if wait.sent.is_some() => {
                wait.running = Some(now);
                self.save_waits();
            }
            "working" => self.stop_waiting(tab),
            "idle" | "asking" if wait.running.is_some() => self.stop_waiting(tab),
            _ => {}
        }
    }

    /// The user pressed a key: `Esc` and `Ctrl+C` in an empty input call the work off. While the
    /// program shows a menu instead of its input, they only close that.
    pub(super) fn wait_key(&mut self, tab: &str, data: &str) {
        if !matches!(data, "\x1b" | "\x03") || self.goes_on_at(tab).is_none() {
            return;
        }
        let term = self.terms.get(tab);
        if term.is_some_and(|t| t.screen.input_empty() == Some(true)) {
            self.call_off(tab);
        }
    }

    fn call_off(&mut self, tab: &str) {
        self.note_wait(tab, |w| w.off = true);
    }

    /// The other accounts that may take this agent over, with room or not.
    fn others_for(&self, tab: &str, from: &str) -> Vec<String> {
        let handed_out = self.is_handed_out(tab);
        self.visible_accounts()
            .filter(|a| a.id != from && self.settings.takes_over(&a.id))
            .filter(|a| !(handed_out && self.is_kept_free(&a.id)))
            .map(|a| a.id.clone())
            .collect()
    }

    /// Works out when an agent goes on. Once an account has room, the last time stays.
    fn reckon(&mut self, tab: &str, now: f64) {
        let Some(wait) = self.resets.waits.get(tab).cloned() else {
            return;
        };
        let own = self.full_account(&wait.account, now);
        let mut times = vec![own.map(|at| at.max(wait.not_before))];
        if own.is_none() && wait.not_before > now {
            times = vec![Some(wait.not_before)];
        }
        if !wait.stays {
            let others = self.others_for(tab, &wait.account);
            times.extend(others.iter().map(|id| self.full_account(id, now)));
        }
        let first = times.into_iter().collect::<Option<Vec<f64>>>();
        let first = first.and_then(|all| all.into_iter().reduce(f64::min));
        let Some(wait) = self.resets.waits.get_mut(tab) else {
            return;
        };
        let moved = |had: f64, is: f64| (had - is).abs() > 60.0;
        let mut changed = false;
        for (kept, is) in [(&mut wait.full, own), (&mut wait.until, first)] {
            if let Some(is) = is.filter(|is| moved(*kept, *is)) {
                *kept = is;
                changed = true;
            }
        }
        if changed {
            self.save_waits();
        }
    }

    /// Whether an account surely has room again. Asks for its limits until they say so, which
    /// also shows that the network is back after the computer slept.
    fn has_reset(&mut self, id: &str, now: f64) -> bool {
        if self.full_account(id, now).is_some() {
            self.resets.free.remove(id);
            return false;
        }
        let free = *self.resets.free.entry(id.to_string()).or_insert(now);
        let since = free.max(self.resets.awake);
        let fetched = |core: &Self| {
            let usage = core.usage.by_account.get(id);
            usage.and_then(|u| u.fetched_at).map(|at| at / 1000.0)
        };
        let proven = fetched(self).is_some_and(|at| at > since);
        if !proven {
            self.fetch(id, Asked::AfterTurn);
        }
        now >= since + settles() && (proven || now >= since + proven_within())
    }

    /// Lets the agents go on whose limit has reset, and finds those that wait without a note.
    pub(super) fn watch_resets(&mut self, now: f64) {
        if now - self.resets.looked > SLEPT {
            self.resets.awake = now;
        }
        self.resets.looked = now;
        let stopped: Vec<String> = self
            .terms
            .iter()
            .filter(|(tab, t)| {
                let known = self.resets.waits.contains_key(*tab);
                !known && t.status == "limit" && t.handover.is_none()
            })
            .map(|(tab, _)| tab.clone())
            .collect();
        for tab in stopped {
            if let Some(pane) = self.bus.pane(&tab).filter(|p| p.status == "limit") {
                self.waits_for_reset(&tab, &pane, now);
            }
        }
        let mut tabs: Vec<String> = self.resets.waits.keys().cloned().collect();
        tabs.sort();
        let mut woke = false;
        for tab in tabs {
            self.reckon(&tab, now);
            self.watch_wait(&tab, now, &mut woke);
        }
    }

    fn watch_wait(&mut self, tab: &str, now: f64, woke: &mut bool) {
        let Some(wait) = self.resets.waits.get(tab).cloned() else {
            return;
        };
        let agent = self.layout.tabs.get(tab).map(|t| t.agent.is_some());
        if wait.off && agent == Some(true) {
            return;
        }
        if agent != Some(true) || !self.has_work(tab) {
            let woken = wait.woken.filter(|at| now - at < BEGINS_WITHIN);
            if agent == Some(false) && woken.is_some() && wait.sent.is_none() {
                self.does_not_go_on(tab, "it could not be resumed");
            }
            return self.stop_waiting(tab);
        }
        if self.terms.get(tab).is_some_and(|t| t.handover.is_some()) {
            return;
        }
        let asleep = self.asleep.contains(tab);
        if asleep && !wait.restarted {
            self.note_wait(tab, |w| w.restarted = true);
        }
        if let Some(at) = wait.running {
            if now - at > REFUSED_WITHIN {
                self.stop_waiting(tab);
            }
            return;
        }
        let pane = self.bus.pane(tab).unwrap_or_default();
        let session = wait.session.is_some() && pane.session_id != wait.session;
        if session && !asleep && !wait.restarted {
            return self.stop_waiting(tab);
        }
        if let Some(at) = wait.sent {
            if now - at > BEGINS_WITHIN {
                self.does_not_go_on(tab, "it did not begin");
            }
            return;
        }
        let own = now >= wait.not_before && self.has_reset(&wait.account, now);
        let mut to = None;
        if !own && !wait.stays {
            let others = self.others_for(tab, &wait.account);
            let free = others.iter().filter(|id| self.has_reset(id, now)).count();
            if free > 0 {
                to = self.pick(&wait.account, now, self.is_handed_out(tab));
            }
        }
        if !own && to.is_none() {
            return;
        }
        if asleep {
            if !*woke {
                *woke = true;
                self.note_wait(tab, |w| w.woken = Some(now));
                self.wake_sleeper(tab);
            }
            return;
        }
        if !self.is_up(tab) || !matches!(pane.status.as_str(), "idle" | "limit") {
            let began = wait.woken.unwrap_or(now);
            if now - began > BEGINS_WITHIN {
                self.does_not_go_on(tab, "it did not come up");
            }
            return;
        }
        if now - pane.at < RESTS || self.terms.get(tab).is_none_or(|t| t.works()) {
            return;
        }
        self.go_on_after_reset(tab, &wait, &pane, to.as_deref(), now);
    }

    fn go_on_after_reset(
        &mut self,
        tab: &str,
        wait: &Wait,
        pane: &PaneState,
        to: Option<&str>,
        now: f64,
    ) {
        let typed = no_hooks(pane);
        let free = self.resets.free.get(&wait.account).copied().unwrap_or(now);
        let since = free.max(self.resets.awake);
        if !typed && !wait.restarted {
            let transcript = pane.transcript.as_deref().map(super::inbox::tail);
            match plan_in(&transcript.unwrap_or_default()) {
                Plan::Cancelled => return self.call_off(tab),
                Plan::GoesOn if to.is_none() && now < since + proven_within() => return,
                _ => {}
            }
        }
        if let Some(to) = to {
            let Some(pane) = self.with_session(tab, pane) else {
                return self.waits_here(tab);
            };
            let mut event = serde_json::to_value(pane).unwrap_or_default();
            event["again"] = json!(true);
            event["target"] = json!(to);
            return self.begin_handover(tab, &event, true);
        }
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        let text = match typed {
            true => term.unsent(true),
            // Its inbox socket leaves the input alone.
            false => Self::has_text(term) && self.bus.inbox_socket(tab).is_none(),
        };
        if text {
            if now > since + proven_within() {
                self.does_not_go_on(tab, "text that was not sent stands in its input");
            }
            return;
        }
        if typed {
            // The notice of a full limit covers the input.
            if pane.status == "limit" && term.screen.input_empty().is_none() {
                term.write("\x1b");
            }
            term.input
                .queue(&format!("[shellrunner] {GO_ON}"), false, now);
        } else {
            self.tell_agent(tab, GO_ON);
        }
        self.note_wait(tab, |w| {
            w.sent = Some(now);
            w.told = false;
        });
    }

    /// The state of an agent with its session, which a woken Codex or Antigravity reports only with
    /// its next turn. Without one no other account could take over what is ended here.
    fn with_session(&self, tab: &str, pane: &PaneState) -> Option<PaneState> {
        let mut pane = pane.clone();
        if pane.session_id.is_none() {
            let agent = self.layout.tabs.get(tab)?.agent.clone()?;
            pane.session_id = agent.session;
            pane.transcript = agent.transcript;
            pane.cwd = agent.cwd.or(pane.cwd);
            pane.account = agent.config_dir.or(pane.account);
            self.bus.save_pane(&pane).ok()?;
        }
        let known = pane.session_id.as_deref();
        known.is_some_and(bus::valid_session_id).then_some(pane)
    }

    fn note_wait(&mut self, tab: &str, change: impl FnOnce(&mut Wait)) {
        if let Some(wait) = self.resets.waits.get_mut(tab) {
            change(wait);
            self.save_waits();
        }
    }

    /// Tells the user once that an agent stands still although its limit has reset.
    fn does_not_go_on(&mut self, tab: &str, why: &str) {
        if self.resets.waits.get(tab).is_none_or(|w| w.told) {
            return;
        }
        self.note_wait(tab, |w| w.told = true);
        if let Some(term) = self.terms.get_mut(tab) {
            term.waiting = true;
        }
        let agent = self.layout.tabs.get(tab).and_then(|t| t.agent.as_ref());
        let name = agent_name(agent.map_or("claude", |a| a.kind.as_str()));
        let title = self.workspace_name_of(tab).unwrap_or_default();
        let body = format!("The limit has reset, but {name} does not go on: {why}.");
        self.notify(Some(tab), &title, &body);
    }
}

#[cfg(test)]
#[path = "resets_flow.rs"]
mod flow;
