//! How a chat starts and what it runs with. A choice the user makes in a chat is typed into the
//! session where its program takes it; otherwise the session is resumed with it once it rests.

use serde_json::{json, Value};

use super::agents::{account_of_kind, chosen_flags};
use super::others::{valid_effort, valid_model};
use super::starts::STARTING;
use super::Core;
use crate::bus::{self, PaneState};
use crate::model::Agent;
use crate::runs::{self, Mode, Runs};

/// Seconds a change of the permission mode is tried before the chat says that it did not work.
const MODE_WITHIN: f64 = 20.0;
/// Seconds between two presses of Shift+Tab, in which the footer shows the next mode.
const PRESS_EVERY: f64 = 0.6;

/// A permission mode a running Claude is being switched to.
pub(super) struct ModeWish {
    to: String,
    pressed: f64,
    until: f64,
}

fn word<'a>(p: &'a Value, key: &str) -> Option<&'a str> {
    p[key].as_str().map(str::trim).filter(|v| !v.is_empty())
}

fn checked(kind: &str, p: &Value) -> Result<Runs, String> {
    let (model, effort, mode) = (word(p, "model"), word(p, "effort"), word(p, "mode"));
    if let Some(m) = model.filter(|m| !valid_model(m)) {
        return Err(format!("{m:?} is not a model name"));
    }
    if let Some(e) = effort.filter(|e| !valid_effort(e)) {
        return Err(format!("{e:?} is not an effort"));
    }
    if let Some(m) = mode.filter(|m| !runs::modes(kind).contains(m)) {
        return Err(format!("{m:?} is not a permission mode here"));
    }
    let own = |v: Option<&str>| v.map(str::to_owned);
    Ok(Runs {
        model: own(model),
        effort: own(effort),
        mode: own(mode),
    })
}

fn note(pane: &mut PaneState, kind: &str, wanted: &Runs) {
    if wanted.model.is_some() {
        pane.model = wanted.model.clone();
    }
    if wanted.effort.is_some() {
        pane.effort = wanted.effort.clone();
    }
    if kind != "claude" && (wanted.model.is_some() || wanted.effort.is_some()) {
        pane.chosen_for = Some(kind.into());
    }
    if let Some(id) = &wanted.mode {
        pane.mode = Some(Mode {
            kind: kind.into(),
            id: id.clone(),
        });
    }
}

impl Core {
    pub(super) fn chat_kind(&self, tab: &str) -> Option<String> {
        let agent = self.layout.tabs.get(tab)?.agent.as_ref()?;
        Some(agent.kind.clone())
    }

    /// A folder for what belongs to no project: that of all such chats, or one of its own in it.
    pub(super) fn loose_folder(own: Option<&str>) -> Result<String, String> {
        let mut dir = crate::paths::state_dir().join("chats");
        dir.extend(own);
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("The folder for chats could not be made: {e}"))?;
        Ok(dir.to_string_lossy().into_owned())
    }

    /// Opens a chat: a session of the user in a workspace of its own, with their first message if
    /// they wrote one.
    pub(super) fn chat_start(&mut self, p: &Value) -> Result<Value, String> {
        if !self.settings.chat_view {
            return Err("Chats are started in the chat view".into());
        }
        let main = self.companions.main().filter(|_| p["main"] == true);
        if p["main"] == true && main.is_none() {
            return Err("There is no main companion yet".into());
        }
        if let Some(tab) = main.and_then(|c| c.tab.clone()) {
            return Ok(json!({"tab": tab, "companion": main.map(|c| &c.id)}));
        }
        let main = main.map(|c| c.id.clone());
        let account = word(p, "account").map_or_else(|| self.default_account(), str::to_owned);
        if !self.visible_accounts().any(|a| a.id == account) {
            return Err("There is no such account".into());
        }
        let kind = bus::kind_of(&account);
        let wanted = checked(kind, p)?;
        self.may_run(&account, &wanted)?;
        let folder = match word(p, "folder") {
            Some(f) if std::path::Path::new(f).is_dir() => f.to_string(),
            Some(f) => return Err(format!("There is no folder {f:?}")),
            None if main.is_some() => Self::loose_folder(Some("main"))?,
            None => Self::loose_folder(None)?,
        };
        let made = self.create_workspace(&json!({
            "account": if kind == "claude" { account.clone() } else { self.default_account() },
            "cwd": folder,
        }))?;
        let tab = made["tab"].as_str().unwrap_or("").to_string();
        let mut pane = self.bus.pane(&tab).unwrap_or_default();
        pane.pane = tab.clone();
        note(&mut pane, kind, &wanted);
        if let Err(e) = self.begin_chat(&tab, &account, pane, &folder) {
            self.drop_tab(&tab);
            self.save();
            return Err(e);
        }
        if let Some(id) = &main {
            self.companions.sit(id, &tab, bus::now());
            self.save_companions();
        }
        self.keep_companions();
        if let Some(text) = word(p, "text") {
            self.hold_message(&tab, text);
        }
        self.save();
        let id = self.companions.of_tab(&tab).map(|c| c.id.clone());
        Ok(json!({"tab": tab, "workspace": made["workspace"], "companion": id}))
    }

    /// Claude Code takes full access only after the user accepted it in Claude Code itself.
    fn may_run(&self, account: &str, wanted: &Runs) -> Result<(), String> {
        let full = wanted.mode.as_deref() == Some("full") && bus::kind_of(account) == "claude";
        if !full || runs::takes_full(self.config_dir(account).as_deref()) {
            return Ok(());
        }
        Err(format!(
            "Claude Code wants you to accept full access yourself once. Run this in a terminal of {} and choose yes there: claude --permission-mode bypassPermissions",
            self.settings.name_of(account)
        ))
    }

    /// Types the line that begins a session without a task, as the user would.
    fn begin_chat(
        &mut self,
        tab: &str,
        account: &str,
        mut pane: PaneState,
        folder: &str,
    ) -> Result<(), String> {
        let kind = bus::kind_of(account);
        let claude = kind == "claude";
        let now = bus::now();
        pane.kind = (!claude).then(|| kind.to_string());
        pane.status = STARTING.into();
        pane.launched = claude.then_some(now);
        pane.hangs = None;
        pane.asks = None;
        pane.session_id = None;
        pane.transcript = None;
        pane.cwd = Some(folder.to_string());
        pane.since = Some(now);
        pane.at = now;
        let (var, value, argv) = if claude {
            self.trust_folder(account, folder);
            let mut argv = vec!["claude".to_string()];
            argv.extend(chosen_flags(&pane));
            ("CLAUDE_CONFIG_DIR", self.config_dir(account), argv)
        } else {
            let options = self.start_args(tab, kind, account, &pane, folder)?;
            let (var, value, mut argv) = self.program(kind, account);
            argv.extend(options);
            (var, value, argv)
        };
        pane.account = value.clone().filter(|_| kind != "antigravity");
        self.bus.save_pane(&pane).map_err(|e| e.to_string())?;
        if let Some(t) = self.layout.tabs.get_mut(tab) {
            t.account = account.to_string();
            t.agent = Some(Agent {
                kind: kind.into(),
                config_dir: pane.account.clone(),
                cwd: pane.cwd.clone(),
                ..Agent::default()
            });
        }
        let windows = cfg!(windows);
        let line = crate::term::command_line(windows, None, var, value.as_deref(), &argv);
        let term = self
            .terms
            .get_mut(tab)
            .ok_or("The terminal did not start")?;
        term.write(&line);
        term.enters.push(now + 0.2);
        term.starting = true;
        term.hangs = false;
        self.changed();
        Ok(())
    }

    /// Gives a chat a new, empty session in its place. The conversation so far stays on disk.
    pub(super) fn chat_fresh(&mut self, p: &Value) -> Result<Value, String> {
        let id = word(p, "id").ok_or("id is missing")?;
        let chat = self.companions.list.iter().find(|c| c.id == id);
        let tab = chat
            .and_then(|c| c.tab.clone())
            .ok_or("There is no such chat")?;
        let agent = self.layout.tabs.get(&tab).and_then(|t| t.agent.clone());
        let agent = agent.ok_or("No agent runs in this chat")?;
        let account = account_of_kind(Some(&agent.kind), agent.config_dir.as_deref());
        let was = self.bus.pane(&tab).unwrap_or_default();
        let folder = agent
            .cwd
            .unwrap_or_else(|| self.layout.tabs[&tab].cwd.clone());
        let pane = PaneState {
            pane: tab.clone(),
            model: was.model,
            effort: was.effort,
            chosen_for: was.chosen_for,
            mode: was.mode,
            ..PaneState::default()
        };
        self.outbox.remove(&tab);
        self.keep_conversation(&tab);
        self.asleep.remove(&tab);
        self.empty_for(&tab, &account, &folder);
        self.begin_chat(&tab, &account, pane, &folder)?;
        self.save();
        Ok(Value::Null)
    }

    /// Changes the model, effort, permission mode or account of a chat.
    pub(super) fn chat_set(&mut self, p: &Value) -> Result<Value, String> {
        let tab = word(p, "tab").ok_or("tab is missing")?.to_string();
        let kind = self.chat_kind(&tab).ok_or("No agent runs in this chat")?;
        let now_on = self.layout.tabs[&tab].account.clone();
        if let Some(to) = word(p, "account").filter(|a| *a != now_on) {
            let to_kind = bus::kind_of(to).to_string();
            let wanted = checked(&to_kind, p)?;
            self.may_run(to, &wanted)?;
            let name = self.settings.name_of(to);
            let told = self.switch_chat(&tab, &name)?;
            if let Some(mut pane) = self.bus.pane(&tab).filter(|_| wanted != Runs::default()) {
                note(&mut pane, &to_kind, &wanted);
                let _ = self.bus.save_pane(&pane);
            }
            return Ok(json!({"note": told}));
        }
        let wanted = checked(&kind, p)?;
        let agent = self.layout.tabs[&tab].agent.as_ref();
        let on = account_of_kind(Some(&kind), agent.and_then(|a| a.config_dir.as_deref()));
        self.may_run(&on, &wanted)?;
        let mut pane = self.bus.pane(&tab).unwrap_or_default();
        pane.pane = tab.clone();
        let before = pane.mode.clone();
        note(&mut pane, &kind, &wanted);
        let mut commands = Vec::new();
        if kind == "claude" {
            pane.moved = None;
            let typed = [("/model", &wanted.model), ("/effort", &wanted.effort)];
            commands.extend(
                typed
                    .iter()
                    .filter_map(|(c, v)| Some(format!("{c} {}", v.as_ref()?))),
            );
        }
        let idle = pane.status == "idle" && !self.comes_up(&tab);
        let Some(term) = self.terms.get_mut(&tab) else {
            let _ = self.bus.save_pane(&pane);
            self.state_dirty = true;
            return Ok(Value::Null);
        };
        pane.chosen_waits = !commands.is_empty() && !idle;
        let _ = self.bus.save_pane(&pane);
        if idle {
            let now = bus::now();
            for (i, c) in commands.into_iter().enumerate() {
                term.typed.push((now + 2.0 * i as f64, c));
            }
        } else {
            term.later.extend(commands);
        }
        if kind != "claude" {
            self.restarts.insert(tab);
        } else if let Some(to) = wanted.mode {
            let cycles = to != "full" || before.is_some_and(|m| m.id == "full");
            if cycles && !self.restarts.contains(&tab) {
                let now = bus::now();
                let wish = ModeWish {
                    to,
                    pressed: 0.0,
                    until: now + MODE_WITHIN,
                };
                self.mode_wishes.insert(tab, wish);
            } else {
                self.restarts.insert(tab);
            }
        }
        Ok(Value::Null)
    }

    /// Presses Shift+Tab until Claude shows the mode the user chose.
    pub(super) fn follow_modes(&mut self) {
        let now = bus::now();
        let tabs: Vec<String> = self.mode_wishes.keys().cloned().collect();
        for tab in tabs {
            let Some(term) = self.terms.get_mut(&tab) else {
                self.mode_wishes.remove(&tab);
                continue;
            };
            let Some(wish) = self.mode_wishes.get_mut(&tab) else {
                continue;
            };
            let shown = runs::shown_mode(&term.screen.rows_text());
            if shown == Some(wish.to.as_str()) {
                self.mode_wishes.remove(&tab);
                self.state_dirty = true;
            } else if now > wish.until {
                self.mode_wishes.remove(&tab);
                self.forget_mode(&tab, shown);
            } else if now - wish.pressed >= PRESS_EVERY
                && term.screen.input_empty().is_some()
                && crate::chat::question(&term.screen.rows_text()).is_none()
            {
                wish.pressed = now;
                term.write("\x1b[Z");
            }
        }
    }

    /// A mode Claude does not offer is not kept for its next start either.
    fn forget_mode(&mut self, tab: &str, shown: Option<&str>) {
        let Some(mut pane) = self.bus.pane(tab) else {
            return;
        };
        pane.mode = shown.map(|id| Mode {
            kind: "claude".into(),
            id: id.into(),
        });
        let _ = self.bus.save_pane(&pane);
        self.tell_chat(tab, "This session does not offer that permission mode.");
    }

    /// Resumes chats that were given something their program only takes at its start, once they rest.
    pub(super) fn restart_chats(&mut self) {
        let due: Vec<String> = self
            .restarts
            .iter()
            .filter(|tab| !self.terms.contains_key(*tab) || self.is_resting(tab))
            .cloned()
            .collect();
        for tab in due {
            self.restarts.remove(&tab);
            if !self.terms.contains_key(&tab) || self.holds_call(&tab) {
                continue;
            }
            if self.can_come_back(&tab) {
                self.put_to_sleep_now(&tab);
                self.wake_sleeper(&tab);
                continue;
            }
            let agent = self.layout.tabs.get(&tab).and_then(|t| t.agent.clone());
            let Some(agent) = agent.filter(|a| a.transcript.is_none()) else {
                self.tell_chat(&tab, "This takes effect when the session is started again.");
                continue;
            };
            let account = account_of_kind(Some(&agent.kind), agent.config_dir.as_deref());
            let pane = self.bus.pane(&tab).unwrap_or_default();
            let folder = agent
                .cwd
                .unwrap_or_else(|| self.layout.tabs[&tab].cwd.clone());
            self.fresh_term(&tab);
            if let Err(e) = self.begin_chat(&tab, &account, pane, &folder) {
                self.tell_chat(&tab, &e);
            }
        }
    }

    /// Tells the windows something about a chat that the user asked for.
    pub(super) fn tell_chat(&self, tab: &str, text: &str) {
        let data = json!({"tab": tab, "text": text});
        let frame = json!({"event": "chat.note", "data": data});
        for c in self.clients.values().filter(|c| !c.remote && c.greeted) {
            let _ = c.out.send(crate::proto::Frame::Json(frame.clone()));
        }
    }

    /// What a chat runs with now, or with what it goes on when it was just changed.
    pub(super) fn chat_runs(&self, tab: &str) -> Value {
        let Some(agent) = self.layout.tabs.get(tab).and_then(|t| t.agent.as_ref()) else {
            return Value::Null;
        };
        let pane = self.bus.pane(tab).unwrap_or_default();
        let path = agent.transcript.as_deref().map(std::path::Path::new);
        let seen = path.map(runs::read).unwrap_or_default();
        let own = pane.mode.filter(|m| m.kind == agent.kind).map(|m| m.id);
        let claude = agent.kind == "claude";
        let waits = self.restarts.contains(tab) || self.mode_wishes.contains_key(tab);
        let (model, effort, mode) = if claude {
            let rows = self.terms.get(tab).map(|t| t.screen.rows_text());
            let shown = rows
                .as_deref()
                .and_then(runs::shown_mode)
                .map(str::to_owned);
            let mode = if waits { own } else { shown.or(own) };
            (pane.model.or(seen.model), pane.effort, mode.or(seen.mode))
        } else {
            let chosen = pane.chosen_for.as_deref() == Some(agent.kind.as_str());
            let (model, effort) = (
                pane.model.filter(|_| chosen),
                pane.effort.filter(|_| chosen),
            );
            let (set, its) = match agent.kind.as_str() {
                "antigravity" => crate::antigravity::set_model()
                    .map(|m| runs::split_effort(&m))
                    .map_or((None, None), |(m, e)| (Some(m), e)),
                _ => (None, None),
            };
            let effort = effort.or(seen.effort).or(its.filter(|_| model.is_none()));
            (model.or(seen.model).or(set), effort, own.or(seen.mode))
        };
        json!({
            "provider": agent.kind,
            "model": model,
            "effort": effort,
            "mode": mode,
            "modes": runs::modes(&agent.kind),
            "waits": waits || pane.chosen_waits,
        })
    }
}
