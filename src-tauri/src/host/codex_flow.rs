//! Codex in a terminal from its first report to the takeover, with made-up folders and no process.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use serde_json::{json, Value};

use super::*;
use crate::bus::PaneState;
use crate::limits::{Usage, Window};

pub(super) const SESSION: &str = "01a29dc2-8b3b-7572-a6e9-12fc17e9951b";
pub(super) const TAB: &str = "p-test";

pub(super) struct Stage {
    pub(super) core: Core,
    messages: Receiver<Msg>,
    pub(super) root: PathBuf,
    /// Who reports.
    pub(super) app: &'static str,
    _runtime: tokio::runtime::Runtime,
}

impl Drop for Stage {
    fn drop(&mut self) {
        crate::paths::TEST_ROOT.set(None);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn account(home: &Path, id: &str) -> Account {
    let dir = home.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    let kind = bus::kind_of(id);
    let file = if kind == "codex" {
        "auth.json"
    } else {
        ".claude.json"
    };
    std::fs::write(dir.join(file), "{}").unwrap();
    Account {
        id: id.into(),
        kind,
        config_dir: dir,
        is_default: id == ".claude" || id == ".codex",
        subscription: None,
        owner: None,
    }
}

impl Stage {
    pub(super) fn new(accounts: &[&str]) -> Stage {
        let root = std::env::temp_dir().join(format!("sr-flow-{}", bus::unique()));
        crate::paths::TEST_ROOT.set(Some(root.clone()));
        let home = crate::paths::home().unwrap();
        std::fs::create_dir_all(root.join("shop")).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let (tx, messages) = std::sync::mpsc::channel();
        let accounts: Vec<Account> = accounts.iter().map(|id| account(&home, id)).collect();
        let mut core = Core::new(tx, runtime.handle().clone());
        core.accounts = accounts;
        let tab = Tab {
            cwd: root.join("shop").to_string_lossy().into_owned(),
            ..Tab::default()
        };
        let (_, made) = core.layout.create_workspace(tab, ".claude");
        let tab = core.layout.tabs.remove(&made).unwrap();
        core.layout.tabs.insert(TAB.into(), tab);
        core.terms.insert(TAB.into(), Term::new());
        Stage {
            core,
            messages,
            root,
            app: "codex",
            _runtime: runtime,
        }
    }

    pub(super) fn cwd(&self) -> String {
        self.root.join("shop").to_string_lossy().into_owned()
    }

    pub(super) fn put(&self, kind: Option<&str>, status: &str) {
        let state = PaneState {
            pane: TAB.into(),
            kind: kind.map(Into::into),
            status: status.into(),
            cwd: Some(self.cwd()),
            at: bus::now(),
            ..self.pane()
        };
        self.core.bus.save_pane(&state).unwrap();
    }

    pub(super) fn pane(&self) -> PaneState {
        self.core.bus.pane(TAB).unwrap_or_default()
    }

    pub(super) fn term(&self) -> &Term {
        &self.core.terms[TAB]
    }

    pub(super) fn report(&mut self, fields: &str) {
        let text = format!("\x1b]7501;state={fields}:app={}\x1b\\", self.app);
        self.core.output(TAB, text.as_bytes());
        self.core.watch_agents(bus::now());
    }

    pub(super) fn shows(&mut self, above: &str, input: &str) {
        let rule = "─".repeat(60);
        let text = format!("\x1b[2J\x1b[H{above}\r\n{rule}\r\n› {input}\r\n{rule}\r\n  status");
        self.core.output(TAB, text.as_bytes());
    }

    /// Writes the session file of the Codex account and lets the host look at it.
    fn session(&mut self, account: &str, end: Option<Value>) {
        let day = crate::paths::home()
            .unwrap()
            .join(account)
            .join("sessions/2026/01/02");
        std::fs::create_dir_all(&day).unwrap();
        let said = |role: &str, text: &str| {
            json!({"type": "response_item", "payload": {
                "type": "message", "role": role, "content": [{"type": "input_text", "text": text}],
            }})
        };
        let mut lines = vec![
            json!({"type": "session_meta", "payload": {"id": SESSION, "cwd": self.cwd(), "source": "cli"}}),
            json!({"type": "event_msg", "payload": {"type": "task_started", "started_at": bus::now() as i64}}),
            said("user", "Translate the menu"),
            said("assistant", "The menu is done, the footer is open."),
        ];
        lines.extend(end);
        let text: Vec<String> = lines.iter().map(Value::to_string).collect();
        std::fs::write(
            day.join(format!("rollout-{SESSION}.jsonl")),
            text.join("\n"),
        )
        .unwrap();
        self.look_until(|pane| pane.session_id.is_some());
    }

    /// Lets the host look for the session of the running turn.
    pub(super) fn look_until(&mut self, found: impl Fn(&PaneState) -> bool) {
        for _ in 0..10 {
            self.core.watch_agents(bus::now());
            if found(&self.pane()) {
                return;
            }
            if let Ok(message) = self.messages.recv_timeout(Duration::from_secs(5)) {
                self.core.handle(message);
            }
        }
    }

    pub(super) fn uses(&mut self, account: &str, percent: f64) {
        let usage = Usage {
            five_hour: Some(Window {
                utilization: Some(percent),
                resets_at: None,
            }),
            ..Usage::default()
        };
        self.core.usage.by_account.insert(account.into(), usage);
    }

    /// Lets time pass for the handover and returns what was typed meanwhile.
    pub(super) fn wait(&mut self, seconds: f64) -> String {
        self.term().written.borrow_mut().clear();
        let start = bus::now();
        let tick = (seconds / 600.0).max(0.1);
        for step in 0..=(seconds / tick).round() as u32 {
            let now = start + f64::from(step) * tick;
            self.core.type_queued(TAB, now);
            self.core.step_handover(TAB, now);
        }
        self.term().written.borrow().clone()
    }

    /// Runs a Codex into its full limit.
    pub(super) fn full(&mut self) {
        self.put(Some("codex"), "idle");
        self.report("working");
        self.session(".codex", None);
        assert_eq!(self.pane().session_id.as_deref(), Some(SESSION));
        self.report("error");
        assert_eq!(self.pane().status, "working");
        let error = json!({"codex_error_info": "usage_limit_exceeded"});
        let end =
            json!({"type": "event_msg", "payload": {"type": "task_complete", "error": error}});
        self.session_ends(end);
    }

    fn session_ends(&mut self, end: Value) {
        use std::io::Write;
        let path = self.pane().transcript.unwrap();
        let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
        write!(file, "\n{end}").unwrap();
        self.core.watch_agents(bus::now());
    }
}

#[test]
fn codex_works_asks_and_is_done_like_claude() {
    let mut s = Stage::new(&[".codex"]);
    s.put(Some("codex"), "idle");
    s.report("idle");
    assert!(!s.term().busy() && !s.term().waiting);
    s.core
        .output(TAB, "\x1b]0;\u{280b} starting\x07".as_bytes());
    assert!(!s.term().busy(), "the title alone is no turn");
    s.report("working");
    assert_eq!(s.pane().status, "working");
    assert!(s.term().busy() && !s.term().waiting);
    s.report("blocked:kind=permission");
    assert_eq!(s.pane().status, "asking");
    assert_eq!(s.pane().asks.as_deref(), Some("permission"));
    assert!(s.term().waiting);
    s.core.seen(TAB);
    s.report("working");
    assert_eq!((s.pane().status.as_str(), s.pane().asks), ("working", None));
    assert!(!s.term().waiting);
    s.report("done");
    assert_eq!(s.pane().status, "idle");
    assert!(s.term().waiting && !s.term().busy());
}

#[test]
fn a_question_at_the_start_waits_for_the_user_and_is_no_finished_turn() {
    let mut s = Stage::new(&[".codex"]);
    s.put(Some("codex"), "idle");
    s.report("blocked:kind=permission:id=startup/trust");
    assert_eq!(s.pane().status, "asking");
    assert!(s.term().waiting);
    s.core.seen(TAB);
    s.report("clear:id=startup/trust");
    s.report("idle");
    assert_eq!(s.pane().status, "idle");
    assert!(!s.term().waiting);
}

#[test]
fn printed_reports_do_not_pass_for_an_agent() {
    let mut s = Stage::new(&[".codex"]);
    s.report("working");
    assert_eq!(s.pane().status, "");
    s.put(None, "idle");
    s.report("blocked:kind=permission");
    assert_eq!(s.pane().status, "idle");
    s.put(Some("codex"), "ended");
    s.report("working");
    assert_eq!(s.pane().status, "ended");
}

#[test]
fn a_restarted_host_still_knows_that_codex_works() {
    let mut s = Stage::new(&[".codex"]);
    s.put(Some("codex"), "idle");
    s.report("working");
    let kept = serde_json::to_string(&s.term().reports).unwrap();
    let mut term = Term::new();
    term.reports = serde_json::from_str(&kept).unwrap();
    s.core.terms.insert(TAB.into(), term);
    s.core.watch_agents(bus::now());
    assert!(s.term().busy());
    s.report("done");
    assert!(s.term().waiting && !s.term().busy());
}

#[test]
fn a_full_codex_goes_on_with_a_free_claude() {
    let mut s = Stage::new(&[".claude", ".claude2", ".codex"]);
    s.core
        .settings
        .account_names
        .insert(".codex".into(), "Night shift".into());
    s.uses(".claude", 100.0);
    s.uses(".claude2", 10.0);
    s.full();
    assert_eq!(s.pane().status, "limit");
    assert!(s.core.exhausted.contains_key(".codex"));
    s.shows("", "\x1b[2mAsk Codex to do anything\x1b[0m");
    assert_eq!(s.wait(4.0), "/exit\r");
    s.put(Some("codex"), "ended");
    let typed = s.wait(3.0);
    assert!(typed.contains("claude") && typed.contains(".claude2"));
    assert!(!typed.contains("--resume"));
    for part in [
        "You take over a task from a Codex agent",
        "Night shift reached its usage limit",
        "Translate the menu",
        "the footer is open",
        "rollout-",
        "shop",
    ] {
        assert!(typed.contains(part), "{part} is missing in {typed}");
    }
    assert_eq!(s.core.layout.tabs[TAB].account, ".claude2");
}

#[test]
fn a_full_codex_stays_when_nobody_is_free() {
    let mut s = Stage::new(&[".claude", ".codex"]);
    s.uses(".claude", 100.0);
    s.full();
    assert_eq!(s.pane().status, "limit");
    assert!(s.term().handover.is_none());
    assert_eq!(s.wait(5.0), "");
}

#[test]
fn text_not_sent_to_codex_holds_the_takeover() {
    for (above, input) in [
        ("", "half a sentence"),
        ("• Queued follow-up inputs\r\n  ↳ and the footer", ""),
    ] {
        let mut s = Stage::new(&[".claude", ".codex"]);
        s.shows(above, input);
        s.full();
        assert!(s.term().handover.is_some());
        assert_eq!(s.wait(60.0), "", "{above}{input}");
        s.shows("", "");
        assert!(s.wait(5.0).contains("/exit"));
    }
}

#[test]
fn a_message_to_codex_is_sent_though_its_first_enter_was_a_new_line() {
    let mut s = Stage::new(&[".codex"]);
    s.put(Some("codex"), "idle");
    s.shows("", "");
    let long_ago = bus::now() - 60.0;
    let input = &mut s.core.terms.get_mut(TAB).unwrap().input;
    input.queue("[shellrunner] Hello", false, long_ago);
    assert_eq!(s.wait(1.0), "[shellrunner] Hello");
    s.shows("", "[shellrunner] Hello");
    assert_eq!(s.wait(4.5), "\r\r\r");
    s.shows("", "");
    assert_eq!(s.wait(5.0), "");
}

#[test]
fn a_codex_that_asks_is_not_ended() {
    let mut s = Stage::new(&[".claude", ".codex"]);
    s.put(Some("codex"), "idle");
    s.report("working");
    s.session(".codex", None);
    s.report("blocked:kind=permission");
    let mut event = serde_json::to_value(s.pane()).unwrap();
    event["target"] = json!("");
    s.core.begin_handover(TAB, &event, false);
    s.shows("", "");
    assert_eq!(s.wait(60.0), "");
    s.report("done");
    assert!(s.wait(5.0).contains("/exit"));
}

#[test]
fn a_turn_that_starts_while_codex_is_left_keeps_it_open() {
    let mut s = Stage::new(&[".claude", ".codex"]);
    s.put(Some("codex"), "idle");
    s.report("working");
    s.session(".codex", None);
    s.report("done");
    let mut event = serde_json::to_value(s.pane()).unwrap();
    event["target"] = json!("");
    s.core.begin_handover(TAB, &event, false);
    s.shows("", "");
    s.core
        .output(TAB, b"\x1b]7501;state=working:app=codex\x1b\\");
    assert_eq!(s.wait(10.0), "");
    s.report("done");
    assert!(s.wait(15.0).contains("/exit"));
}

#[test]
fn only_a_codex_that_can_be_resumed_goes_to_sleep() {
    let mut s = Stage::new(&[".codex"]);
    let later = || bus::now() + 5.0 * 3600.0;
    s.put(Some("codex"), "idle");
    s.report("working");
    s.report("done");
    s.core.sleep_idle(later());
    assert!(s.core.asleep.is_empty(), "its session is not known");
    s.report("working");
    s.session(".codex", None);
    s.report("done");
    s.core.sleep_idle(later());
    assert!(s.core.asleep.contains(TAB));
}

#[test]
fn a_session_in_the_default_home_leaves_the_other_account() {
    let mut s = Stage::new(&[".codex"]);
    let mut state = PaneState {
        pane: TAB.into(),
        kind: Some("codex".into()),
        status: "idle".into(),
        account: Some("work".into()),
        cwd: Some(s.cwd()),
        at: bus::now(),
        ..PaneState::default()
    };
    s.core.bus.save_pane(&state).unwrap();
    s.core.watch_agents(bus::now());
    let folder = |s: &Stage| s.core.layout.tabs[TAB].agent.clone().unwrap().config_dir;
    assert_eq!(folder(&s).as_deref(), Some("work"));
    state.account = None;
    state.session_id = Some(SESSION.into());
    state.at = bus::now() + 1.0;
    s.core.bus.save_pane(&state).unwrap();
    s.core.watch_agents(bus::now());
    assert_eq!(folder(&s), None);
}

/// A Claude at its full limit, with only the account `other` free.
pub(super) fn full_claude(other: &str, takes_over: Option<bool>) -> Stage {
    let mut s = Stage::new(&[".claude", ".claude2", other]);
    s.uses(".claude2", 100.0);
    if let Some(on) = takes_over {
        s.core.settings.takes_over.insert(other.into(), on);
    }
    let transcript = s.root.join(format!("{SESSION}.jsonl"));
    let line = |kind: &str, text: &str| json!({"type": kind, "message": {"content": text}});
    let lines = [
        line("user", "Fix the login"),
        line("assistant", "The test is red."),
    ];
    std::fs::write(&transcript, lines.map(|l| l.to_string()).join("\n")).unwrap();
    s.put(None, "limit");
    let state = PaneState {
        session_id: Some(SESSION.into()),
        transcript: Some(transcript.to_string_lossy().into_owned()),
        task: Some("T1".into()),
        ..s.pane()
    };
    s.core.bus.save_pane(&state).unwrap();
    let event = serde_json::to_value(s.pane()).unwrap();
    s.core.begin_handover(TAB, &event, true);
    s
}

#[test]
fn a_full_claude_goes_on_with_codex_where_the_user_allows_it() {
    let mut s = full_claude(".codex", Some(true));
    assert_eq!(s.wait(4.0), "/exit\r");
    s.put(None, "ended");
    let typed = s.wait(3.0);
    for part in [
        "CODEX_HOME",
        "codex '",
        "You take over a task from a Claude Code agent",
        "Fix the login",
        "The test is red.",
        "shop",
    ] {
        assert!(typed.contains(part), "{part} is missing in {typed}");
    }
    let left = s.pane();
    assert_eq!(left.kind.as_deref(), Some("codex"));
    assert_eq!(left.task.as_deref(), Some("T1"));
    assert_eq!(s.core.layout.tabs[TAB].account, ".codex");
}

#[test]
fn a_claude_that_knows_no_exit_is_ended_by_ctrl_c() {
    let mut s = full_claude(".codex", Some(true));
    assert_eq!(s.wait(4.0), "/exit\r");
    assert_eq!(s.wait(22.0), "\x03\x03\x03\x03");
    assert!(s.term().handover.is_none(), "it gives up in the end");

    let mut s = full_claude(".codex", Some(true));
    assert_eq!(s.wait(10.0), "/exit\r\x03\x03");
    s.put(None, "ended");
    assert!(s.wait(3.0).contains("You take over a task"));
}

/// A Claude in the middle of a turn that somebody asked to move to `.claude2`.
fn moving_claude() -> Stage {
    let mut s = Stage::new(&[".claude", ".claude2", ".claude3"]);
    s.put(None, "working");
    let state = PaneState {
        session_id: Some(SESSION.into()),
        ..s.pane()
    };
    s.core.bus.save_pane(&state).unwrap();
    let tab = s.core.layout.tabs.get_mut(TAB).unwrap();
    tab.agent = Some(crate::model::Agent::default());
    let asked = json!({"action": "switch", "account": "Claude 2", "caller": "desktop"});
    let said = s.core.switch_agent(TAB, &asked, false).unwrap();
    assert!(said.to_string().contains("once its turn has ended"));
    s
}

#[test]
fn a_move_waits_for_a_turn_of_hours_and_leaves_no_command_behind() {
    let mut s = moving_claude();
    assert_eq!(s.wait(3.0 * 3600.0), "");
    let typed = &mut s.core.terms.get_mut(TAB).unwrap().typed;
    typed.push((bus::now() + 3.0, "/model haiku".into()));
    s.put(None, "idle");
    assert_eq!(s.wait(4.0), "/exit\r");
    s.put(None, "ended");
    let typed = s.wait(3.0);
    assert!(typed.contains("--resume") && typed.contains(".claude2"));
    assert!(!typed.contains("[shellrunner]"), "{typed}");
}

#[test]
fn a_turn_that_begins_before_the_exit_is_not_cut_off() {
    let mut s = moving_claude();
    s.put(None, "idle");
    assert_eq!(s.wait(1.0), "");
    s.put(None, "working");
    assert_eq!(s.wait(60.0), "");
}

#[test]
fn a_move_is_off_when_its_account_filled_up_meanwhile() {
    let mut s = moving_claude();
    s.uses(".claude2", 100.0);
    let later = &mut s.core.terms.get_mut(TAB).unwrap().later;
    later.push("/model haiku".into());
    s.put(None, "idle");
    assert_eq!(s.wait(10.0), "");
    assert!(s.term().handover.is_none());
    assert_eq!(s.term().later, ["/model haiku"]);
}

#[test]
fn a_move_goes_on_after_an_interrupted_turn() {
    let mut s = moving_claude();
    let transcript = s.root.join("interrupted.jsonl");
    std::fs::write(&transcript, "[Request interrupted by user]").unwrap();
    let state = PaneState {
        transcript: Some(transcript.to_string_lossy().into_owned()),
        at: bus::now() - 10.0,
        ..s.pane()
    };
    s.core.bus.save_pane(&state).unwrap();
    assert_eq!(s.wait(4.0), "/exit\r");
}

#[test]
fn an_account_name_given_by_the_user_comes_before_a_default_one() {
    let mut s = Stage::new(&[".claude", ".claude2", ".claude3"]);
    let names = &mut s.core.settings.account_names;
    names.insert(".claude2".into(), "Team".into());
    names.insert(".claude3".into(), "Claude 2".into());
    let id = |name: &str| s.core.account_named(name).map(|a| a.id.clone());
    assert_eq!(id("claude 2").as_deref(), Some(".claude3"));
    assert_eq!(id("claude2").as_deref(), Some(".claude2"));
}

#[test]
fn a_limit_before_the_move_goes_on_with_the_work() {
    for (full, there) in [(false, ".claude2"), (true, ".claude3")] {
        let mut s = moving_claude();
        s.uses(".claude3", 90.0);
        if full {
            s.uses(".claude2", 100.0);
        }
        s.put(None, "limit");
        let event = serde_json::to_value(s.pane()).unwrap();
        s.core.step_handover(TAB, bus::now());
        s.core.begin_handover(TAB, &event, true);
        assert_eq!(s.wait(4.0), "/exit\r");
        s.put(None, "ended");
        let typed = s.wait(3.0);
        assert!(typed.contains(there), "{typed}");
        assert!(typed.contains("reached its usage limit"), "{typed}");
    }
}

/// A Codex in the middle of a turn that somebody asked to move to `.claude2`.
fn moving_codex() -> Stage {
    let mut s = Stage::new(&[".claude", ".claude2", ".claude3", ".codex"]);
    s.uses(".claude", 100.0);
    s.uses(".claude3", 90.0);
    s.put(Some("codex"), "idle");
    s.report("working");
    s.session(".codex", None);
    let asked = json!({"action": "switch", "account": "Claude 2", "caller": "desktop"});
    s.core.switch_agent(TAB, &asked, false).unwrap();
    s.shows("", "");
    assert_eq!(s.wait(60.0), "");
    s
}

#[test]
fn a_codex_moves_after_an_interrupted_turn() {
    let mut s = moving_codex();
    s.report("idle");
    assert_eq!(s.wait(4.0), "/exit\r");
}

#[test]
fn a_codex_at_its_limit_before_the_move_goes_on_with_the_work() {
    for (filled, there) in [(false, ".claude2"), (true, ".claude3")] {
        let mut s = moving_codex();
        if filled {
            s.uses(".claude2", 100.0);
        }
        s.report("error");
        let error = json!({"codex_error_info": "usage_limit_exceeded"});
        s.session_ends(
            json!({"type": "event_msg", "payload": {"type": "task_complete", "error": error}}),
        );
        assert_eq!(s.pane().status, "limit");
        assert_eq!(s.wait(4.0), "/exit\r");
        s.put(Some("codex"), "ended");
        let typed = s.wait(3.0);
        assert!(typed.contains(there), "{typed}");
        assert!(typed.contains("reached its usage limit"), "{typed}");
    }
}

#[test]
fn a_full_claude_stays_when_codex_may_not_take_over() {
    let mut s = full_claude(".codex", Some(false));
    assert!(s.term().handover.is_none());
    assert_eq!(s.wait(5.0), "");
}

#[test]
fn a_free_claude_comes_before_codex() {
    let mut s = Stage::new(&[".claude", ".claude2", ".codex"]);
    s.core.settings.takes_over.insert(".codex".into(), true);
    s.uses(".claude2", 95.0);
    s.uses(".codex", 0.0);
    let now = bus::now();
    let next = |s: &Stage, from: &str| s.core.pick(from, now, true);
    assert_eq!(next(&s, ".claude").as_deref(), Some(".claude2"));
    assert_eq!(next(&s, ".codex").as_deref(), Some(".claude"));
    s.uses(".claude2", 100.0);
    assert_eq!(next(&s, ".claude").as_deref(), Some(".codex"));
}
