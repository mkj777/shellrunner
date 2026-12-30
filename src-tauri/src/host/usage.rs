use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use super::{state_file, Core, Msg};
use crate::accounts::Account;
use crate::bus;
use crate::limits::{interval, Budget, Reading, Usage, Window};
use crate::peers::Handle;

/// Ticks after the start in which the links to the other computers come up.
const LINKING: u64 = 150;
/// How long another computer has to say whether it fetches the limits itself.
const PATIENCE: Duration = Duration::from_secs(3);

/// How often the limits are looked at, in ticks.
pub(super) fn every() -> u64 {
    ((interval() / 2.0) as u64).max(2)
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
        let usage = self.usage.by_account.entry(id.to_string()).or_default();
        if usage.fetched_at.is_some_and(|have| have >= at * 1000.0) {
            return false;
        }
        renew(usage, &mut self.exhausted, id, |usage| {
            usage.five_hour = five_hour;
            usage.set_week(seven_day);
        });
        usage.fetched_at = Some(at * 1000.0);
        usage.error = None;
        usage.owner = None;
        usage.from_other = false;
        self.state_dirty = true;
        true
    }

    /// Asks for an account's limits if its budget allows it. In the background the computers that
    /// share the login are asked first, so that only one of them does it.
    pub(super) fn fetch(&mut self, id: &str, asked: Asked) {
        let Some(account) = self.accounts.iter().find(|a| a.id == id).cloned() else {
            return;
        };
        let now = bus::now();
        let budget = self.usage.budgets.entry(id.to_string()).or_default();
        let allowed = match asked {
            Asked::ByUser => budget.on_demand(now),
            Asked::AfterTurn => budget.after_turn(now),
            Asked::InBackground => budget.due(now),
        };
        if !allowed {
            return;
        }
        if asked == Asked::InBackground {
            if let Some(owner) = &account.owner {
                let links = self.links_sharing(owner);
                if !links.is_empty() {
                    return self.claim(id, owner, links);
                }
            }
        }
        self.fetch_now(account);
    }

    fn fetch_now(&mut self, account: Account) {
        let id = account.id.clone();
        let budget = self.usage.budgets.entry(id.clone()).or_default();
        budget.used(bus::now());
        self.usage.by_account.entry(id).or_default().loading = true;
        self.state_dirty = true;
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
            let _ = tx.send(Msg::Run(Box::new(move |core| core.fetched(&id, result))));
        });
    }

    /// Tells the computers that share a login that this one is about to fetch its limits, and does
    /// so unless one of them is at it or has newer ones.
    fn claim(&mut self, id: &str, owner: &str, links: Vec<(String, Handle)>) {
        if !self.usage.claims.insert(id.to_string()) {
            return;
        }
        let mut message = self.own_limits();
        message["claims"] = json!(owner);
        let id = id.to_string();
        self.ask_for_limits(links, message, move |core, busy| {
            let still = core.usage.claims.remove(&id);
            let budget = core.usage.budgets.entry(id.clone()).or_default();
            if !still || busy || !budget.due(bus::now()) {
                return;
            }
            if let Some(account) = core.accounts.iter().find(|a| a.id == id).cloned() {
                core.fetch_now(account);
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

    fn fetched(&mut self, id: &str, result: Result<Fetched, String>) {
        let now = bus::now();
        let usage = self.usage.by_account.entry(id.to_string()).or_default();
        usage.loading = false;
        let mut owner = None;
        match result {
            Ok(fetched) => {
                let [five_hour, seven_day, monthly] = fetched.windows;
                renew(usage, &mut self.exhausted, id, |usage| {
                    (usage.five_hour, usage.monthly) = (five_hour, monthly);
                    usage.set_week(seven_day);
                });
                usage.set_plan(fetched.plan, now * 1000.0, None);
                usage.fetched_at = Some(now * 1000.0);
                usage.error = None;
                usage.owner = fetched.owner.clone();
                owner = fetched.owner;
                usage.from_other = false;
            }
            Err(e) => {
                if e == "Too many requests" {
                    self.usage
                        .budgets
                        .entry(id.to_string())
                        .or_default()
                        .too_many(now);
                }
                let recent = usage
                    .fetched_at
                    .is_some_and(|at| now * 1000.0 - at < 2000.0 * interval());
                usage.error = (!usage.from_other || !recent).then_some(e);
            }
        }
        self.usage.store();
        self.state_dirty = true;
        if let Some(owner) = owner {
            self.sync_limits(self.links_sharing(&owner));
        }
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

    /// Whether Antigravity's limits are looked at in the background: once, then only while it is
    /// used or may take over.
    fn wants_antigravity(&self) -> bool {
        let id = crate::antigravity::ID;
        let runs = |tab: &crate::model::Tab| {
            let agent = tab.agent.as_ref();
            agent.is_some_and(|a| a.kind == "antigravity")
        };
        !self.usage.by_account.contains_key(id)
            || self.settings.takes_over(id)
            || self.layout.tabs.values().any(runs)
    }

    /// Reads statusline files and fetches what is due. Just started, it lets the other computers
    /// say first what they know.
    pub(super) fn refresh_limits(&mut self) {
        let linking = self.ticks < LINKING && !self.peers.is_empty();
        let ids: Vec<(String, bool)> = self
            .accounts
            .iter()
            .map(|a| (a.id.clone(), a.owner.is_some()))
            .collect();
        let unclear = self
            .terms
            .values()
            .filter_map(|t| t.reports.unclear_since())
            .reduce(f64::max);
        for (id, shared) in ids {
            self.read_statusline(&id);
            let antigravity = id == crate::antigravity::ID;
            if antigravity {
                if !self.wants_antigravity() {
                    continue;
                }
                let budget = self.usage.budgets.get(&id);
                let asked = |since| budget.is_some_and(|b| b.used_since(since));
                // Asks again if the request after an unclear error was refused.
                if unclear.is_some_and(|ended| !asked(ended)) {
                    self.fetch(&id, Asked::AfterTurn);
                    continue;
                }
                // A failed request counts too, as each one starts the CLI.
                if asked(bus::now() - crate::antigravity::LIMITS_EVERY) {
                    continue;
                }
            }
            let age = match antigravity {
                true => crate::antigravity::LIMITS_EVERY,
                false => 0.8 * interval(),
            };
            let fresh = self
                .usage
                .by_account
                .get(&id)
                .and_then(|u| u.fetched_at)
                .is_some_and(|at| bus::now() * 1000.0 - at < 1000.0 * age);
            if !fresh && !(shared && linking) {
                self.fetch(&id, Asked::InBackground);
            }
        }
    }

    /// Brings an account up to date after one of its turns.
    pub(super) fn after_turn(&mut self, id: &str) {
        if !self.read_statusline(id) {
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
