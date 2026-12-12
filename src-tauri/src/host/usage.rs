use std::collections::HashMap;

use super::{state_file, Core, Msg};
use crate::bus;
use crate::limits::{Budget, Usage, Window};

#[derive(Default)]
pub struct Limits {
    pub by_account: HashMap<String, Usage>,
    /// Until when resets have been noticed.
    checked: f64,
    budgets: HashMap<String, Budget>,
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

/// The 5-hour, weekly and monthly window, and the plan if the answer names it.
type Fetched = ([Option<Window>; 3], Option<String>);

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
        usage.five_hour = five_hour;
        usage.seven_day = seven_day;
        usage.fetched_at = Some(at * 1000.0);
        usage.error = None;
        self.state_dirty = true;
        true
    }

    /// Asks for an account's limits if its budget allows it.
    pub(super) fn fetch(&mut self, id: &str, on_demand: bool) {
        let Some(account) = self.accounts.iter().find(|a| a.id == id).cloned() else {
            return;
        };
        let now = bus::now();
        let budget = self.usage.budgets.entry(id.to_string()).or_default();
        let allowed = if on_demand {
            budget.on_demand(now)
        } else {
            budget.due(now)
        };
        if !allowed {
            return;
        }
        budget.used(now);
        self.usage
            .by_account
            .entry(id.to_string())
            .or_default()
            .loading = true;
        self.state_dirty = true;
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let result = if account.kind == "codex" {
                crate::codex::fetch_usage(&account.config_dir)
                    .await
                    .map(|limits| {
                        let windows = limits.windows.map(|w| {
                            w.map(|(used, resets_at)| Window {
                                utilization: Some(used),
                                resets_at,
                            })
                        });
                        (windows, limits.plan)
                    })
            } else {
                crate::accounts::fetch_usage(&account.config_dir)
                    .await
                    .map(|[five_hour, seven_day]| ([five_hour, seven_day, None], None))
            };
            let id = account.id;
            let _ = tx.send(Msg::Run(Box::new(move |core| core.fetched(&id, result))));
        });
    }

    fn fetched(&mut self, id: &str, result: Result<Fetched, String>) {
        let now = bus::now();
        let usage = self.usage.by_account.entry(id.to_string()).or_default();
        usage.loading = false;
        match result {
            Ok(([five_hour, seven_day, monthly], plan)) => {
                usage.five_hour = five_hour;
                usage.seven_day = seven_day;
                usage.monthly = monthly;
                usage.plan = plan;
                usage.fetched_at = Some(now * 1000.0);
                usage.error = None;
            }
            Err(e) => {
                if e == "Too many requests" {
                    self.usage
                        .budgets
                        .entry(id.to_string())
                        .or_default()
                        .too_many(now);
                }
                usage.error = Some(e);
            }
        }
        self.usage.store();
        self.state_dirty = true;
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
            self.fetch(&id, false);
        }
    }

    /// Reads statusline files and fetches what is due.
    pub(super) fn refresh_limits(&mut self) {
        let ids: Vec<String> = self.accounts.iter().map(|a| a.id.clone()).collect();
        for id in ids {
            self.read_statusline(&id);
            let fresh = self
                .usage
                .by_account
                .get(&id)
                .and_then(|u| u.fetched_at)
                .is_some_and(|at| bus::now() * 1000.0 - at < 240_000.0);
            if !fresh {
                self.fetch(&id, false);
            }
        }
    }

    /// Brings an account up to date after one of its turns.
    pub(super) fn after_turn(&mut self, id: &str) {
        if !self.read_statusline(id) {
            self.fetch(id, true);
        }
    }
}
