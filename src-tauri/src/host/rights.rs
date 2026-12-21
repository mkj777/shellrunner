//! Who a connection is: the Claude desktop app, shellrunner's window, a paired phone.

use serde_json::Value;
use std::path::Path;

use super::{state_file, Core};
use crate::bus;

/// What a folder counts as: its GitHub repository, else the root of its project, else itself.
pub(super) fn project_of(folder: &str) -> String {
    if folder.is_empty() {
        return String::new();
    }
    match crate::repo::project(Path::new(folder)) {
        Some((_, Some(repo))) => repo,
        Some((root, None)) => root.to_string_lossy().replace('\\', "/"),
        None => folder.replace('\\', "/"),
    }
}

fn normal(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

/// Whether two files are the same program: the host runs from a copy of the window's file.
fn same_program(a: &Path, b: &Path) -> bool {
    let len = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
    len(a).is_some()
        && len(a) == len(b)
        && matches!((std::fs::read(a), std::fs::read(b)), (Ok(x), Ok(y)) if x == y)
}

const DESKTOP_APPS: [&str; 3] = [
    "/windowsapps/claude_",
    "/claude.app/contents/",
    "/anthropicclaude/",
];

fn trusts_claims() -> bool {
    cfg!(debug_assertions) && std::env::var("SHELLRUNNER_TRUST_CLAIMED").as_deref() == Ok("1")
}

/// Test builds may take a client for the window without trusting what panes claim.
fn trusts_window() -> bool {
    trusts_claims()
        || cfg!(debug_assertions) && std::env::var("SHELLRUNNER_TRUST_WINDOW").as_deref() == Ok("1")
}

impl Core {
    /// Whether a local connection comes from the Claude desktop app: no terminal of ours above it,
    /// and a program of the app's installation among its parent processes.
    pub(super) fn is_desktop(&self, client: u64, claimed: &str) -> bool {
        if self.clients.get(&client).is_none_or(|c| c.remote) || self.caller_pane(client).is_some()
        {
            return false;
        }
        if trusts_claims() && claimed == "claude-desktop" {
            return true;
        }
        self.caller_chain(client).iter().any(|(pid, _)| {
            bus::exe_path(*pid).is_some_and(|p| {
                let p = normal(&p);
                DESKTOP_APPS.iter().any(|d| p.contains(d))
            })
        })
    }

    /// Whether a connection is shellrunner's own window, told by its program file, or a paired phone.
    pub(super) fn is_app(&self, client: u64) -> bool {
        let Some(c) = self.clients.get(&client) else {
            return false;
        };
        if c.remote {
            return c.greeted;
        }
        if self.caller_pane(client).is_some() || self.is_desktop(client, "") {
            return false;
        }
        if trusts_window() {
            return true;
        }
        let Some(theirs) = c.pid.and_then(bus::exe_path) else {
            return false;
        };
        let helper = crate::install::helper_path();
        normal(&theirs) != normal(&helper.to_string_lossy())
            && std::env::current_exe().is_ok_and(|mine| same_program(Path::new(&theirs), &mine))
    }

    /// Whether a connection may type into terminals: shellrunner's window or a paired phone.
    pub(super) fn may_type(&mut self, client: u64) -> bool {
        let local = self.clients.get(&client).is_some_and(|c| !c.remote);
        if let Some(known) = self.clients.get(&client).and_then(|c| c.app) {
            return known;
        }
        let app = self.is_app(client);
        if let Some(c) = self.clients.get_mut(&client).filter(|_| local) {
            c.app = Some(app);
        }
        app
    }

    /// Whether the user is at the other end: shellrunner's window or a paired phone, and not another
    /// computer of the group, whose agents could speak for it. A device that has not proven itself as
    /// a member yet counts as nobody.
    pub(super) fn decides(&mut self, client: u64) -> bool {
        let paired = self.clients.get(&client).is_some_and(|c| {
            let member = c
                .device
                .as_deref()
                .and_then(|id| self.devices.group.member(id));
            !c.remote || member.is_some_and(|m| !m.computer())
        });
        paired && self.may_type(client)
    }

    /// Removes the chef entry of earlier versions from the settings; its session goes on as one the
    /// user opened.
    pub(super) fn forget_chef(&mut self) {
        let saved: Option<Value> = bus::read_json(&state_file("settings.json"));
        if saved.as_ref().and_then(|s| s.get("chef")).is_some() {
            self.save_settings();
        }
    }

    /// Notes who started the agents of earlier versions, as far as the bus still knows it.
    pub(super) fn recall_starters(&mut self) {
        let mut found = false;
        for (tab, t) in self.layout.tabs.iter_mut() {
            if t.started_by.is_some() {
                continue;
            }
            if let Some(by) = self.bus.pane(tab).and_then(|p| p.started_by.or(p.starter)) {
                t.started_by = Some(by);
                found = true;
            }
        }
        for w in &mut self.layout.workspaces {
            if w.starter.is_none() {
                let first = w.root.panes().first().and_then(|p| p.1.first().cloned());
                w.starter = first.and_then(|t| self.bus.pane(&t)?.starter);
                found |= w.starter.is_some();
            }
        }
        if found {
            self.changed();
        }
    }
}
