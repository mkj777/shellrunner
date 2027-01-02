use serde_json::{json, Value};
use std::time::{Duration, Instant};

use super::title::Sign;
use super::{Core, Watched};
use crate::bus;
use crate::model::{Dir, Kind, Node, Tab};
use crate::proto::{Frame, VERSION};

const TAILSCALE_WINDOWS: &str = "winget install Tailscale.Tailscale";
const TAILSCALE_MAC: &str = "brew install --cask tailscale";

fn has_pwsh() -> bool {
    if cfg!(debug_assertions) && std::env::var("SHELLRUNNER_PWSH").as_deref() == Ok("missing") {
        return false;
    }
    #[cfg(windows)]
    return crate::shells::pwsh().is_some();
    #[cfg(not(windows))]
    false
}

/// What only the user types, through the window or a paired phone.
const TYPING: [&str; 6] = [
    "chat.fresh",
    "chat.send",
    "chat.set",
    "chat.start",
    "term.input",
    "term.send",
];

/// What only the user does, as whoever pairs a device can say yes with it.
const USER: [&str; 13] = [
    "calls.decide",
    "companion.set",
    "group.invite",
    "group.join",
    "models.own",
    "work.answer",
    "work.approve",
    "work.change",
    "work.done",
    "work.get",
    "work.issue",
    "work.label",
    "work.look",
];

/// What a paired phone may do.
const REMOTE: [&str; 50] = [
    "hello",
    "state",
    "term.attach",
    "term.detach",
    "term.input",
    "term.resize",
    "term.send",
    "term.text",
    "term.seen",
    "chat.get",
    "chat.send",
    "chat.start",
    "chat.set",
    "chat.fresh",
    "companion.set",
    "models.get",
    "usage.refresh",
    "workspace.create",
    "workspace.rename",
    "workspace.pin",
    "workspace.close",
    "workspace.close_alone",
    "tab.new",
    "tab.close",
    "tab.split",
    "tab.show",
    "tab.rename",
    "sync.list",
    "sync.get",
    "sync.put",
    "group.sync",
    "limits.sync",
    "group.invite",
    "group.leave",
    "peer.agents",
    "peer.deliver",
    "peer.start",
    "peer.start_with_provider",
    "peer.transcript",
    "peer.control",
    "peer.subscribe",
    "peer.tasks",
    "peer.task",
    "peer.task_with_provider",
    "peer.task_with_issues",
    "peer.helper",
    "peer.helper_result",
    "peer.queue",
    "peer.work",
    "calls.decide",
];

fn text<'a>(p: &'a Value, key: &str) -> Result<&'a str, String> {
    p[key].as_str().ok_or_else(|| format!("{key} is missing"))
}

fn flag(p: &Value, key: &str) -> bool {
    p[key].as_bool().unwrap_or(false)
}

fn web_address(url: &str) -> Result<&str, String> {
    let ok = ["http://", "https://", "file://"]
        .iter()
        .any(|s| url.starts_with(s))
        || url == "about:blank";
    ok.then_some(url)
        .ok_or_else(|| format!("Invalid address: {url}"))
}

impl Core {
    pub(super) fn request(&mut self, client: u64, message: Value) {
        let method = message["method"].as_str().unwrap_or("").to_string();
        let params = &message["params"];
        let Some(c) = self.clients.get(&client) else {
            return;
        };
        let (remote, greeted) = (c.remote, c.greeted);
        if TYPING.contains(&method.as_str()) && !self.may_type(client) {
            let refused = "Only shellrunner's window and the user's phone type into terminals.";
            return self.answer(client, message, Err(refused.into()));
        }
        if USER.contains(&method.as_str()) && (greeted || !remote) && !self.decides(client) {
            let refused = "Only the user does this, in shellrunner's window or on their phone.";
            return self.answer(client, message, Err(refused.into()));
        }
        if method.starts_with("screens.") {
            return self.screens(client, message);
        }
        if !remote {
            if method == "group.leave" {
                return self.leave_group(client, message);
            }
            let deferred = match method.as_str() {
                "group.join" => text(params, "code")
                    .and_then(|code| self.join_group(client, message.clone(), code))
                    .map(|()| true),
                _ => self.forward(client, &message),
            };
            match deferred {
                Ok(true) => return,
                Ok(false) => {}
                Err(error) => return self.answer(client, message, Err(error)),
            }
        }
        if remote && greeted && method == "group.leave" {
            let id = self.clients.get(&client).and_then(|c| c.device.clone());
            self.answer(client, message, Ok(Value::Null));
            let _ = id.map(|id| self.remove_member(&id));
            return;
        }
        if remote && greeted && method == "group.sync" {
            return self.group_sync(client, message);
        }
        if remote && greeted && method == "limits.sync" {
            return self.offer_limits(client, message);
        }
        if remote && greeted && ["sync.list", "sync.get", "sync.put"].contains(&method.as_str()) {
            if let Err(error) = self.offer_sync(client, message.clone()) {
                self.answer(client, message, Err(error));
            }
            return;
        }
        if !remote && ["sync.compare", "sync.entry", "sync.apply"].contains(&method.as_str()) {
            return self.sync_by_hand(client, message);
        }
        if !remote
            && [
                "agents.list",
                "agents.send",
                "agents.read",
                "agents.start",
                "agents.control",
                "agents.handover",
            ]
            .contains(&method.as_str())
        {
            return self.ask_others(client, message);
        }
        if !remote && method.starts_with("tasks.") {
            return self.tasks_request(client, message);
        }
        if !remote && ["setup.consent", "setup.remove"].contains(&method.as_str()) {
            return self.change_setup(client, message);
        }
        if !remote
            && [
                "desktop.add",
                "desktop.remove",
                "desktop.allow",
                "desktop.told",
            ]
            .contains(&method.as_str())
        {
            return self.change_desktop(client, message);
        }
        if !remote && method == "tailscale.status" {
            return self.tailscale_status(client, message);
        }
        if !remote && method == "sync.now" {
            return self.sync_now(Some((client, message)));
        }
        if !remote && method == "recent.list" {
            return self.recent_list(client, message);
        }
        if method == "peer.work" {
            return self.work_from_peer(client, message);
        }
        if !remote && method.starts_with("work.")
            || remote
                && greeted
                && matches!(
                    method.as_str(),
                    "work.get"
                        | "work.leave"
                        | "work.answer"
                        | "work.change"
                        | "work.done"
                        | "work.look"
                        | "work.approve"
                )
        {
            return self.work_request(client, message);
        }
        if !remote && method == "load.get" {
            return self.load(client, message);
        }
        if remote && greeted && matches!(method.as_str(), "peer.start" | "peer.start_with_provider")
        {
            return self.start_for_peer(client, message);
        }
        if remote
            && greeted
            && matches!(
                method.as_str(),
                "peer.task" | "peer.task_with_provider" | "peer.task_with_issues"
            )
        {
            return self.task_for_peer(client, message);
        }
        if remote && greeted && method == "peer.helper" {
            return self.helper_for_peer(client, message);
        }
        if remote && greeted && method == "peer.queue" {
            return self.queue_for_peer(client, message);
        }
        let result = if method == "hello" {
            self.hello(client, remote, params)
        } else if remote && !greeted {
            Err("This device is not paired".into())
        } else if remote
            && (!REMOTE.contains(&method.as_str())
                || method == "term.resize" && !self.is_computer(client)
                || method.starts_with("chat.") && method != "chat.get" && !self.decides(client))
        {
            Err(super::providers::UNKNOWN_THERE.into())
        } else {
            self.call(client, &method, params)
        };
        let failed_hello = result.is_err() && method == "hello" && remote;
        self.answer(client, message, result);
        if failed_hello {
            self.clients.remove(&client);
        }
    }

    /// Asks Tailscale off the host's loop, which must not wait for another program.
    fn tailscale_status(&self, client: u64, request: Value) {
        let Some(out) = self.clients.get(&client).map(|c| c.out.clone()) else {
            return;
        };
        let install = if cfg!(windows) {
            TAILSCALE_WINDOWS
        } else {
            TAILSCALE_MAC
        };
        self.runtime.spawn_blocking(move || {
            let status = json!({"state": super::remote::tailscale_state(), "install": install});
            let _ = out.send(Frame::Json(json!({"id": request["id"], "ok": status})));
        });
    }

    /// Looks for the folders off the host's loop, as a drive that is away takes long to say so.
    fn recent_list(&self, client: u64, request: Value) {
        let Some(out) = self.clients.get(&client).map(|c| c.out.clone()) else {
            return;
        };
        let recent = self.recent.clone();
        let (folder, home) = (self.settings.start_dir.clone(), self.home.clone());
        self.runtime.spawn_blocking(move || {
            let found = json!({
                "entries": crate::recent::existing(&recent),
                "nearby": crate::recent::repositories_in(&folder, &home),
            });
            let _ = out.send(Frame::Json(json!({"id": request["id"], "ok": found})));
        });
    }

    /// Measures how busy the computer is, off the host's loop.
    fn load(&self, client: u64, request: Value) {
        let Some(out) = self.clients.get(&client).map(|c| c.out.clone()) else {
            return;
        };
        let shell = |tab: &String| self.terms.get(tab)?.pty.as_ref()?.pid;
        let workspaces = self.layout.workspaces.iter();
        let terminals: Vec<(Option<String>, u32)> = workspaces
            .flat_map(|w| {
                let shells = self.layout.tabs_of(&w.id).into_iter();
                shells.filter_map(|tab| Some((Some(w.id.clone()), shell(&tab)?)))
            })
            .collect();
        let tabs = self.layout.tabs.values().filter(|t| t.kind == Kind::Term);
        let mut folders: Vec<String> = tabs.map(|t| t.cwd.clone()).collect();
        folders.push(self.start_dir());
        self.runtime.spawn_blocking(move || {
            let details = flag(&request["params"], "details");
            let load = crate::load::measure(&folders, details.then_some(&terminals));
            let _ = out.send(Frame::Json(json!({"id": request["id"], "ok": load})));
        });
    }

    pub(super) fn answer(&self, client: u64, request: Value, result: Result<Value, String>) {
        let id = &request["id"];
        match result {
            Ok(ok) => self.send(client, json!({"id": id, "ok": ok})),
            Err(error) => self.send(client, json!({"id": id, "error": error})),
        }
    }

    fn hello(&mut self, client: u64, remote: bool, params: &Value) -> Result<Value, String> {
        if params["protocol"].as_u64() != Some(VERSION.into()) {
            return Err(
                "This app and this computer speak different versions: update shellrunner on both"
                    .into(),
            );
        }
        let mut out = if remote {
            self.authenticate(client, params)?
        } else {
            json!({})
        };
        let greeted = out["challenge"].is_null();
        if let Some(c) = self.clients.get_mut(&client) {
            c.greeted = greeted;
        }
        out["protocol"] = json!(VERSION);
        out["version"] = json!(env!("CARGO_PKG_VERSION"));
        Ok(out)
    }

    /// The limits of every account of this computer, for agents: no tokens, no credentials.
    fn limits_list(&self) -> Value {
        let now = bus::now();
        let window = |w: &Option<crate::limits::Window>| {
            w.as_ref().map(|w| {
                json!({"used_percent": w.utilization, "resets_at": w.resets_at, "resets_in_seconds": w.resets_in(now)})
            })
        };
        let accounts: Vec<Value> = self
            .visible_accounts()
            .map(|a| {
                let usage = self.usage.by_account.get(&a.id).map(|u| u.as_of(now));
                let forecast = crate::limits::forecast(self.usage.by_account.get(&a.id).into_iter(), now);
                json!({
                    "account": self.settings.name_of(&a.id),
                    "kind": a.kind,
                    "main_account": a.id == self.settings.main_account,
                    "plan": usage.as_ref().and_then(|u| u.plan.clone()).or_else(|| a.subscription.clone()),
                    "five_hour": usage.as_ref().and_then(|u| window(&u.five_hour)),
                    "seven_day": usage.as_ref().and_then(|u| window(&u.seven_day)),
                    "monthly": usage.as_ref().and_then(|u| window(&u.monthly)),
                    "weekly_forecast": forecast.map(|f| json!({"level": f.level, "text": f.text, "empty_at": f.at})),
                    "full_until": self.usage.by_account.get(&a.id).and_then(|u| crate::limits::full_until(u, now)),
                    "may_take_over": self.settings.takes_over(&a.id),
                    "fetched_seconds_ago": usage.as_ref().and_then(|u| u.fetched_at).map(|t| (now - t / 1000.0).max(0.0) as u64),
                    "login_expired": usage.as_ref().is_some_and(|u| u.expired),
                })
            })
            .collect();
        json!({"computer": self.computer_name(), "summary": self.limits_say(now), "accounts": accounts})
    }

    pub(super) fn snapshot(&self) -> Value {
        let now = bus::now();
        let usage = self.usage.as_of(now);
        let tabs: serde_json::Map<String, Value> = self
            .layout
            .tabs
            .iter()
            .map(|(id, t)| {
                let term = self.terms.get(id);
                let agent = t
                    .agent
                    .as_ref()
                    .map(|a| a.kind.as_str())
                    .or_else(|| {
                        let titled = term.is_some_and(|x| x.sign != Sign::None);
                        (titled && bus::kind_of(&t.account) == "claude").then_some("claude")
                    });
                let state = json!({
                    "kind": t.kind,
                    "name": t.name,
                    "label": self.layout.label(id, &self.home),
                    "cwd": t.cwd,
                    "repo": crate::repo::github(&t.cwd),
                    "url": t.url,
                    "agent": agent,
                    "status": term.map(|x| x.status.as_str()).filter(|s| !s.is_empty()),
                    "busy": term.is_some_and(|x| x.busy()),
                    "waiting": term.is_some_and(|x| x.waiting || x.hangs),
                    "asks": self.asks_user(id),
                    "account": t.account,
                    "goesOnAt": self.goes_on_at(id),
                    "switching": term.and_then(|x| x.handover.as_ref()?.switching_to()).map(|a| self.settings.name_of(a)),
                    "closeAsked": self.close_asked.get(id).map(|(at, _)| at),
                    "closeWith": self.close_batch(id),
                    "sleepAsked": term.and_then(|x| x.sleep_asked),
                    "switchAsked": self.switch_asked.get(id).map(|to| self.settings.name_of(to)),
                    "startedBy": t.started_by,
                    "size": term.map(|x| x.screen.size()),
                    "context": self.contexts.of(id, now),
                });
                (id.clone(), state)
            })
            .collect();
        let parents = self.layout.parents();
        let workspaces: Vec<Value> = self
            .layout
            .workspaces
            .iter()
            .map(|w| {
                let mine = self.layout.tabs_of(&w.id);
                let terms = || mine.iter().filter_map(|t| self.terms.get(t));
                let waits = |t: &&String| {
                    let waiting = |t: &super::Term| t.waiting || t.hangs;
                    self.terms.get(*t).is_some_and(waiting) || self.asks_user(t)
                };
                let mut v = serde_json::to_value(w).unwrap_or_default();
                v["name"] = json!(self.layout.workspace_name(w, &self.home));
                v["waiting"] = json!(mine.iter().filter(waits).count());
                v["busy"] = json!(terms().any(|t| t.busy()));
                let mut repos: Vec<String> = Vec::new();
                for tab in mine.iter().filter_map(|t| self.layout.tabs.get(t)) {
                    if let Some(repo) = crate::repo::github(&tab.cwd) {
                        if !repos.contains(&repo) {
                            repos.push(repo);
                        }
                    }
                }
                v["repos"] = json!(repos);
                if let Some(v) = v.as_object_mut() {
                    v.remove("starter");
                }
                let parent = parents.get(&w.id);
                v["parent"] = json!(parent);
                v["startedBy"] = json!(parent
                    .and_then(|p| self.layout.workspace(p))
                    .map(|p| self.layout.workspace_name(p, &self.home))
                    .or_else(|| mine.iter().find_map(|t| self
                        .layout
                        .tabs
                        .get(t)?
                        .started_by
                        .clone())));
                v["desktop"] = json!(w.by_desktop_app());
                v["opened"] = json!(self.layout.opened_by_agent(w));
                // An open one before one that is over, then the latest work.
                let with_pr = mine
                    .iter()
                    .filter_map(|t| {
                        let tab = self.layout.tabs.get(t)?;
                        let pr = tab.pull_request.as_ref()?;
                        let at = tab.session.work.last().map_or(0.0, |w| w.at);
                        Some((t, pr, at))
                    })
                    .min_by(|(_, a, a_at), (_, b, b_at)| {
                        let open = b.over.is_none().cmp(&a.over.is_none());
                        open.then(b_at.total_cmp(a_at))
                    })
                    .map(|(t, pr, _)| (t, pr, self.stays(t)));
                v["pullRequest"] = json!(with_pr.map(|(_, pr, _)| pr));
                v["pullRequestUrls"] = json!(mine
                    .iter()
                    .filter_map(|t| Some(&self.layout.tabs.get(t)?.pull_request.as_ref()?.url))
                    .collect::<Vec<_>>());
                let task = mine.iter().find_map(|tab| self.task_tab(tab));
                v["task"] = json!(task.is_some());
                v["taskRepo"] = json!(task.and_then(|t| crate::repo::github(&t.folder)));
                v["needs"] = self.needs(&mine, with_pr.map(|(tab, pr, _)| (tab, pr)));
                v["stuckUntil"] = json!(self.stuck_until(&mine));
                v["spent"] = self.contexts.spent(&mine, &usage);
                v["answersFor"] = json!(self.answers_for(&mine));
                if let Some((_, _, Some(why))) = with_pr {
                    v["pullRequest"]["stays"] = json!(why);
                }
                if let Some(front) = with_pr.and_then(|(_, pr, _)| self.waits_for(&pr.url)) {
                    v["pullRequest"]["waitsFor"] = json!(front);
                }
                v["used"] = json!(mine
                    .iter()
                    .filter_map(|t| self.layout.tabs.get(t)?.used)
                    .reduce(f64::max));
                v
            })
            .collect();
        let accounts: Vec<Value> = self
            .accounts
            .iter()
            .map(|a| {
                json!({
                    "id": a.id,
                    "name": self.settings.name_of(&a.id),
                    "kind": a.kind,
                    "isDefault": a.is_default,
                    "subscription": a.subscription,
                    "hidden": self.settings.hidden_accounts.contains(&a.id),
                    "takesOver": self.settings.takes_over(&a.id),
                    "forecast": crate::limits::forecast(self.usage.by_account.get(&a.id).into_iter(), bus::now()),
                })
            })
            .collect();
        let claude = self
            .accounts
            .iter()
            .filter(|a| a.kind == "claude" && !self.settings.hidden_accounts.contains(&a.id))
            .filter_map(|a| self.usage.by_account.get(&a.id));
        json!({
            "workspaces": workspaces,
            "answersFor": self.answers_without_agent(),
            "conflicts": self.conflicts_state(),
            "tabs": tabs,
            "accounts": accounts,
            "usage": usage,
            "forecast": crate::limits::forecast(claude, bus::now()),
            "remote": self.remote_state(),
            "settings": {
                "startDir": self.settings.start_dir,
                "autostart": self.settings.autostart,
                "consented": self.settings.consented,
                "agentsFromOthers": self.settings.agents_from_others,
                "awake": self.settings.awake,
                "leanMcp": self.settings.lean_mcp,
                "checkWatch": self.settings.check_watch,
                "startIssues": self.settings.start_issues,
                "chatView": self.settings.chat_view,
                "sharedMcp": self.settings.shared_mcp,
                "mainAccount": self.settings.main_account,
                "cpuLimit": self.cpu_limit(),
                "cpuAll": crate::cpu::threads(),
            },
            "queue": self.queue.shown(),
            "calls": self.calls_state(),
            "companions": self.companions_state(),
            "mine": self.waiting_state(),
            "stuck": self.stuck,
            "home": self.home,
            "system": super::peers::own_system(),
        })
    }

    fn start_dir(&self) -> String {
        Some(self.settings.start_dir.clone())
            .filter(|d| !d.trim().is_empty())
            .unwrap_or_else(|| self.home.clone())
    }

    /// A new tab of the wanted kind, not yet placed.
    fn new_tab(&self, params: &Value, cwd: String) -> Result<Tab, String> {
        let account = params["account"].as_str();
        let browser = params["kind"] == "browser";
        let url = match params["url"].as_str() {
            Some(u) => web_address(u)?.to_string(),
            None if browser => "about:blank".into(),
            None => String::new(),
        };
        Ok(Tab {
            kind: if browser { Kind::Browser } else { Kind::Term },
            url,
            cwd: params["cwd"].as_str().map(str::to_owned).unwrap_or(cwd),
            account: account.unwrap_or(bus::default_account(None)).into(),
            used: Some(bus::now()),
            ..Default::default()
        })
    }

    /// Starts the shell of a tab that was just placed.
    fn placed(&mut self, tab: &str) -> Value {
        if self
            .layout
            .tabs
            .get(tab)
            .is_some_and(|t| t.kind == Kind::Term)
        {
            self.open_term(tab, false);
            self.sync_live();
        }
        self.changed();
        json!({"tab": tab})
    }

    /// The folder a tab next to `near` starts in.
    fn beside(&self, near: Option<&str>) -> String {
        near.and_then(|t| self.layout.tabs.get(t))
            .map(|t| t.cwd.clone())
            .unwrap_or_else(|| self.start_dir())
    }

    fn active_tab(&self, workspace: &str, pane: Option<&str>) -> Option<String> {
        let root: &Node = &self.layout.workspace(workspace)?.root;
        let panes = root.panes();
        panes
            .iter()
            .find(|p| Some(p.0) == pane)
            .or_else(|| panes.first())
            .map(|p| p.2.to_string())
    }

    pub(super) fn working_agent(&self, tabs: &[String]) -> bool {
        tabs.iter().any(|t| {
            self.terms
                .get(t)
                .is_some_and(|x| x.busy() || x.handover.is_some())
        })
    }

    pub(super) fn create_workspace(&mut self, params: &Value) -> Result<Value, String> {
        let tab = self.new_tab(params, self.start_dir())?;
        let (workspace, tab) = self.layout.create_workspace(tab, "");
        if let Some(name) = params["name"].as_str() {
            self.layout.workspace_mut(&workspace)?.custom_name = Some(name.into());
        }
        if flag(params, "top") {
            let first = self.layout.workspaces.first().map(|w| w.id.clone());
            self.layout.move_workspace(&workspace, first.as_deref())?;
        }
        let mut out = self.placed(&tab);
        out["workspace"] = json!(workspace);
        Ok(out)
    }

    fn add_account(&mut self, params: &Value) -> Result<Value, String> {
        let name = text(params, "name")?.trim().to_string();
        let codex = params["kind"] == "codex";
        let id = crate::accounts::create(&name, codex)?;
        self.settings.account_names.insert(id.clone(), name.clone());
        self.settings.hidden_accounts.retain(|a| a != &id);
        self.save_settings();
        if !codex && self.settings.consented {
            for line in crate::install::join(&id, self.settings.allow_tools) {
                crate::log::note(&line);
            }
        }
        let account = (!codex).then(|| id.clone());
        let label = if codex { format!("{name} login") } else { name };
        let mut out = self.create_workspace(&json!({"account": account, "name": label}))?;
        let line = if codex {
            let dir = crate::paths::home()
                .unwrap_or_default()
                .join(&id)
                .to_string_lossy()
                .into_owned();
            crate::term::command_line(
                cfg!(windows),
                None,
                "CODEX_HOME",
                Some(&dir),
                &["codex".into(), "login".into()],
            )
        } else {
            "claude".into()
        };
        if let Some(term) = out["tab"].as_str().and_then(|t| self.terms.get_mut(t)) {
            term.write(&line);
            term.enters.push(bus::now() + 0.2);
        }
        out["account"] = json!(id);
        Ok(out)
    }

    fn set_account(&mut self, params: &Value) -> Result<Value, String> {
        let id = text(params, "account")?.to_string();
        if let Some(name) = params["name"].as_str() {
            if name.trim().is_empty() {
                self.settings.account_names.remove(&id);
            } else {
                self.settings
                    .account_names
                    .insert(id.clone(), name.trim().into());
            }
        }
        if let Some(hidden) = params["hidden"].as_bool() {
            self.settings.hidden_accounts.retain(|a| a != &id);
            if hidden {
                self.settings.hidden_accounts.push(id.clone());
            }
        }
        if let Some(on) = params["takesOver"].as_bool() {
            self.settings.takes_over.insert(id, on);
        }
        self.save_settings();
        Ok(Value::Null)
    }

    fn setup_status(&self) -> Value {
        let found = |names: &[&str]| names.iter().any(|n| crate::shells::on_path(n).is_some());
        let requirement = |name: &str, found: bool, install: &str| json!({"name": name, "found": found, "install": install, "optional": false});
        let optional = |name: &str, found: bool, install: &str| json!({"name": name, "found": found, "install": install, "optional": true});
        #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
        let mut requirements = if cfg!(windows) {
            vec![
                requirement(
                    "PowerShell 7",
                    has_pwsh(),
                    "winget install Microsoft.PowerShell",
                ),
                requirement(
                    "Git for Windows",
                    found(&["git.exe"]),
                    "winget install Git.Git",
                ),
                requirement(
                    "Claude Code",
                    found(&["claude.exe", "claude.cmd", "claude.ps1"]),
                    "irm https://claude.ai/install.ps1 | iex",
                ),
                optional(
                    "Codex (optional)",
                    crate::codex::codex_exe().is_some(),
                    "winget install OpenAI.Codex",
                ),
                optional(
                    "Tailscale (only to connect devices)",
                    super::remote::tailscale_installed(),
                    TAILSCALE_WINDOWS,
                ),
            ]
        } else {
            vec![
                requirement("Git", found(&["git"]), "xcode-select --install"),
                requirement(
                    "Claude Code",
                    found(&["claude"]),
                    "curl -fsSL https://claude.ai/install.sh | bash",
                ),
                optional(
                    "Codex (optional)",
                    found(&["codex"]),
                    "brew install --cask codex",
                ),
                optional(
                    "Tailscale (only to connect devices)",
                    super::remote::tailscale_installed(),
                    TAILSCALE_MAC,
                ),
            ]
        };
        #[cfg(target_os = "macos")]
        if crate::install::needs_moving() {
            requirements.push(requirement(
                "shellrunner in Applications",
                false,
                "Drag shellrunner into Applications and open it again",
            ));
        }
        json!({
            "consented": self.settings.consented,
            "allowTools": self.settings.allow_tools,
            "missing": if self.settings.consented { crate::install::missing() } else { Vec::new() },
            "desktop": self.desktop_report(),
            "changes": crate::install::changes(),
            "requirements": requirements,
        })
    }

    fn call(&mut self, client: u64, method: &str, p: &Value) -> Result<Value, String> {
        let home = self.home.clone();
        let ok = Ok(Value::Null);
        if matches!(
            method,
            "focus" | "term.attach" | "term.input" | "term.send" | "chat.get"
        ) && !(method == "chat.get" && flag(p, "quiet"))
        {
            if let Some(tab) = p["tab"].as_str() {
                self.wake_sleeper(tab);
            }
        }
        match method {
            "state" => {
                let remote = self.clients.get(&client).is_some_and(|c| c.remote);
                Ok(self.state_for(remote))
            }
            "focus" => {
                let tab = p["tab"].as_str().map(str::to_owned);
                if let Some(c) = self.clients.get_mut(&client) {
                    c.focus = tab.clone();
                }
                if let Some(tab) = tab {
                    self.seen(&tab);
                }
                ok
            }
            "workspace.create" => self.create_workspace(p),
            "workspace.rename" => {
                let name = p["name"].as_str().map(str::trim).filter(|n| !n.is_empty());
                let id = text(p, "workspace")?;
                let was = self
                    .layout
                    .workspace(id)
                    .map(|w| self.layout.workspace_name(w, &self.home));
                let ws = self.layout.workspace_mut(id)?;
                ws.renamed = name.is_some_and(|n| ws.renamed || was.as_deref() != Some(n));
                ws.custom_name = name.map(str::to_owned);
                self.changed();
                self.save();
                ok
            }
            "workspace.pin" => {
                self.layout.pin(text(p, "workspace")?, flag(p, "pinned"))?;
                self.changed();
                ok
            }
            "workspace.move" => {
                self.layout
                    .move_workspace(text(p, "workspace")?, p["before"].as_str())?;
                self.changed();
                ok
            }
            "workspace.close" => {
                self.close_workspace(text(p, "workspace")?, flag(p, "force"))?;
                ok
            }
            "workspace.close_alone" => {
                self.close_workspace_alone(text(p, "workspace")?, flag(p, "force"))?;
                ok
            }
            "tab.new" => {
                let ws = text(p, "workspace")?;
                let pane = p["pane"].as_str();
                let near = self.active_tab(ws, pane);
                let cwd = self.beside(near.as_deref());
                let tab = self.new_tab(p, cwd)?;
                let id = self.layout.add_tab(ws, pane, tab, &home)?;
                Ok(self.placed(&id))
            }
            "tab.split" => {
                let at = text(p, "tab")?;
                self.layout.place_of(at).ok_or("There is no such tab")?;
                let cwd = self.beside(Some(at));
                let tab = self.new_tab(p, cwd)?;
                let dir = if p["dir"] == "col" {
                    Dir::Col
                } else {
                    Dir::Row
                };
                let id = self.layout.split(at, dir, tab)?;
                Ok(self.placed(&id))
            }
            "tab.link" => {
                let from = text(p, "tab")?;
                let url = web_address(text(p, "url")?)?.to_string();
                let (ws, _) = self.layout.place_of(from).ok_or("There is no such tab")?;
                let existing = self.layout.tabs_of(&ws).into_iter().find(|t| {
                    self.layout
                        .tabs
                        .get(t)
                        .is_some_and(|t| t.kind == Kind::Browser)
                });
                match existing {
                    Some(id) => {
                        if let Some(t) = self.layout.tabs.get_mut(&id) {
                            t.url = url.clone();
                            t.title.clear();
                        }
                        self.layout.select(&id)?;
                        self.event("navigate", json!({"tab": id, "url": url}));
                        self.changed();
                        Ok(json!({"tab": id}))
                    }
                    None => {
                        let cwd = self.beside(Some(from));
                        let tab = self.new_tab(&json!({"kind": "browser", "url": url}), cwd)?;
                        let id = self.layout.split(from, Dir::Row, tab)?;
                        Ok(self.placed(&id))
                    }
                }
            }
            "tab.url" => {
                let id = text(p, "tab")?;
                if let Some(t) = self.layout.tabs.get_mut(id) {
                    if let Some(url) = p["url"].as_str() {
                        t.url = web_address(url)?.to_string();
                    }
                    if let Some(title) = p["title"].as_str() {
                        t.title = title.to_string();
                    }
                    self.changed();
                }
                ok
            }
            "tab.close" => {
                self.close_tab(text(p, "tab")?, flag(p, "force"))?;
                ok
            }
            "tab.show" => {
                self.layout.show(text(p, "tab")?, text(p, "pane")?, &home)?;
                self.changed();
                ok
            }
            "tab.select" => {
                let id = text(p, "tab")?;
                self.layout.select(id)?;
                self.seen(id);
                self.changed();
                ok
            }
            "tab.rename" => {
                let name = p["name"].as_str().map(str::trim).filter(|n| !n.is_empty());
                let t = self
                    .layout
                    .tabs
                    .get_mut(text(p, "tab")?)
                    .ok_or("There is no such tab")?;
                t.name = name.map(str::to_owned);
                self.changed();
                ok
            }
            "split.ratio" => {
                let ratio = p["ratio"].as_f64().ok_or("ratio is missing")?;
                self.layout
                    .ratio(text(p, "workspace")?, text(p, "split")?, ratio)?;
                self.changed();
                ok
            }
            "term.attach" => {
                let tab = text(p, "tab")?;
                let term = self.terms.get(tab).ok_or("There is no such terminal")?;
                let (cols, rows) = term.screen.size();
                let data = term.screen.snapshot();
                if let Some(c) = self.clients.get_mut(&client) {
                    let _ = c.out.send(super::resized(tab, cols, rows));
                    let _ = c.out.send(Frame::Output {
                        tab: tab.to_string(),
                        data,
                    });
                    c.attached.insert(tab.to_string());
                }
                Ok(json!({"cols": cols, "rows": rows}))
            }
            "term.detach" => {
                let tab = text(p, "tab")?;
                self.stop_driving(client, Some(tab));
                if let Some(c) = self.clients.get_mut(&client) {
                    c.attached.remove(tab);
                }
                ok
            }
            "term.input" => {
                let tab = text(p, "tab")?;
                let data = text(p, "data")?;
                let term = self.terms.get_mut(tab).ok_or("There is no such terminal")?;
                let user = p["user"].as_bool().unwrap_or(true);
                // A key pressed now would land in the menus shellrunner is clicking through.
                if user && term.switching() {
                    return ok;
                }
                let now = bus::now();
                if user {
                    self.wait_key(tab, data);
                    let term = self.terms.get_mut(tab).ok_or("There is no such terminal")?;
                    term.input.typed(data, now);
                    if data == "\r"
                        || data == "\x1b"
                        || data.starts_with(|c: char| c.is_ascii_digit())
                    {
                        self.answered(tab);
                    }
                }
                let term = self.terms.get_mut(tab).ok_or("There is no such terminal")?;
                term.write(data);
                if user {
                    self.seen(tab);
                    self.worked(tab, now);
                }
                ok
            }
            "term.closeask" => {
                let tab = text(p, "tab")?.to_string();
                let mut tabs = vec![tab.clone()];
                if p["all"].as_bool() == Some(true) {
                    tabs.extend(self.close_batch(&tab));
                }
                if p["close"].as_bool() == Some(true) {
                    if !self.layout.tabs.contains_key(&tab) {
                        return Err("There is no such tab".into());
                    }
                    tabs.retain(|t| self.layout.tabs.contains_key(t));
                    for tab in tabs {
                        self.drop_tab(&tab);
                    }
                } else {
                    for tab in &tabs {
                        if self.close_asked.remove(tab).is_some() {
                            self.state_dirty = true;
                        }
                    }
                }
                ok
            }
            "term.sleepask" => {
                let tab = text(p, "tab")?;
                if p["sleep"].as_bool() == Some(true)
                    && self.terms.get(tab).is_some_and(|t| !Self::may_sleep(t))
                {
                    return Err("It has unsent input or a handover and stays awake".into());
                }
                if let Some(term) = self.terms.get_mut(tab) {
                    term.sleep_asked = None;
                    self.state_dirty = true;
                }
                if p["sleep"].as_bool() == Some(true) {
                    if !self.can_come_back(tab) {
                        return Err("shellrunner could not resume this agent, so it stays awake".into());
                    }
                    self.put_to_sleep_now(tab);
                }
                ok
            }
            "term.switchask" => self.answer_switch(text(p, "tab")?, flag(p, "switch")),
            "term.send" => {
                let tab = text(p, "tab")?;
                let line = text(p, "text")?;
                let term = self.terms.get_mut(tab).ok_or("There is no such terminal")?;
                if term.switching() {
                    return Err("This terminal is switching accounts".into());
                }
                let now = bus::now();
                let written = line.replace("\r\n", "\n").replace('\n', "\x1b\r");
                term.write(&written);
                term.input.typed("\r", now);
                term.enters.push(now + 0.3);
                self.answered(tab);
                self.seen(tab);
                self.worked(tab, now);
                ok
            }
            "sync.auto" => {
                self.settings.autosync = flag(p, "on");
                self.save_settings();
                self.sync_now(None);
                ok
            }
            "group.rename" => {
                self.rename_member(text(p, "member")?, text(p, "name")?)?;
                ok
            }
            "group.remove" => {
                self.remove_member(text(p, "member")?)?;
                ok
            }
            "group.invite" => self.invite(),
            "calls.decide" => self.decide_call(text(p, "id")?, flag(p, "yes")),
            "calls.prompt" | "calls.blocked" | "calls.wait" | "calls.pass" => {
                self.call_hook(client, method, p)
            }
            "computer.rename" => {
                self.settings.computer_name = text(p, "name")?.trim().chars().take(60).collect();
                self.save_settings();
                self.update_own_entry();
                self.state_dirty = true;
                self.peers_dirty = true;
                ok
            }
            "agents.subscribe" => Err("Subscriptions are gone: nobody waits for another agent. The state of a task is in the task list.".into()),
            "mcp.lean" => {
                self.settings.lean_mcp = flag(p, "on");
                self.save_settings();
                ok
            }
            "mcp.share" => {
                let name = text(p, "name")?.to_string();
                self.settings.shared_mcp.retain(|n| n != &name);
                if flag(p, "on") {
                    self.settings.shared_mcp.push(name);
                }
                self.save_settings();
                ok
            }
            "mcp.servers" => Ok(json!(crate::install::shareable_mcp(
                &self.default_account()
            ))),
            "agents.allow" => {
                self.settings.agents_from_others = flag(p, "on");
                self.save_settings();
                ok
            }
            "peer.agents" | "peer.deliver" | "peer.transcript" | "peer.control"
            | "peer.subscribe" => self.answer_peer(client, method, p),
            "peer.tasks" => self.tasks_for_peer(client),
            "peer.helper_result" => self.helper_result_from_peer(client, p),
            "term.resize" => {
                let tab = text(p, "tab")?;
                let size = |k: &str| p[k].as_u64().map(|n| n.clamp(2, 1000) as u16);
                let (cols, rows) = size("cols").zip(size("rows")).ok_or("Size is missing")?;
                let claim = p["claim"].as_bool().unwrap_or(true);
                if !self.resize(client, tab, cols, rows, claim) {
                    return Err("There is no such terminal".into());
                }
                ok
            }
            "term.text" => {
                let term = self
                    .terms
                    .get(text(p, "tab")?)
                    .ok_or("There is no such terminal")?;
                let lines = p["lines"].as_u64().unwrap_or(200) as usize;
                Ok(json!({"text": term.screen.text(lines)}))
            }
            "term.seen" => {
                self.seen(text(p, "tab")?);
                ok
            }
            "chat.get" => {
                let tab = text(p, "tab")?;
                let seen = self.chat_stamp(tab).ok_or("There is no such terminal")?;
                let chat = self.chat(tab).ok_or("There is no such terminal")?;
                if let Some(c) = self.clients.get_mut(&client) {
                    c.chat = Some(Watched {
                        tab: tab.to_string(),
                        seen,
                        live: flag(p, "live"),
                    });
                }
                Ok(chat)
            }
            "chat.send" => self.chat_send(text(p, "tab")?, text(p, "text")?),
            "chat.fresh" => self.chat_fresh(p),
            "chat.set" => self.chat_set(p),
            "chat.start" => self.chat_start(p),
            "companion.set" => self.set_companion(p),
            "companion.rename" => self.rename_companion(client, p),
            "account.add" => self.add_account(p),
            "account.set" => self.set_account(p),
            "usage.refresh" => {
                if self.clients.get(&client).is_some_and(|c| c.remote) {
                    self.refresh_limits();
                }
                ok
            }
            "settings.set" => {
                if let Some(dir) = p["startDir"].as_str() {
                    self.settings.start_dir = dir.trim().into();
                }
                if let Some(on) = p["autostart"].as_bool() {
                    self.settings.autostart = on;
                    self.apply_autostart();
                }
                if let Some(main) = p["mainAccount"].as_str() {
                    let known = main.is_empty()
                        || self
                            .accounts
                            .iter()
                            .any(|a| a.id == main && a.kind == "claude");
                    if !known {
                        return Err("There is no such Claude account".into());
                    }
                    self.settings.main_account = main.into();
                }
                if let Some(on) = p["checkWatch"].as_bool() {
                    self.settings.check_watch = on;
                }
                if let Some(most) = p["startIssues"].as_u64() {
                    self.settings.start_issues = most.min(super::queue::MOST) as usize;
                }
                if let Some(on) = p["chatView"].as_bool() {
                    self.settings.chat_view = on;
                    self.keep_companions();
                    self.tell_identities();
                }
                let before = self.cpu_limit();
                if let Some(on) = p["cpuLimit"].as_bool() {
                    self.settings.cpu_limit = on;
                }
                if let Some(threads) = p["cpuThreads"].as_u64() {
                    self.settings.cpu_threads = threads as usize;
                }
                if self.cpu_limit() != before {
                    self.limit_terminals(before);
                }
                self.save_settings();
                ok
            }
            "awake.set" => {
                self.settings.awake = flag(p, "on");
                self.apply_awake();
                self.save_settings();
                ok
            }
            "setup.status" => Ok(self.setup_status()),
            "limits.list" => Ok(self.limits_list()),
            "limits.brief" => {
                let (line, key) = self.limits_brief(bus::now());
                Ok(json!({"line": line, "key": key}))
            }
            "models.get" => {
                self.look_at_guide();
                Ok(self.guide_view())
            }
            "models.brief" => Ok(json!(self.guide_brief())),
            "models.tell" => self.guide_tell(p["about"].as_str().unwrap_or("")).map(Value::from),
            "models.own" => self.set_own_model(p),
            "models.refresh" => {
                self.refresh_guide();
                ok
            }
            "desktop.status" => Ok(self.desktop_report()),
            "desktop.hello" => self.desktop_hello(client, p["pane"].as_str().unwrap_or("")),
            "remote.enable" => {
                self.settings.remote = flag(p, "on");
                self.save_settings();
                if self.settings.remote {
                    self.retry_remote();
                } else {
                    self.stop_remote();
                }
                Ok(self.remote_state())
            }
            "host.info" => {
                let agents: Vec<String> = self
                    .layout
                    .tabs
                    .iter()
                    .filter(|(_, t)| t.agent.is_some())
                    .map(|(id, _)| self.layout.label(id, &self.home))
                    .collect();
                let is_agent =
                    |id: &String| self.layout.tabs.get(id).is_some_and(|t| t.agent.is_some());
                let terminals = self.terms.keys().filter(|id| !is_agent(id)).count();
                let working = self
                    .terms
                    .iter()
                    .filter(|(id, t)| is_agent(id) && t.busy())
                    .count();
                Ok(
                    json!({"version": env!("CARGO_PKG_VERSION"), "agents": agents, "terminals": terminals, "working": working, "stuck": self.stuck}),
                )
            }
            "host.shutdown" | "background.restart_host" => {
                self.stop_at = Some(Instant::now() + Duration::from_millis(300));
                ok
            }
            "background.quit" => {
                self.quit_all = true;
                self.event("quit", json!({}));
                self.stop_at = Some(Instant::now() + Duration::from_millis(300));
                ok
            }
            "ping" => ok,
            "background.status" => Ok(self.background_status()),
            _ => Err(format!("Unknown method {method}")),
        }
    }
}

impl Core {
    /// Both background processes, as the settings and the command line show them.
    fn background_status(&self) -> Value {
        let agents = self
            .terms
            .keys()
            .filter(|id| self.layout.tabs.get(*id).is_some_and(|t| t.agent.is_some()))
            .count();
        let keeper = crate::keeper::status().unwrap_or_else(|e| json!({"error": e}));
        json!({
            "host": {
                "version": env!("CARGO_PKG_VERSION"),
                "pid": std::process::id(),
                "since": self.since,
                "terminals": self.terms.len(),
                "agents": agents,
                "stays": self.needed(),
            },
            "keeper": keeper,
            "error": self.keeper_error,
        })
    }
}
