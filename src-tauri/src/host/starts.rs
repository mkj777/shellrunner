//! The start of an agent that somebody handed out: its command line, whether the agent begins, and
//! what the user is told when it does not. shellrunner answers no question of a program itself.

use super::agents::{agent_name, chosen_flags};
use super::others::NEW_TASK;
use super::providers::start_file;
use super::tasks::{Question, NEEDS_YOU, WORKING};
use super::{Core, Term};
use crate::bus::{self, Message, PaneState};
use crate::model::Agent;

/// Seconds a question that the program itself reports stays before it counts.
const ASKS_FOR: f64 = 5.0;
/// The status of an agent that was started and has not begun.
pub(super) const STARTING: &str = "starting";
/// The kind of a task's question that is answered in the agent's terminal.
pub(super) const START: &str = "start";

/// Whether the program has begun with its task. Claude tells it with its first hook. The others are
/// started with the task, so they have begun once they ran a turn; one that reports nothing has
/// once its input shows.
fn has_begun(pane: &PaneState, term: &Term) -> bool {
    if bus::no_hooks(pane.kind.as_deref()) {
        return match term.reports.app() {
            Some(_) => term.reports.has_run(),
            None => pane.status == "idle" && term.screen.input_empty().is_some(),
        };
    }
    !matches!(pane.status.as_str(), "" | STARTING | "ended")
}

/// What keeps the program from beginning, read from its screen; none if that is not known.
fn reason(kind: &str, screen: &str, left: bool) -> Option<String> {
    let name = agent_name(kind);
    let screen = screen.to_lowercase();
    let shows = |words: &[&str]| words.iter().any(|w| screen.contains(w));
    if left {
        return Some(format!("{name} ended before it began with its task."));
    }
    if shows(&[
        "trust this folder",
        "trust the contents of",
        "open restricted",
    ]) {
        return Some(format!(
            "{name} asks in its terminal whether you trust the folder."
        ));
    }
    if shows(&[
        "select login method",
        "sign in with chatgpt",
        "sign in with google",
        "paste code here",
    ]) {
        return Some(format!("{name} asks in its terminal for a login."));
    }
    None
}

impl Core {
    /// Whether the agent in `tab` was handed out and has not begun yet.
    pub(super) fn is_starting(&self, tab: &str) -> bool {
        let pane = self.bus.pane(tab).filter(|p| p.launched.is_some());
        pane.is_some_and(|p| {
            let term = self.terms.get(tab);
            !term.is_some_and(|t| has_begun(&p, t))
        })
    }

    /// Lets a Claude account trust the folder of an agent that starts there.
    pub(super) fn trust_folder(&self, account: &str, folder: &str) {
        if !self.settings.consented || folder.is_empty() {
            return;
        }
        if let Err(e) = crate::install::trust(account, folder) {
            crate::log::note(&format!("could not trust the folder of an agent: {e}"));
        }
    }

    /// The line that starts the agent of `pane` on its task, for a new terminal in `folder`: a
    /// Claude finds the task in its inbox, any other in a file that its first prompt names.
    pub(super) fn start_line(
        &mut self,
        tab: &str,
        account: &str,
        pane: &mut PaneState,
        folder: &str,
        message: &Message,
    ) -> Result<String, String> {
        let kind = bus::kind_of(account);
        let claude = kind == "claude";
        let from = pane.started_by.as_deref().unwrap_or("another agent");
        pane.kind = (!claude).then(|| kind.to_string());
        let (var, value, argv) = if claude {
            let mut argv = vec!["claude".to_string(), format!("{NEW_TASK} {from}.")];
            argv.extend(chosen_flags(pane));
            let _ = self.bus.save_pane(pane);
            argv.extend(self.light_args(tab)?);
            self.trust_folder(account, folder);
            ("CLAUDE_CONFIG_DIR", self.config_dir(account), argv)
        } else {
            self.first_line(tab, kind, account, pane, folder, message)?
        };
        pane.account = value.clone().filter(|_| kind != "antigravity");
        pane.cwd = Some(folder.to_string());
        Ok(crate::term::command_line(
            cfg!(windows),
            None,
            var,
            value.as_deref(),
            &argv,
        ))
    }

    /// Types that line and notes that the agent starts.
    pub(super) fn type_start(
        &mut self,
        tab: &str,
        mut pane: PaneState,
        line: &str,
    ) -> Result<(), String> {
        let now = bus::now();
        pane.status = STARTING.into();
        pane.launched = Some(now);
        pane.hangs = None;
        pane.asks = None;
        pane.session_id = None;
        pane.transcript = None;
        pane.pid = None;
        pane.since = Some(now);
        pane.at = now;
        self.bus.save_pane(&pane).map_err(|e| e.to_string())?;
        if let Some(t) = self.layout.tabs.get_mut(tab) {
            t.agent = Some(Agent {
                kind: pane.kind.clone().unwrap_or_else(|| "claude".into()),
                config_dir: pane.account.clone(),
                cwd: pane.cwd.clone(),
                ..Agent::default()
            });
        }
        let term = self
            .terms
            .get_mut(tab)
            .ok_or("The terminal did not start")?;
        term.write(line);
        term.enters.push(now + 0.2);
        term.starting = true;
        term.hangs = false;
        self.changed();
        Ok(())
    }

    /// Follows an agent that was handed out until it begins. One that shows no sign for too long
    /// waits for the user, who answers in its terminal; the notice goes once it begins.
    pub(super) fn watch_start(&mut self, tab: &str, pane: &mut PaneState, now: f64) {
        let Some(since) = pane.launched else { return };
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        if has_begun(pane, term) {
            term.hangs = false;
            if pane.hangs.is_some() {
                term.waiting = false;
            }
            pane.launched = None;
            pane.hangs = None;
            let _ = self.bus.save_pane(pane);
            self.state_dirty = true;
            return self.start_goes_on(tab);
        }
        if term.handover.is_some() {
            return;
        }
        let no_hooks = bus::no_hooks(pane.kind.as_deref());
        let ended = pane.status == "ended";
        if ended {
            // Its program is gone, but the agent stays one that can be moved or closed.
            pane.status = STARTING.into();
            pane.asks = None;
            pane.at = now;
            term.reports = Default::default();
            let _ = self.bus.save_pane(pane);
        }
        let asks = no_hooks
            && pane.status == "asking"
            && now - pane.since.unwrap_or(now).max(since) >= ASKS_FOR;
        if pane.hangs.is_none() && !asks && !ended && now - since < crate::paths::start_secs() {
            return;
        }
        // The shell shows its prompt once before the start and again when the program has ended.
        let left = ended || pane.status == STARTING && term.prompts > 1;
        let kind = pane.kind.as_deref().unwrap_or("claude");
        let known = reason(kind, &term.screen.screen_text(), left);
        term.hangs = true;
        let why = known.or_else(|| pane.hangs.clone()).unwrap_or_else(|| {
            format!(
                "{} has not begun with its task. Its terminal shows what it waits for.",
                agent_name(kind)
            )
        });
        if pane.hangs.as_ref() == Some(&why) {
            return;
        }
        let first = pane.hangs.replace(why.clone()).is_none();
        let _ = self.bus.save_pane(pane);
        self.state_dirty = true;
        self.start_waits(tab, &why);
        if first {
            self.mark(tab, None, &why);
        }
    }

    /// The task of an agent that does not begin needs the user, with the reason.
    fn start_waits(&mut self, tab: &str, why: &str) {
        let id = self.task_of(tab).map(|t| t.id.clone());
        let Some(t) = id.and_then(|id| self.task_mut(&id)) else {
            return;
        };
        t.state = NEEDS_YOU.into();
        t.question = Some(Question {
            text: why.into(),
            kind: START.into(),
            ..Question::default()
        });
        t.changed = bus::now();
        self.save_tasks();
    }

    fn start_goes_on(&mut self, tab: &str) {
        let id = self.task_of(tab).map(|t| t.id.clone());
        let Some(t) = id.and_then(|id| self.task_mut(&id)) else {
            return;
        };
        if t.question.as_ref().is_some_and(|q| q.kind == START) {
            t.state = WORKING.into();
            t.question = None;
            t.changed = bus::now();
            self.save_tasks();
        }
    }

    /// Starts an agent that has not begun anew, on `to`: with the same task in the same folder, in
    /// a fresh shell of its terminal.
    pub(super) fn start_anew(&mut self, tab: &str, to: &str) -> Result<(), String> {
        let mut pane = self.bus.pane(tab).ok_or("This agent is not known yet.")?;
        let cwd = self.layout.tabs.get(tab).map(|t| t.cwd.clone());
        let folder = pane.cwd.clone().or(cwd).unwrap_or_default();
        let was_claude = !bus::no_hooks(pane.kind.as_deref());
        let claude = bus::kind_of(to) == "claude";
        let mut waiting = Vec::new();
        let mut text = if !was_claude {
            std::fs::read_to_string(start_file(tab, "md"))
                .map_err(|_| "Its task cannot be read any more.")?
        } else if !claude {
            waiting = self.bus.take_messages(tab);
            let texts: Vec<&str> = waiting.iter().map(|m| m.text.as_str()).collect();
            texts.join("\n\n")
        } else {
            String::new()
        };
        let missed = match was_claude {
            true => Vec::new(),
            false => self.take_undelivered(tab),
        };
        for line in &missed {
            text.push_str(&format!("\n\nNot delivered before: «{line}»"));
        }
        let message = Message {
            from: pane.starter.clone().unwrap_or_default(),
            from_account: String::new(),
            from_folder: String::new(),
            text,
            at: bus::now(),
            workspace: pane.started_by.clone(),
            computer: None,
        };
        let made = match claude && !was_claude {
            true => self.lighten(tab, to, &mut pane),
            false => Ok(()),
        }
        .and_then(|()| self.start_line(tab, to, &mut pane, &folder, &message));
        let line = match made {
            Ok(line) => line,
            Err(e) => {
                for m in &waiting {
                    let _ = self.bus.send(tab, m);
                }
                if let Some(term) = self.terms.get_mut(tab) {
                    for line in &missed {
                        term.input.queue(line, false, bus::now());
                    }
                }
                return Err(e);
            }
        };
        if claude && !was_claude {
            self.bus.send(tab, &message).map_err(|e| e.to_string())?;
        }
        if let Some(t) = self.layout.tabs.get_mut(tab) {
            t.account = to.to_string();
            t.agent = None;
        }
        self.fresh_term(tab);
        self.start_goes_on(tab);
        self.type_start(tab, pane, &line)?;
        self.save();
        Ok(())
    }

    /// Ends the agent in `tab` for good and gives its terminal a new shell, for another agent that
    /// starts there with nothing of the earlier one.
    pub(super) fn empty_for(&mut self, tab: &str, account: &str, folder: &str) {
        self.close_asked.remove(tab);
        self.switch_asked.remove(tab);
        self.drop_calls(tab);
        self.stop_waiting(tab);
        super::providers::forget(tab);
        let _ = self.bus.set_inbox_socket(tab, None);
        if let Some(t) = self.layout.tabs.get_mut(tab) {
            t.account = account.to_string();
            t.cwd = folder.to_string();
            t.agent = None;
            t.session = Default::default();
        }
        self.fresh_term(tab);
    }

    /// Takes the messages that were still to be typed into `tab`, also those held until it is up.
    pub(super) fn take_undelivered(&mut self, tab: &str) -> Vec<String> {
        let (held, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.held_events)
            .into_iter()
            .partition(|(to, ..)| to == tab);
        self.held_events = rest;
        for (_, ev, _) in held {
            self.message(tab, &ev);
        }
        let term = self.terms.get_mut(tab);
        term.map(|t| t.input.undelivered()).unwrap_or_default()
    }

    /// Ends what runs in a terminal and gives it a new shell; who shows it keeps showing it.
    pub(super) fn fresh_term(&mut self, tab: &str) {
        let showing: Vec<u64> = self
            .clients
            .iter()
            .filter(|(_, c)| c.attached.contains(tab))
            .map(|(id, _)| *id)
            .collect();
        self.forget_term(tab);
        for id in showing {
            if let Some(c) = self.clients.get_mut(&id) {
                c.attached.insert(tab.to_string());
            }
        }
        self.open_term(tab, false);
        self.show_anew(tab);
        self.sync_live();
    }
}

#[cfg(test)]
mod tests {
    use super::reason;

    #[test]
    fn the_screen_tells_what_a_start_waits_for() {
        let said = |kind, screen| reason(kind, screen, false);
        for (kind, screen) in [
            (
                "claude",
                " Trust this folder?\n ❯ No, exit\n   Yes, I trust this folder",
            ),
            ("codex", "  Trust this folder? Codex can read, edit"),
            ("codex", "› 1. Open restricted"),
            ("antigravity", "Do you trust the contents of this project?"),
        ] {
            let why = said(kind, screen).unwrap();
            assert!(why.contains("whether you trust the folder"), "{why}");
        }
        assert!(said("codex", "Sign in with ChatGPT")
            .unwrap()
            .contains("Codex asks in its terminal for a login"));
        assert_eq!(said("claude", "Choose the text style"), None);
        assert_eq!(said("claude", "~/worktrees/fix-login $ claude"), None);
        let ended = reason("claude", "Trust this folder?", true).unwrap();
        assert!(ended.contains("ended before it began"), "{ended}");
    }
}
