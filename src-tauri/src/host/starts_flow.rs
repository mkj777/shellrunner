//! Agents that were handed out, from their start to their first turn, with no process.

use serde_json::json;

use super::checks::Agent;
use super::codex_flow::{Stage, TAB};
use super::starts::{START, STARTING};
use super::tasks::{Task, NEEDS_YOU, WORKING};
use super::*;
use crate::bus::PaneState;

const TRUST: &str =
    "\x1b[2J\x1b[H Trust this folder?\r\n ❯ No, exit\r\n   Yes, I trust this folder";

/// An agent of a task that was started a moment ago.
fn started(kind: &'static str) -> Stage {
    let mut s = Stage::new(&[".claude", ".claude2", ".codex"]);
    s.app = kind;
    s.core.tasks.list.push(Task {
        id: "T1".into(),
        title: "Menu".into(),
        state: WORKING.into(),
        agent: Some(TAB.into()),
        ..Task::default()
    });
    let pane = PaneState {
        pane: TAB.into(),
        kind: Some(kind.to_string()).filter(|k| k != "claude"),
        cwd: Some(s.cwd()),
        starter: Some("lead".into()),
        ..PaneState::default()
    };
    s.core.type_start(TAB, pane, "the line").unwrap();
    s
}

impl Stage {
    fn after(&mut self, seconds: f64) {
        let since = self.pane().launched.unwrap_or_else(bus::now);
        self.core.watch_agents(since + seconds);
    }

    fn hook(&mut self, status: &str) {
        let state = PaneState {
            status: status.into(),
            at: bus::now(),
            ..self.pane()
        };
        self.core.bus.save_pane(&state).unwrap();
        self.core.watch_agents(bus::now());
    }

    fn task(&self) -> &Task {
        &self.core.tasks.list[0]
    }

    fn waits(&self) -> bool {
        self.core.snapshot()["tabs"][TAB]["waiting"] == true
    }

    fn listed(&self) -> serde_json::Value {
        crate::agent_cli::describe(&self.core.settings, &self.core.bus.names(), &self.pane())
    }
}

#[test]
fn a_start_is_known_at_once_and_a_slow_one_gives_no_notice() {
    let mut s = started("claude");
    s.after(0.0);
    let listed = s.listed();
    assert_eq!(listed["status"], STARTING);
    assert_eq!(listed["project"], "shop");
    assert_eq!(listed["account"], "Claude 1");
    assert_eq!(
        s.core.layout.tabs[TAB].agent.as_ref().unwrap().kind,
        "claude"
    );
    s.after(40.0);
    assert!(!s.waits() && s.pane().hangs.is_none());
    s.hook("idle");
    assert!(s.pane().launched.is_none() && !s.waits());
    s.after(300.0);
    assert!(!s.waits() && s.pane().hangs.is_none());
    assert_eq!(s.task().state, WORKING);
}

#[test]
fn a_task_works_in_a_repository_in_another_folder_or_in_none() {
    let s = Stage::new(&[".claude"]);
    let (folder, project, versioned) = s.core.find_place(&s.cwd()).unwrap();
    assert_eq!((folder, versioned), (s.cwd(), false));
    assert!(project.ends_with("/shop"), "{project}");
    assert_eq!(
        s.core.find_place(" ").unwrap(),
        (String::new(), String::new(), false)
    );
    assert!(s.core.find_place("no-such-project").is_err());
}

#[test]
fn a_hanging_start_waits_for_the_user_until_the_agent_begins() {
    let mut s = started("claude");
    s.core.output(TAB, TRUST.as_bytes());
    s.after(46.0);
    assert!(s.waits());
    assert_eq!(s.task().state, NEEDS_YOU);
    let asked = s.task().question.clone().unwrap();
    assert_eq!(asked.kind, START);
    assert!(
        asked.text.contains("whether you trust the folder"),
        "{}",
        asked.text
    );
    let listed = s.listed();
    assert_eq!(listed["status"], "asking");
    assert_eq!(listed["waiting_for"], json!(asked.text));

    s.core.seen(TAB);
    assert!(s.waits(), "looking at it answers nothing");
    s.core.output(TAB, b"\x1b[2J\x1b[Hloading");
    s.after(48.0);
    assert_eq!(s.task().question.as_ref().unwrap().text, asked.text);
    assert_eq!(
        *s.term().written.borrow(),
        "the line",
        "nothing is answered"
    );

    s.hook("idle");
    assert!(!s.waits());
    assert_eq!(s.task().state, WORKING);
    assert!(s.task().question.is_none() && s.pane().hangs.is_none());
}

#[test]
fn an_agent_has_begun_with_its_first_hook_before_the_host_noted_it() {
    let s = started("claude");
    assert!(s.core.is_starting(TAB));
    let begun = PaneState {
        status: "idle".into(),
        ..s.pane()
    };
    s.core.bus.save_pane(&begun).unwrap();
    assert!(begun.launched.is_some() && !s.core.is_starting(TAB));
}

#[test]
fn a_task_that_was_read_at_the_start_wakes_nobody_again() {
    let mut s = started("claude");
    let event = json!({"type": "message", "from": "lead", "text": "Paint it blue."});
    s.core.deliver_or_hold(TAB, event);
    s.hook("idle");
    s.core.deliver_held();
    assert!(s.core.is_resting(TAB), "it may be closed at once");
}

#[test]
fn a_question_codex_reports_counts_soon_and_goes_with_its_first_turn() {
    let mut s = started("codex");
    s.report("blocked:kind=permission:id=startup/trust");
    assert_eq!(s.pane().status, STARTING, "its process is not found yet");
    s.put(Some("codex"), "idle");
    s.report("blocked:kind=permission:id=startup/trust");
    assert_eq!(s.pane().status, "asking");
    assert_eq!(s.task().state, WORKING);
    s.after(10.0);
    assert_eq!(s.task().state, NEEDS_YOU);
    s.report("clear");
    s.report("idle");
    assert_eq!(s.task().state, NEEDS_YOU, "it has not begun yet");
    s.report("working");
    assert_eq!(s.task().state, WORKING);
    assert!(s.pane().launched.is_none() && !s.waits());
}

#[test]
fn an_antigravity_that_rests_without_its_task_hangs_too() {
    let mut s = started("antigravity");
    s.put(Some("antigravity"), "idle");
    s.report("idle");
    s.after(20.0);
    assert!(!s.waits());
    s.after(46.0);
    assert!(s.waits());
    let why = s.pane().hangs.unwrap();
    assert!(why.starts_with("Antigravity has not begun"), "{why}");
}

#[test]
fn a_program_that_ends_before_it_begins_can_still_be_moved_or_closed() {
    let mut s = started("codex");
    s.put(Some("codex"), "idle");
    s.report("blocked:kind=permission:id=startup/trust");
    s.put(Some("codex"), "ended");
    s.after(9.0);
    s.after(20.0);
    assert_eq!(s.pane().status, STARTING);
    assert!(s.core.layout.tabs[TAB].agent.is_some());
    let why = s.task().question.clone().unwrap().text;
    assert_eq!(why, "Codex ended before it began with its task.");
    assert!(s.core.is_starting(TAB));
}

#[test]
fn the_list_and_its_sentences_name_the_account_a_task_runs_on() {
    let mut s = started("claude");
    s.core.layout.tabs.get_mut(TAB).unwrap().account = ".claude2".into();
    let name = s.core.settings.name_of(".claude2");
    let listed = s.core.list_tasks(&json!({})).unwrap();
    assert_eq!(listed["tasks"][0]["account"], json!(name));
    s.core.tasks.list[0].agent = None;
    s.core.tasks.list[0].account = ".codex".into();
    let listed = s.core.list_tasks(&json!({})).unwrap();
    assert_eq!(
        listed["tasks"][0]["account"],
        json!(s.core.settings.name_of(".codex"))
    );
}

#[test]
fn an_account_that_was_picked_is_not_asked_for_by_name() {
    let s = started("claude");
    let mut task = Task {
        account: ".claude2".into(),
        picked: true,
        ..Task::default()
    };
    assert_eq!(s.core.start_params(&task).0["account"], "");
    task.picked = false;
    assert_eq!(s.core.start_params(&task).0["account"], ".claude2");
}

#[test]
fn an_agent_that_is_woken_is_not_gone_because_its_last_process_ended() {
    let mut s = started("claude");
    let pane = PaneState {
        status: "ended".into(),
        ..s.pane()
    };
    s.core.bus.save_pane(&pane).unwrap();
    let term = s.core.terms.get_mut(TAB).unwrap();
    (term.starting, term.started) = (false, bus::now());
    assert_eq!(s.core.checks_agent(TAB), Agent::Busy);
    s.core.terms.get_mut(TAB).unwrap().started -= 600.0;
    assert_eq!(s.core.checks_agent(TAB), Agent::Gone);
}

#[test]
fn messages_that_wait_are_taken_before_an_agent_starts_anew() {
    let mut s = started("codex");
    let event = json!({"type": "message", "from": "lead", "text": "Red.", "kind": "codex"});
    s.core.held_events.push((TAB.into(), event, bus::now()));
    let term = s.core.terms.get_mut(TAB).unwrap();
    term.input.queue("Blue.", false, bus::now());
    let missed = s.core.take_undelivered(TAB);
    assert_eq!(missed.len(), 2, "{missed:?}");
    assert_eq!(missed[0], "Blue.");
    assert!(missed[1].contains("Red."), "{missed:?}");
    assert!(s.core.held_events.is_empty());
}
