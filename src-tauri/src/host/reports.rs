//! What the program in a terminal reports about itself (OSC 7501), as Codex and Antigravity do.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Core, Msg};
use crate::antigravity;
use crate::bus::{self, PaneState};
use crate::codex::{self, Found, Turn};
use crate::screen::Report;

/// Seconds after a turn within which its session file says how it ended.
const ENDS_WITHIN: f64 = 10.0;
/// Antigravity reports for a moment at every start that it needs a login; one that stays is meant.
const LOGIN_AFTER: f64 = 5.0;

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Reports {
    app: String,
    /// The last state of the program itself; none before the first and after `clear`.
    state: Option<String>,
    kind: Option<String>,
    since: f64,
    /// The dialogs that wait for the user, with what each waits for.
    dialogs: BTreeMap<String, Option<String>>,
    /// When the running or the last turn began.
    turn: Option<f64>,
    running: bool,
    ended_at: f64,
    /// Whether the session of the turn is settled, found or not.
    placed: bool,
    /// Several sessions fit the turn.
    unclear: bool,
    #[serde(skip)]
    looking: bool,
    /// Whether it is known how the turn ended.
    judged: bool,
    /// The last turn ended because the account is full.
    full: bool,
    /// It ended with an error that may mean so.
    maybe_full: bool,
}

impl Reports {
    pub(super) fn take(&mut self, report: &Report, now: f64) {
        let state = report.state.as_str();
        if let Some(id) = &report.id {
            if state == "blocked" {
                self.dialogs.insert(id.clone(), report.kind.clone());
            } else {
                self.dialogs.remove(id);
            }
            self.app.clone_from(&report.app);
            return;
        }
        match state {
            "clear" => {
                self.state = None;
                self.dialogs.clear();
                return;
            }
            "working" if !self.running => {
                self.turn = Some(now);
                self.running = true;
                self.placed = false;
                self.unclear = false;
                self.judged = false;
                self.full = false;
                self.maybe_full = false;
            }
            "working" if self.state.as_deref() == Some("blocked") => {
                self.judged = false;
                self.full = false;
            }
            "idle" | "done" | "error" if self.running => {
                self.running = false;
                self.ended_at = now;
            }
            "working" | "blocked" | "idle" | "done" | "error" => {}
            _ => return,
        }
        self.app.clone_from(&report.app);
        if self.state.as_deref() != Some(state) || self.kind != report.kind {
            self.since = now;
        }
        self.state = Some(state.to_string());
        self.kind.clone_from(&report.kind);
    }

    /// The program that reports, while it does.
    pub(super) fn app(&self) -> Option<&str> {
        (self.state.is_some() || !self.dialogs.is_empty()).then_some(self.app.as_str())
    }

    /// When the turn ended whose error only the limits can explain.
    pub(super) fn unclear_since(&self) -> Option<f64> {
        let google = self.app() == Some("antigravity");
        (google && self.maybe_full).then_some(self.ended_at)
    }

    /// Whether the program has run a turn.
    pub(super) fn has_run(&self) -> bool {
        self.turn.is_some()
    }

    /// The status of the agent and what it asks for.
    pub(super) fn status(&self, now: f64) -> Option<(&'static str, Option<String>)> {
        let asking = |kind: Option<&String>| {
            let known = kind.filter(|k| matches!(k.as_str(), "permission" | "question"));
            let asks = known.map_or("unknown", String::as_str);
            Some(("asking", Some(asks.to_string())))
        };
        if let Some(kind) = self.dialogs.values().next() {
            return asking(kind.as_ref());
        }
        match self.state.as_deref()? {
            _ if self.full => Some(("limit", None)),
            "working" => Some(("working", None)),
            "blocked" if self.kind.as_deref() == Some("auth") && now - self.since < LOGIN_AFTER => {
                None
            }
            "blocked" => asking(self.kind.as_ref()),
            "error" if !self.judged && now - self.ended_at <= ENDS_WITHIN => None,
            _ => Some(("idle", None)),
        }
    }
}

impl Core {
    /// Takes over what the agent in a terminal reports. Only a terminal in which its process was
    /// found counts, so that printed text cannot pass for an agent.
    pub(super) fn follow_reports(&mut self, tab: &str, pane: &mut PaneState, now: f64) {
        let kind = pane.kind.clone();
        let found = !matches!(pane.status.as_str(), "ended" | super::starts::STARTING);
        if !bus::no_hooks(kind.as_deref()) || !found {
            return;
        }
        let Some(term) = self.terms.get(tab) else {
            return;
        };
        if term.reports.app() != kind.as_deref() {
            return;
        }
        self.place_turn(tab, pane, now);
        let full = self.judge_turn(tab, pane, now);
        let Some((status, asks)) = self.terms.get(tab).and_then(|t| t.reports.status(now)) else {
            return;
        };
        if pane.status != status || pane.asks != asks {
            if pane.status != status {
                pane.since = Some(now);
            }
            pane.status = status.into();
            pane.asks = asks;
            pane.at = now;
            let _ = self.bus.save_pane(pane);
        }
        if let Some(until) = full {
            let ev = serde_json::to_value(&*pane).unwrap_or_default();
            self.begin_handover(tab, &ev, true);
            if let Some(until) = until {
                let account = pane.account.as_deref();
                let account = super::agents::account_of_kind(kind.as_deref(), account);
                self.exhausted.insert(account, until);
            }
        }
    }

    /// Looks for the session the running turn belongs to, on a thread of its own.
    fn place_turn(&mut self, tab: &str, pane: &mut PaneState, now: f64) {
        let Some(cwd) = pane.cwd.clone() else { return };
        let Some(reports) = self.terms.get_mut(tab).map(|t| &mut t.reports) else {
            return;
        };
        let Some(turn) = reports.turn.filter(|_| !reports.placed && !reports.looking) else {
            return;
        };
        if now > turn + codex::TURN_WITHIN {
            reports.placed = true;
            if reports.unclear {
                self.forget_session(tab, pane, now);
            }
            return;
        }
        reports.looking = true;
        let mut homes: Vec<PathBuf> = Vec::new();
        let google = pane.kind.as_deref() == Some("antigravity");
        if google {
            homes.extend(antigravity::home());
        } else {
            homes.extend(codex::homes().into_iter().map(|(_, h)| h));
            homes.extend(pane.account.as_deref().map(PathBuf::from));
            homes.sort();
            homes.dedup();
        }
        let (tx, tab) = (self.tx.clone(), tab.to_string());
        std::thread::spawn(move || {
            let found = match homes.first().filter(|_| google) {
                Some(home) => antigravity::sessions_of_turn(home, &cwd, turn),
                None => codex::sessions_of_turn(&homes, &cwd, turn),
            };
            if found.is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.note_session(&tab, turn, &found);
            })));
        });
    }

    /// Which session runs is open, so none is named rather than a wrong one.
    fn forget_session(&mut self, tab: &str, pane: &mut PaneState, now: f64) {
        pane.session_id = None;
        pane.transcript = None;
        pane.at = now;
        let _ = self.bus.save_pane(pane);
        let agent = self.layout.tabs.get_mut(tab).and_then(|t| t.agent.as_mut());
        if let Some(agent) = agent.filter(|a| bus::no_hooks(Some(&a.kind))) {
            agent.session = None;
            agent.transcript = None;
            self.changed();
        }
    }

    fn note_session(&mut self, tab: &str, turn: f64, found: &[Found]) {
        let taken: Vec<String> = self
            .layout
            .tabs
            .iter()
            .filter(|(id, _)| *id != tab)
            .filter_map(|(_, t)| t.agent.as_ref()?.session.clone())
            .collect();
        let known = self
            .layout
            .tabs
            .get(tab)
            .and_then(|t| t.agent.as_ref()?.session.clone());
        let Some(reports) = self.terms.get_mut(tab).map(|t| &mut t.reports) else {
            return;
        };
        reports.looking = false;
        if reports.turn != Some(turn) {
            return;
        }
        let Some(mut pane) = self
            .bus
            .pane(tab)
            .filter(|p| bus::no_hooks(p.kind.as_deref()) && p.status != "ended")
        else {
            return;
        };
        let known = pane.session_id.clone().or(known);
        let Some(session) = codex::session_of(found, known.as_deref(), &taken, turn) else {
            reports.unclear = !found.is_empty();
            return;
        };
        reports.placed = true;
        let default =
            crate::paths::home().map(|h| h.join(bus::default_account(pane.kind.as_deref())));
        if pane.session_id.as_deref() != Some(session.id.as_str()) {
            pane.note = None;
        }
        pane.session_id = Some(session.id.clone());
        pane.transcript = Some(session.path.to_string_lossy().into_owned());
        pane.account = (default.as_ref() != Some(&session.home))
            .then(|| session.home.to_string_lossy().into_owned());
        pane.last_prompt = last_prompt(&session.path).or(pane.last_prompt);
        pane.at = bus::now();
        let _ = self.bus.save_pane(&pane);
    }

    /// Reads from the session file how the turn ended; `Some` once it turns out that the account is
    /// full, with the time until when if the session names it.
    fn judge_turn(&mut self, tab: &str, pane: &mut PaneState, now: f64) -> Option<Option<f64>> {
        let used_up = |usage: &crate::limits::Usage, since: f64| {
            let fetched = usage.fetched_at.is_some_and(|at| at > since * 1000.0);
            fetched && crate::limits::full_until(usage, now).is_some()
        };
        let google = pane.kind.as_deref() == Some("antigravity");
        let usage = self.usage.by_account.get(antigravity::ID);
        let reports = &mut self.terms.get_mut(tab)?.reports;
        if google && reports.maybe_full && usage.is_some_and(|u| used_up(u, reports.ended_at)) {
            reports.maybe_full = false;
            reports.full = true;
            return Some(None);
        }
        // Antigravity may offer what to do about its limit before the turn is over.
        let stuck = google
            && reports.running
            && reports.state.as_deref() == Some("blocked")
            && now - reports.since <= ENDS_WITHIN;
        let began = reports
            .turn
            .filter(|_| (stuck || !reports.running) && !reports.judged)?;
        let waited = now - reports.ended_at.max(began);
        let path = pane
            .transcript
            .as_deref()
            .map(Path::new)
            .filter(|_| reports.placed)?;
        let turn = last_turn(pane.kind.as_deref(), path)
            .filter(|t| t.ended && t.started >= began.floor() - 1.0);
        if stuck && !turn.as_ref().is_some_and(|t| t.limit) {
            return None;
        }
        let Some(turn) = turn else {
            reports.judged = waited > ENDS_WITHIN;
            return None;
        };
        reports.judged = true;
        reports.full = turn.limit;
        reports.maybe_full = turn.maybe_limit;
        let prompt = last_prompt(path);
        if prompt.is_some() && prompt != pane.last_prompt {
            pane.last_prompt = prompt;
            pane.at = now;
            let _ = self.bus.save_pane(pane);
        }
        turn.limit.then_some(turn.until)
    }
}

fn last_turn(kind: Option<&str>, path: &Path) -> Option<Turn> {
    match kind {
        Some("antigravity") => antigravity::last_turn(path),
        _ => codex::last_turn(path),
    }
}

/// The last thing the user asked a session for.
fn last_prompt(path: &Path) -> Option<String> {
    crate::chat::read(path)
        .into_iter()
        .rev()
        .find(|i| i.role == "user" && crate::agent_cli::typed_by_user(&i.text))
        .map(|i| i.text.chars().take(300).collect())
}
