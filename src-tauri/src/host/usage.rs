use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::time::SystemTime;

use super::{state_file, Core, Msg};
use crate::accounts::{Account, Answered};
use crate::bus;
use crate::limits::{interval, steady, Budget, Failure, Reading, Usage, Window};
use crate::peers::Handle;

/// Ticks after the start in which the links to the other computers come up.
const LINKING: u64 = 150;
/// How long another computer has to say whether it fetches the limits itself.
const PATIENCE: Duration = Duration::from_secs(3);

/// How old the limits of a working account may get, in seconds.
const WORKING: f64 = 60.0;
/// How old they may be after a turn of Antigravity before its CLI is started for them.
const AFTER_ANTIGRAVITY: f64 = 90.0;

/// Seconds until a login that could not be renewed is tried again; doubles up to `RENEW_LATEST`.
const RENEW_AGAIN: f64 = 600.0;
const RENEW_LATEST: f64 = 6.0 * 3600.0;

/// How often the limits are looked at, in ticks.
pub(super) fn every() -> u64 {
    ((interval("claude") / 2.0) as u64).clamp(2, 50)
}

/// Why limits are fetched.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Asked {
    ByUser,
    AfterTurn,
    InBackground,
}

#[derive(Default)]
pub struct Limits {
    pub by_account: HashMap<String, Usage>,
    /// Until when resets have been noticed.
    checked: f64,
    budgets: HashMap<String, Budget>,
    /// Accounts this computer wants to fetch once the others have said that they do not.
    claims: HashSet<String>,
    transcripts: HashMap<PathBuf, SystemTime>,
    /// When the limits of an account could last not be fetched, and why.
    failed: HashMap<String, (f64, Failure)>,
    /// When the login of an account may be renewed again, and how long the next wait is.
    renewals: HashMap<String, (f64, f64)>,
}

impl Limits {
    pub fn load() -> Limits {
        let mut by_account: HashMap<String, Usage> =
            bus::read_json(&state_file("usage.json")).unwrap_or_default();
        by_account.values_mut().for_each(|u| u.loading = false);
        Limits {
            by_account,
            checked: bus::now(),
            budgets: HashMap::new(),
            claims: HashSet::new(),
            transcripts: HashMap::new(),
            renewals: HashMap::new(),
            failed: HashMap::new(),
        }
    }

    /// The limits of every account as they are now.
    pub fn as_of(&self, now: f64) -> HashMap<String, Usage> {
        self.by_account
            .iter()
            .map(|(id, usage)| (id.clone(), usage.as_of(now)))
            .collect()
    }

    fn store(&self) {
        let _ = bus::write_json(&state_file("usage.json"), &self.by_account);
    }
}

/// Changes the values of an account. A limit that was met is forgotten once they show that a full
/// window has room again before its reset.
fn renew<T>(
    usage: &mut Usage,
    met: &mut HashMap<String, f64>,
    id: &str,
    change: impl FnOnce(&mut Usage) -> T,
) -> T {
    let now = bus::now();
    let was_full = crate::limits::full_until(usage, now).is_some();
    let changed = change(usage);
    match crate::limits::full_until(usage, now) {
        None if was_full => {
            met.remove(id);
        }
        // They know the reset, where the agent that met the limit may have had to guess.
        Some(until) if met.contains_key(id) => {
            met.insert(id.into(), until);
        }
        _ => {}
    }
    changed
}

/// Whether the file with a login was written after a reading was made, in Unix seconds; `None`
/// without such a file.
fn login_after(file: &Path, at: f64) -> Option<bool> {
    let written = file.metadata().and_then(|m| m.modified()).ok()?;
    let written = written.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    Some(written.as_secs_f64().floor() > at)
}

/// The file whose change shows that someone logged in.
fn login_file(account: &Account) -> PathBuf {
    account.config_dir.join(match account.kind {
        "codex" => "auth.json",
        _ => ".credentials.json",
    })
}

struct Fetched {
    /// The 5-hour, weekly and monthly window.
    windows: [Option<Window>; 3],
    /// The plan if the answer names it.
    plan: Option<String>,
    /// Whose login they were fetched with.
    owner: Option<String>,
}

impl Core {
    fn read_statusline(&mut self, id: &str) -> bool {
        let Some(account) = self
            .accounts
            .iter()
            .find(|a| a.id == id && a.kind == "claude")
        else {
            return false;
        };
        let Some(([five_hour, seven_day], at)) = crate::accounts::statusline(&account.config_dir)
        else {
            return false;
        };
        let owner = match login_after(&login_file(account), at) {
            Some(true) => return false,
            Some(false) => account.owner.clone(),
            None => None,
        };
        let reading = Fetched {
            windows: [five_hour, seven_day, None],
            plan: None,
            owner,
        };
        self.note_reading(id, reading, at)
    }

    fn note_reading(&mut self, id: &str, reading: Fetched, at: f64) -> bool {
        let now = bus::now();
        if at > now || reading.windows.iter().all(Option::is_none) {
            return false;
        }
        let usage = self.usage.by_account.entry(id.into()).or_default();
        let at = at * 1000.0;
        if usage.fetched_at.is_some_and(|have| have >= at) {
            return false;
        }
        let [five_hour, seven_day, monthly] = reading.windows;
        renew(usage, &mut self.exhausted, id, |usage| {
            if five_hour.is_some() {
                usage.five_hour = steady(&usage.five_hour, five_hour);
            }
            if seven_day.is_some() {
                usage.set_week(steady(&usage.seven_day, seven_day));
            }
            if monthly.is_some() {
                usage.monthly = monthly;
            }
        });
        usage.set_plan(reading.plan, at, None);
        usage.fetched_at = Some(at);
        usage.owner = reading.owner;
        usage.from_other = false;
        let failed = self.usage.failed.get(id);
        if failed.is_none_or(|(failed, _)| at > failed * 1000.0) {
            usage.expired = false;
        }
        self.usage.store();
        self.state_dirty = true;
        true
    }

    /// Takes the limits that came with the last answer Claude Code got on an account.
    fn read_answered(&mut self, id: &str) -> bool {
        let Some(account) = self.accounts.iter().find(|a| a.id == id) else {
            return false;
        };
        let Some(said) = bus::read_json::<Answered>(&crate::accounts::answered_file(id)) else {
            return false;
        };
        let known = self.usage.by_account.get(id);
        if account.kind != "claude" || known.is_some_and(|u| u.is_ahead_of(&said.windows)) {
            return false;
        }
        let owner = match (&said.owner, &account.owner) {
            (Some(then), Some(now)) if then == now => account.owner.clone(),
            (Some(_), Some(_)) => return false,
            _ if login_after(&login_file(account), said.at) == Some(true) => return false,
            _ => None,
        };
        let [five_hour, seven_day] = said.windows;
        let reading = Fetched {
            windows: [five_hour, seven_day, None],
            plan: None,
            owner,
        };
        self.note_reading(id, reading, said.at)
    }

    fn read_codex_limits(&mut self) {
        let sessions: Vec<_> = self
            .terms
            .keys()
            .filter_map(|tab| {
                let agent = self.layout.tabs.get(tab)?.agent.as_ref()?;
                if agent.kind != "codex" {
                    return None;
                }
                let id = super::agents::account_of_kind(Some("codex"), agent.config_dir.as_deref());
                let account = self.accounts.iter().find(|a| a.id == id)?;
                Some((
                    id,
                    agent.transcript.clone()?,
                    login_file(account),
                    account.owner.clone(),
                ))
            })
            .collect();
        self.usage.transcripts.retain(|path, _| {
            sessions
                .iter()
                .any(|(_, file, _, _)| path == Path::new(file))
        });
        for (id, file, auth, owner) in sessions {
            let path = PathBuf::from(file);
            let Ok(modified) = path.metadata().and_then(|m| m.modified()) else {
                continue;
            };
            if self.usage.transcripts.insert(path.clone(), modified) == Some(modified) {
                continue;
            }
            let Some((windows, plan, at)) = crate::codex::transcript_limits(&path) else {
                continue;
            };
            if login_after(&auth, at) != Some(true) {
                self.note_reading(
                    &id,
                    Fetched {
                        windows,
                        plan,
                        owner,
                    },
                    at,
                );
            }
        }
    }

    fn read_antigravity_limits(&mut self) {
        use crate::antigravity::{status_limits_path, StatusLimits, ID};
        let latest = self
            .terms
            .keys()
            .filter(|tab| {
                self.layout
                    .tabs
                    .get(*tab)
                    .and_then(|t| t.agent.as_ref())
                    .is_some_and(|a| a.kind == "antigravity")
            })
            .filter_map(|tab| {
                bus::read_json::<StatusLimits>(&status_limits_path(&self.bus.dir, tab))
            })
            .max_by(|a, b| a.at.total_cmp(&b.at));
        if let Some(StatusLimits {
            at,
            windows: [five, week],
            ..
        }) = latest
        {
            self.note_reading(
                ID,
                Fetched {
                    windows: [five, week, None],
                    plan: None,
                    owner: None,
                },
                at,
            );
        }
    }

    fn allowed_usage_request(&mut self, account: &Account, asked: Asked, now: f64) -> bool {
        if self
            .usage
            .by_account
            .get(&account.id)
            .is_some_and(|usage| usage.loading)
        {
            return false;
        }
        let budget = self.usage.budgets.entry(account.id.clone()).or_default();
        match asked {
            Asked::AfterTurn => budget.after_turn(now),
            Asked::ByUser if account.kind != "antigravity" => budget.on_demand(now),
            _ => budget.due_after(now, interval(account.kind)),
        }
    }

    /// Asks for an account's limits if its budget allows it. In the background the computers that
    /// share the login are asked first, so that only one of them does it.
    pub(super) fn fetch(&mut self, id: &str, asked: Asked) {
        let Some(account) = self.accounts.iter().find(|a| a.id == id).cloned() else {
            return;
        };
        if !self.allowed_usage_request(&account, asked, bus::now()) {
            return;
        }
        if asked != Asked::ByUser {
            if let Some(owner) = &account.owner {
                let links = self.links_sharing(owner);
                if !links.is_empty() {
                    return self.claim(id, owner, links, asked);
                }
            }
        }
        self.fetch_now(account);
    }

    fn fetch_now(&mut self, account: Account) {
        let id = account.id.clone();
        let started = bus::now();
        let budget = self.usage.budgets.entry(id.clone()).or_default();
        budget.used(started);
        let usage = self.usage.by_account.entry(id).or_default();
        // Looking whether someone has logged in again is nothing to show.
        usage.loading = !usage.expired;
        self.state_dirty |= usage.loading;
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let result = if account.kind == "antigravity" {
                crate::antigravity::fetch_usage()
                    .await
                    .map(|[five_hour, seven_day]| Fetched {
                        windows: [five_hour, seven_day, None],
                        plan: None,
                        owner: None,
                    })
            } else if account.kind == "codex" {
                crate::codex::fetch_usage(&account.config_dir)
                    .await
                    .map(|limits| Fetched {
                        windows: limits.windows.map(|w| {
                            w.map(|(used, resets_at)| Window {
                                utilization: Some(used),
                                resets_at,
                            })
                        }),
                        plan: limits.plan,
                        owner: limits.owner,
                    })
            } else {
                crate::accounts::fetch_usage(&account.config_dir).await.map(
                    |([five_hour, seven_day], owner)| Fetched {
                        windows: [five_hour, seven_day, None],
                        plan: None,
                        owner,
                    },
                )
            };
            let id = account.id;
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.fetched(&id, account.owner, started, result)
            })));
        });
    }

    /// Tells the computers that share a login that this one is about to fetch its limits, and does
    /// so unless one of them is at it or has newer ones.
    fn claim(&mut self, id: &str, owner: &str, links: Vec<(String, Handle)>, asked: Asked) {
        if !self.usage.claims.insert(id.to_string()) {
            return;
        }
        let mut message = self.own_limits();
        message["claims"] = json!(owner);
        let id = id.to_string();
        self.ask_for_limits(links, message, move |core, busy| {
            let still = core.usage.claims.remove(&id);
            if !still || busy {
                return;
            }
            if let Some(account) = core.accounts.iter().find(|a| a.id == id).cloned() {
                if core.allowed_usage_request(&account, asked, bus::now()) {
                    core.fetch_now(account);
                }
            }
        });
    }

    /// The limits of this computer's logins, for the other computers.
    fn own_limits(&self) -> Value {
        let owned = || {
            self.accounts
                .iter()
                .filter_map(|a| Some((a, a.owner.as_deref()?)))
        };
        let accounts: Vec<&str> = owned().map(|(_, owner)| owner).collect();
        let limits: Vec<Reading> = owned()
            .filter_map(|(a, owner)| self.usage.by_account.get(&a.id)?.reading(owner))
            .collect();
        json!({"now": bus::now() * 1000.0, "accounts": accounts, "limits": limits})
    }

    /// Gives other computers the limits known here and takes theirs.
    pub(super) fn sync_limits(&self, links: Vec<(String, Handle)>) {
        self.ask_for_limits(links, self.own_limits(), |_, _| {});
    }

    /// Sends the message, takes the limits in the answers and then says whether one of the
    /// computers is fetching. One that does not answer, or is too old to, is not.
    fn ask_for_limits(
        &self,
        links: Vec<(String, Handle)>,
        message: Value,
        then: impl FnOnce(&mut Core, bool) + Send + 'static,
    ) {
        let asked: Vec<_> = links
            .into_iter()
            .map(|(id, link)| (id, link.request("limits.sync", message.clone())))
            .collect();
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let answers = asked.into_iter().map(|(id, answer)| {
                let tx = tx.clone();
                async move {
                    let Ok(Ok(Ok(theirs))) = tokio::time::timeout(PATIENCE, answer).await else {
                        return false;
                    };
                    let busy = theirs["busy"] == true;
                    // Taken in at once, as its times are relative to its arrival.
                    let _ = tx.send(Msg::Run(Box::new(move |core| {
                        if core.devices.group.member(&id).is_some() {
                            core.take_limits(&id, &theirs);
                        }
                    })));
                    busy
                }
            });
            let answers = futures_util::future::join_all(answers).await;
            let busy = answers.contains(&true);
            let _ = tx.send(Msg::Run(Box::new(move |core| then(core, busy))));
        });
    }

    /// Takes what is newer in the limits of another computer. Its times are read by this
    /// computer's clock, as the two may differ.
    fn take_limits(&mut self, peer: &str, theirs: &Value) {
        let Some(there) = theirs["now"].as_f64() else {
            return;
        };
        let ahead = bus::now() * 1000.0 - there;
        let shares = serde_json::from_value(theirs["accounts"].clone()).unwrap_or_default();
        self.set_shares(peer, shares);
        let limits: Vec<Reading> =
            serde_json::from_value(theirs["limits"].clone()).unwrap_or_default();
        let mut changed = false;
        for reading in limits.iter().filter(|r| r.fetched_at <= there) {
            let at = reading.fetched_at + ahead;
            let same = |a: &&Account| a.owner.as_deref() == Some(reading.account.as_str());
            for account in self.accounts.iter().filter(same) {
                let budget = self.usage.budgets.entry(account.id.clone()).or_default();
                budget.shared(at / 1000.0);
                let usage = self.usage.by_account.entry(account.id.clone()).or_default();
                changed |= renew(usage, &mut self.exhausted, &account.id, |usage| {
                    usage.take(reading, at)
                });
            }
        }
        if changed {
            self.usage.store();
            self.state_dirty = true;
        }
    }

    /// Another computer of the group sends its limits and gets the ones here. If it is about to
    /// fetch some that this one fetches already, it is told to leave it; if both are about to, the
    /// one with the lower id does it.
    pub(super) fn offer_limits(&mut self, client: u64, request: Value) {
        let peer = self
            .clients
            .get(&client)
            .and_then(|c| c.device.clone())
            .filter(|_| self.is_computer(client));
        let Some(peer) = peer else {
            let error = "Only a computer of the group may do this".to_string();
            return self.answer(client, request, Err(error));
        };
        self.take_limits(&peer, &request["params"]);
        let mut answer = self.own_limits();
        if let Some(owner) = request["params"]["claims"].as_str() {
            let first = self.devices.group.me < peer;
            let mut busy = false;
            for account in &self.accounts {
                if account.owner.as_deref() != Some(owner) {
                    continue;
                }
                let usage = self.usage.by_account.get(&account.id);
                busy |= usage.is_some_and(|u| u.loading);
                if first {
                    busy |= self.usage.claims.contains(&account.id);
                } else {
                    self.usage.claims.remove(&account.id);
                }
            }
            answer["busy"] = json!(busy);
        }
        self.answer(client, request, Ok(answer));
    }

    /// Drops the limits of accounts that are logged in as someone else now.
    pub(super) fn forget_other_logins(&mut self) {
        let changed: Vec<String> = self
            .accounts
            .iter()
            .filter(|a| {
                let had = self.usage.by_account.get(&a.id).map(|u| &u.owner);
                matches!((had, &a.owner), (Some(Some(had)), Some(now)) if had != now)
            })
            .map(|a| a.id.clone())
            .collect();
        for id in changed {
            self.usage.by_account.remove(&id);
            self.usage.budgets.remove(&id);
            self.fetch(&id, Asked::ByUser);
        }
    }

    fn fetched(
        &mut self,
        id: &str,
        expected_owner: Option<String>,
        started: f64,
        result: Result<Fetched, Failure>,
    ) {
        let now = bus::now();
        let kind = bus::kind_of(id);
        match self.usage.budgets.get_mut(id) {
            Some(budget) if budget.requested_at(started) => {
                budget.learn(now, interval(kind), result.as_ref().err());
            }
            _ => return,
        }
        let usage = self.usage.by_account.entry(id.to_string()).or_default();
        self.state_dirty |= std::mem::take(&mut usage.loading);
        if !self
            .accounts
            .iter()
            .any(|a| a.id == id && a.owner == expected_owner)
        {
            return;
        }
        match result {
            Ok(fetched) => {
                let owner = fetched.owner.clone();
                let plan_only = fetched.windows.iter().all(Option::is_none);
                let newer = usage.fetched_at.is_some_and(|at| at > started * 1000.0);
                self.state_dirty |= std::mem::take(&mut usage.expired);
                self.usage.failed.remove(id);
                self.usage.renewals.remove(id);
                if !newer {
                    if plan_only {
                        usage.set_plan(fetched.plan, started * 1000.0, None);
                    } else {
                        self.note_reading(id, fetched, started);
                    }
                }
                if let Some(owner) = owner {
                    self.sync_limits(self.links_sharing(&owner));
                }
            }
            Err(failure) => {
                let expired = matches!(failure, Failure::Expired { .. });
                if expired && !usage.expired {
                    usage.expired = true;
                    self.state_dirty = true;
                }
                let before = self
                    .usage
                    .failed
                    .insert(id.to_string(), (now, failure.clone()));
                if before.is_none_or(|(_, before)| before != failure) {
                    crate::log::note(&format!("the limits of {id} were not fetched: {failure}"));
                }
                if expired {
                    self.renew(id);
                }
            }
        }
        self.usage.store();
    }

    /// Shows a limit that has just reset and asks for its new values.
    pub(super) fn notice_resets(&mut self, now: f64) {
        let from = std::mem::replace(&mut self.usage.checked, now);
        let reset: Vec<String> = self
            .usage
            .by_account
            .iter()
            .filter(|(_, usage)| usage.reset_between(from, now))
            .map(|(id, _)| id.clone())
            .collect();
        for id in reset {
            self.state_dirty = true;
            self.fetch(&id, Asked::InBackground);
        }
    }

    /// The accounts on which an agent is in the middle of a turn.
    fn working_accounts(&self) -> HashSet<String> {
        self.terms
            .iter()
            .filter(|(_, term)| term.works())
            .filter_map(|(tab, _)| {
                let agent = self.layout.tabs.get(tab)?.agent.as_ref()?;
                let (kind, dir) = (Some(agent.kind.as_str()), agent.config_dir.as_deref());
                Some(super::agents::account_of_kind(kind, dir))
            })
            .collect()
    }

    /// Has the CLI of an account renew its expired login and then fetches the limits. An agent
    /// that works on the account renews it by itself.
    fn renew(&mut self, id: &str) {
        if !self.settings.consented
            || crate::paths::is_dev_on_real_accounts()
            || self.working_accounts().contains(id)
        {
            return;
        }
        let Some(account) = self.accounts.iter().find(|a| a.id == id).cloned() else {
            return;
        };
        let now = bus::now();
        let (next, wait) = self
            .usage
            .renewals
            .get(id)
            .copied()
            .unwrap_or((0.0, RENEW_AGAIN));
        if now < next {
            return;
        }
        let later = (now + wait, (2.0 * wait).min(RENEW_LATEST));
        self.usage.renewals.insert(id.to_string(), later);
        let config_dir = self.config_dir(id);
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let result = match account.kind {
                "claude" => crate::renew::claude(&account.config_dir, config_dir).await,
                "codex" => crate::renew::codex(&account.config_dir).await,
                _ => return,
            };
            let id = account.id;
            let _ = tx.send(Msg::Run(Box::new(move |core| core.renewed(&id, result))));
        });
    }

    fn renewed(&mut self, id: &str, result: Result<(), Failure>) {
        match result {
            Ok(()) => {
                crate::log::note(&format!("the login of {id} was renewed by its CLI"));
                self.usage.budgets.entry(id.into()).or_default().at_once();
                self.fetch(id, Asked::ByUser);
            }
            Err(Failure::Unreachable) => {
                self.usage.renewals.remove(id);
            }
            Err(failure) => {
                crate::log::note(&format!("the login of {id} was not renewed: {failure}"));
            }
        }
    }

    pub(super) fn refresh_limits(&mut self) {
        self.read_codex_limits();
        self.read_antigravity_limits();
        let linking = self.ticks < LINKING && !self.peers.is_empty();
        let ids: Vec<_> = self
            .accounts
            .iter()
            .map(|a| (a.id.clone(), a.kind, a.owner.is_some()))
            .collect();
        let working = self.working_accounts();
        let unclear = self
            .terms
            .values()
            .filter_map(|t| t.reports.unclear_since())
            .reduce(f64::max);
        for (id, kind, shared) in ids {
            self.read_answered(&id);
            self.read_statusline(&id);
            if kind == "antigravity"
                && unclear.is_some_and(|ended| {
                    !self
                        .usage
                        .budgets
                        .get(&id)
                        .is_some_and(|budget| budget.used_since(ended))
                })
            {
                self.fetch(&id, Asked::AfterTurn);
                continue;
            }
            let active = working.contains(&id);
            let age = match kind {
                "antigravity" if active => AFTER_ANTIGRAVITY,
                _ if active => WORKING,
                _ => 0.8 * interval(kind),
            };
            let fresh = self
                .usage
                .by_account
                .get(&id)
                .and_then(|u| u.fetched_at)
                .is_some_and(|at| bus::now() * 1000.0 - at < 1000.0 * age);
            if !(fresh || shared && linking) {
                self.fetch(
                    &id,
                    if active {
                        Asked::AfterTurn
                    } else {
                        Asked::InBackground
                    },
                );
            }
        }
    }

    /// Brings an account up to date after one of its turns.
    pub(super) fn after_turn(&mut self, id: &str) {
        if id == crate::antigravity::ID {
            self.read_antigravity_limits();
            let at = self.usage.by_account.get(id).and_then(|u| u.fetched_at);
            if at.is_some_and(|at| bus::now() * 1000.0 - at < 1000.0 * AFTER_ANTIGRAVITY) {
                return;
            }
        }
        if !self.read_answered(id) && !self.read_statusline(id) {
            let at = self.usage.by_account.get(id).and_then(|u| u.fetched_at);
            if at.is_some_and(|at| bus::now() * 1000.0 - at < 1000.0 * WORKING) {
                return;
            }
            self.fetch(id, Asked::AfterTurn);
        }
    }

    /// Brings an account up to date because the user asked for it.
    pub(super) fn refresh_usage(&mut self, id: &str) {
        if !self.read_statusline(id) {
            self.fetch(id, Asked::ByUser);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::codex_flow::Stage;

    fn used(s: &Stage, id: &str) -> Option<f64> {
        let usage = s.core.usage.by_account.get(id)?;
        usage.five_hour.as_ref()?.utilization
    }

    /// What the last answer on `.claude2` said.
    fn answered(login: &str, at: f64, used: f64) {
        let five = Window {
            utilization: Some(used),
            resets_at: Some("2099-01-01T00:00:00Z".into()),
        };
        let said = Answered {
            at,
            owner: crate::accounts::owner("claude", login, "o"),
            windows: [Some(five), None],
        };
        bus::write_json(&crate::accounts::answered_file(".claude2"), &said).unwrap();
    }

    #[test]
    fn an_answer_of_the_same_login_brings_newer_values() {
        let mut s = Stage::new(&[".claude", ".claude2"]);
        let owner = crate::accounts::owner("claude", "a", "o");
        s.core.accounts[1].owner = owner.clone();
        let now = bus::now();
        let look = |s: &mut Stage, newer: bool| {
            assert_eq!(s.core.read_answered(".claude2"), newer);
            used(s, ".claude2")
        };
        answered("a", now - 50.0, 40.0);
        assert_eq!(look(&mut s, true), Some(40.0));
        assert!(!s.core.read_answered(".claude"));
        assert_eq!(s.core.usage.by_account[".claude2"].owner, owner);
        assert_eq!(look(&mut s, false), Some(40.0), "nothing new");
        answered("a", now - 40.0, 35.0);
        assert_eq!(look(&mut s, false), Some(40.0), "an answer from before");
        answered("b", now - 30.0, 80.0);
        assert_eq!(look(&mut s, false), Some(40.0), "someone else's");
        s.core.usage.by_account.get_mut(".claude2").unwrap().expired = true;
        answered("a", now - 20.0, 42.0);
        assert_eq!(look(&mut s, true), Some(42.0));
        assert!(!s.core.usage.by_account[".claude2"].expired, "it works");
    }

    #[test]
    fn a_turn_asks_for_nothing_while_the_values_are_young() {
        let mut s = Stage::new(&[".claude"]);
        s.uses(".claude", 30.0);
        let usage = s.core.usage.by_account.get_mut(".claude").unwrap();
        usage.fetched_at = Some(bus::now() * 1000.0 - 5000.0);
        s.core.after_turn(".claude");
        assert!(!s.core.usage.budgets.contains_key(".claude"));
    }

    #[test]
    fn a_failed_request_changes_neither_the_values_nor_their_age() {
        for failure in [
            Failure::TooMany(None),
            Failure::Unreachable,
            Failure::Other("the server answered 500".into()),
            Failure::Expired { asked: true },
        ] {
            let mut s = Stage::new(&[".claude", ".codex", ".gemini"]);
            for id in [".claude", ".codex", ".gemini"] {
                s.uses(id, 30.0);
                let usage = s.core.usage.by_account.get_mut(id).unwrap();
                usage.fetched_at = Some(5000.0);
                let started = bus::now();
                s.core
                    .usage
                    .budgets
                    .entry(id.into())
                    .or_default()
                    .used(started);
                s.core.fetched(id, None, started, Err(failure.clone()));
                let shown = &s.core.snapshot()["usage"][id];
                assert_eq!(shown["fiveHour"]["utilization"], 30.0);
                assert_eq!(shown["fetchedAt"], 5000.0);
                let expired = matches!(failure, Failure::Expired { .. });
                assert_eq!(shown["expired"], expired);
                assert!(!shown.to_string().contains("server"), "{shown}");
                assert!(shown.get("error").is_none());
            }
        }
    }

    #[test]
    fn a_met_limit_is_forgotten_once_its_window_has_room_again() {
        let week = |used: f64| Window {
            utilization: Some(used),
            resets_at: Some(crate::codex::iso((bus::now() + 86_400.0) as i64)),
        };
        let mut met = HashMap::from([("a".to_string(), bus::now() + 86_400.0)]);
        let mut usage = Usage::default();
        for (used, kept) in [(50.0, true), (100.0, true), (1.0, false)] {
            renew(&mut usage, &mut met, "a", |u| u.set_week(Some(week(used))));
            assert_eq!(met.contains_key("a"), kept, "{used}");
        }
    }
}
