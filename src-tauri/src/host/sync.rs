use serde_json::{json, Value};

use super::{Core, Msg};
use crate::sync::Report;

/// How often paired computers are asked for changes, in ticks.
pub(super) const EVERY: u64 = 300;

/// Writes for a paired computer, unless a sync is running here for a while.
fn put(one: &tokio::sync::Mutex<()>, key: &str, params: &Value) -> Result<Value, String> {
    let content = match params["data"].as_str() {
        Some(data) => Some(crate::sync::from_hex(data).ok_or("Nothing readable was sent")?),
        None => None,
    };
    for _ in 0..50 {
        if let Ok(_only) = one.try_lock() {
            return crate::sync::put(key, content.as_deref(), params["expect"].as_str());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err("The other computer is busy syncing, try again".into())
}

#[derive(Default)]
pub struct Syncing {
    last: Option<f64>,
    report: Report,
    error: Option<String>,
    one: std::sync::Arc<tokio::sync::Mutex<()>>,
}

impl Core {
    pub(super) fn sync_state(&self) -> Value {
        json!({
            "auto": self.settings.autosync,
            "last": self.sync.last,
            "conflicts": self.sync.report.conflicts,
            "skipped": self.sync.report.skipped,
            "error": self.sync.error,
        })
    }

    /// Answers another computer's question about the setup, off the main thread.
    pub(super) fn offer_sync(&mut self, client: u64, request: Value) -> Result<(), String> {
        if !self.is_computer(client) {
            return Err("Only computers of the group may compare".into());
        }
        let tx = self.tx.clone();
        let one = self.sync.one.clone();
        std::thread::spawn(move || {
            let params = &request["params"];
            let key = params["key"].as_str().unwrap_or("");
            let result = match request["method"].as_str() {
                Some("sync.list") => Ok(crate::sync::offer()),
                Some("sync.get") => crate::sync::fetch(key),
                _ => put(&one, key, params),
            };
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.answer(client, request, result);
            })));
        });
        Ok(())
    }

    /// Pulls from every computer that is online; answers `reply` when done.
    pub(super) fn sync_now(&mut self, reply: Option<(u64, Value)>) {
        if reply.is_none() && !self.settings.autosync {
            if let Some((client, request)) = reply {
                self.answer(client, request, Ok(Value::Null));
            }
            return;
        }
        let links = self.online_links();
        if links.is_empty() {
            if let Some((client, request)) = reply {
                self.answer(client, request, Ok(Value::Null));
            }
            return;
        }
        let one = self.sync.one.clone();
        let tx = self.tx.clone();
        let runtime = self.runtime.clone();
        let work = async move {
            let _only = one.lock().await;
            let mut report = Report::default();
            let mut error = None;
            for (peer, link) in links {
                match crate::sync::pull(&peer, link).await {
                    Ok(mut r) => {
                        report.skipped.append(&mut r.skipped);
                        report.conflicts.append(&mut r.conflicts);
                        error = r.lost.or(error);
                    }
                    Err(e) => error = Some(e),
                }
            }
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.synced(report, error);
                if let Some((client, request)) = reply {
                    core.answer(client, request, Ok(Value::Null));
                }
            })));
        };
        self.runtime.spawn_blocking(move || runtime.block_on(work));
    }

    /// Compares with a chosen computer, shows an entry or copies chosen ones.
    pub(super) fn sync_by_hand(&mut self, client: u64, request: Value) {
        let params = request["params"].clone();
        let peer = params["peer"].as_str().map(str::to_owned);
        let other = peer
            .as_ref()
            .and_then(|peer| self.online_links().into_iter().find(|(id, _)| id == peer));
        if peer.is_some() && other.is_none() {
            let offline = Err("The computer is not reachable".into());
            return self.answer(client, request, offline);
        }
        let method = request["method"].as_str().unwrap_or("").to_string();
        let one = self.sync.one.clone();
        let tx = self.tx.clone();
        let runtime = self.runtime.clone();
        let work = async move {
            let _only = one.lock().await;
            let result = match method.as_str() {
                "sync.compare" => crate::sync::compare(other).await,
                "sync.entry" => {
                    let key = params["key"].as_str().unwrap_or("");
                    crate::sync::entry(other.map(|o| o.1), key).await
                }
                _ => match other {
                    Some((peer, link)) => {
                        let chosen = params["entries"].as_array().cloned().unwrap_or_default();
                        crate::sync::apply_chosen(&peer, link, &chosen)
                            .await
                            .map(|report| json!(report))
                    }
                    None => Err("Choose a computer".into()),
                },
            };
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                if method == "sync.apply" && result.is_ok() {
                    core.sync.last = Some(crate::bus::now());
                    core.state_dirty = true;
                }
                core.answer(client, request, result);
            })));
        };
        self.runtime.spawn_blocking(move || runtime.block_on(work));
    }

    /// Sets up or removes the agent tools off the main thread; answers when done.
    pub(super) fn change_setup(&mut self, client: u64, request: Value) {
        let on = request["method"] == "setup.consent";
        let was_consented = self.settings.consented;
        let desktop = on && request["params"]["desktop"].as_bool() == Some(true);
        if desktop && !self.is_app(client) {
            let error = "Only shellrunner's own window and the user's phone give this consent.";
            return self.answer(client, request, Err(error.into()));
        }
        let allow = on
            && request["params"]["allowTools"]
                .as_bool()
                .unwrap_or(!self.settings.consented || self.settings.allow_tools);
        self.settings.consented = on;
        self.settings.allow_tools = allow;
        if desktop {
            self.settings.desktop.confirmed = true;
            if !was_consented {
                self.settings.desktop.disconnected = false;
            }
        }
        self.save_settings();
        if on {
            self.keep_desktop();
        }
        if on {
            self.set_up = crate::install::signature();
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let log = if on {
                crate::install::install(allow)
            } else {
                crate::install::remove()
            };
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.answer(client, request, Ok(json!(log)));
            })));
        });
    }

    fn synced(&mut self, report: Report, error: Option<String>) {
        self.sync.last = Some(crate::bus::now());
        self.sync.report.skipped = report.skipped;
        self.sync.report.conflicts.extend(report.conflicts);
        self.sync.error = error;
        self.state_dirty = true;
    }
}
