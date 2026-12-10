use serde_json::{json, Value};

use super::{Core, Msg};
use crate::sync::Report;

/// How often paired computers are asked for changes, in ticks.
pub(super) const EVERY: u64 = 300;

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
            "on": self.settings.sync,
            "last": self.sync.last,
            "conflicts": self.sync.report.conflicts,
            "skipped": self.sync.report.skipped,
            "error": self.sync.error,
        })
    }

    /// Whether this client is a paired computer; phones get no setup.
    fn is_computer(&self, client: u64) -> bool {
        self.clients
            .get(&client)
            .and_then(|c| c.device.as_deref())
            .is_some_and(|id| self.is_computer_device(id))
    }

    /// Answers a paired computer's question about the setup, off the main thread.
    pub(super) fn offer_sync(&mut self, client: u64, request: Value) -> Result<(), String> {
        if !self.settings.sync || !self.is_computer(client) {
            return Err("Sync is not switched on here".into());
        }
        let tx = self.tx.clone();
        let key = request["params"]["key"].as_str().map(str::to_owned);
        let list = request["method"] == "sync.list";
        std::thread::spawn(move || {
            let result = if list {
                Ok(crate::sync::offer())
            } else {
                crate::sync::fetch(key.as_deref().unwrap_or(""))
            };
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.answer(client, request, result);
            })));
        });
        Ok(())
    }

    /// Pulls from every computer that is online; answers `reply` when done.
    pub(super) fn sync_now(&mut self, reply: Option<(u64, Value)>) {
        if !self.settings.sync {
            if let Some((client, request)) = reply {
                self.answer(client, request, Ok(Value::Null));
            }
            return;
        }
        let links = self.online_links();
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
                    }
                    Err(e) if e.contains("not switched on") => {}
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

    fn synced(&mut self, report: Report, error: Option<String>) {
        self.sync.last = Some(crate::bus::now());
        self.sync.report.skipped = report.skipped;
        self.sync.report.conflicts.extend(report.conflicts);
        self.sync.error = error;
        self.state_dirty = true;
    }
}
