//! Agents of all three programs from a full limit over its reset to the next turn, in made-up time
//! and with no process.

use serde_json::json;

use super::super::antigravity_flow;
use super::super::codex_flow::{Stage, SESSION, TAB};
use super::super::rework::Who;
use super::*;
use crate::limits::{Usage, Window};

const HOUR: f64 = 3600.0;
const ALL: [&str; 3] = [".claude", ".codex", crate::antigravity::ID];

/// Fills the 5-hour or the weekly limit of an account until `reset`.
fn fill(s: &mut Stage, account: &str, week: bool, reset: f64) {
    let window = |used| Window {
        utilization: Some(used),
        resets_at: Some(crate::codex::iso(reset as i64)),
    };
    let usage = Usage {
        five_hour: (!week).then(|| window(100.0)),
        seven_day: week.then(|| window(100.0)),
        ..Usage::default()
    };
    s.core.usage.by_account.insert(account.into(), usage);
}

fn note(s: &Stage, line: &serde_json::Value) {
    use std::io::Write;
    let file = s.root.join(format!("{SESSION}.jsonl"));
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .unwrap();
    writeln!(file, "{line}").unwrap();
}

fn said(text: &str) -> serde_json::Value {
    json!({"type": "system", "subtype": "informational", "content": text})
}

fn claude(s: &mut Stage, status: &str) {
    let state = PaneState {
        session_id: Some(SESSION.into()),
        transcript: Some(
            s.root
                .join(format!("{SESSION}.jsonl"))
                .to_string_lossy()
                .into(),
        ),
        status: status.into(),
        at: bus::now(),
        ..s.pane()
    };
    s.core.bus.save_pane(&state).unwrap();
    if status == "limit" {
        let mut event = serde_json::to_value(&state).unwrap();
        event["type"] = json!("limit");
        s.core.begin_handover(TAB, &event, true);
    }
    s.core.watch_agents(bus::now());
}

/// An agent of that account whose turn ran into the full limit.
fn stopped(accounts: &[&str], id: &str, week: bool, reset: f64) -> Stage {
    let mut s = Stage::new(accounts);
    fill(&mut s, id, week, reset);
    match bus::kind_of(id) {
        "claude" => {
            s.put(None, "idle");
            note(
                &s,
                &json!({"type": "user", "message": {"content": "Translate"}}),
            );
            claude(&mut s, "working");
            note(
                &s,
                &json!({"type": "assistant", "isApiErrorMessage": true, "error": "rate_limit"}),
            );
            claude(&mut s, "limit");
        }
        "codex" => s.full(),
        _ => {
            s.app = "antigravity";
            s.put(Some("antigravity"), "idle");
            s.report("idle");
            antigravity_flow::full(&mut s);
            // The error names a time of its own; here the limits decide.
            s.core.exhausted.clear();
            let wait = s.core.resets.waits.get_mut(TAB).unwrap();
            (wait.full, wait.until) = (0.0, 0.0);
        }
    }
    s.core.reckon(TAB, bus::now());
    s.shows("", "");
    s.term().written.borrow_mut().clear();
    assert_eq!(s.pane().status, "limit");
    s
}

/// Lets the host look from `from` to `to`; returns how often the agent was told to go on.
fn pass(s: &mut Stage, from: f64, to: f64) -> usize {
    let before = s.term().written.borrow().matches(GO_ON).count();
    let mut now = from;
    while now <= to {
        s.core.watch_resets(now);
        s.core.type_queued(TAB, now);
        now += 2.0;
    }
    let typed = s.term().written.borrow().matches(GO_ON).count() - before;
    let sent = s.core.bus.take_messages(TAB);
    typed + sent.iter().filter(|m| m.text == GO_ON).count()
}

fn waits(s: &Stage) -> bool {
    s.core.resets.waits.contains_key(TAB)
}

#[test]
fn all_three_go_on_once_after_either_limit_has_reset() {
    for id in ALL {
        for week in [false, true] {
            let now = bus::now();
            let reset = now + if week { 100.0 * HOUR } else { HOUR };
            let mut s = stopped(&[id], id, week, reset);
            pass(&mut s, now, now + 10.0);
            let at = s.core.goes_on_at(TAB).unwrap();
            assert!((at - reset).abs() < 61.0, "{id}: {}", at - reset);
            let listed = s.core.snapshot()["tabs"][TAB]["goesOnAt"].clone();
            assert_eq!(listed.as_f64(), Some(at));
            assert_eq!(pass(&mut s, reset - 100.0, reset - 1.0), 0, "{id}");
            assert_eq!(pass(&mut s, reset, reset + 300.0), 1, "{id} {week}");
            assert!(s.core.goes_on_at(TAB).is_none());
            assert_eq!(pass(&mut s, reset + 302.0, reset + 2.0 * HOUR), 0, "{id}");
        }
    }
}

#[test]
fn an_agent_that_works_again_waits_no_longer() {
    for id in ALL {
        let now = bus::now();
        let mut s = stopped(&[id], id, false, now + HOUR);
        match id {
            ".claude" => claude(&mut s, "working"),
            _ => s.report("working"),
        }
        assert!(!waits(&s), "{id}");
        assert_eq!(pass(&mut s, now + HOUR, now + HOUR + 600.0), 0, "{id}");
    }
}

#[test]
fn escape_in_the_empty_input_calls_it_off_but_not_in_a_menu() {
    for id in ALL {
        let reset = bus::now() + HOUR;
        let mut s = stopped(&[id], id, false, reset);
        s.core
            .output(TAB, b"\x1b[2J\x1b[HWhat do you want to do?\r\n 1. Wait");
        s.core.wait_key(TAB, "\x1b");
        assert!(waits(&s), "{id}");
        s.shows("", "");
        s.core.wait_key(TAB, "\x1b[A");
        assert!(waits(&s), "{id}");
        s.core.wait_key(TAB, "\x1b");
        assert!(s.core.goes_on_at(TAB).is_none(), "{id}");
        assert_eq!(pass(&mut s, reset, reset + 600.0), 0, "{id}");
        assert!(s.core.goes_on_at(TAB).is_none(), "{id}");
    }
}

#[test]
fn a_claude_that_goes_on_by_itself_is_told_nothing() {
    let now = bus::now();
    let reset = now + HOUR;
    let mut s = stopped(&[".claude"], ".claude", false, reset);
    note(
        &s,
        &said("Usage limit reached · set to continue automatically at 4pm"),
    );
    assert_eq!(pass(&mut s, reset, reset + 200.0), 0);
    claude(&mut s, "working");
    assert!(!waits(&s));
    assert_eq!(pass(&mut s, reset + 200.0, reset + HOUR), 0);
}

#[test]
fn a_claude_that_only_said_it_would_go_on_is_told_after_all() {
    let reset = bus::now() + HOUR;
    let mut s = stopped(&[".claude"], ".claude", false, reset);
    note(
        &s,
        &said("Usage limit reached · set to continue automatically at 4pm"),
    );
    assert_eq!(pass(&mut s, reset, reset + 300.0), 1);
}

#[test]
fn what_the_user_called_off_in_claude_stays_off() {
    let reset = bus::now() + HOUR;
    let mut s = stopped(&[".claude"], ".claude", false, reset);
    note(
        &s,
        &said("Usage limit reached · set to continue automatically at 4pm"),
    );
    note(
        &s,
        &said("Automatic continue cancelled · /rate-limit-options to wait again"),
    );
    assert_eq!(pass(&mut s, reset, reset + HOUR), 0);
    assert!(s.core.goes_on_at(TAB).is_none());
}

#[test]
fn unsent_text_stays_and_the_user_hears_of_it() {
    for id in &ALL[1..] {
        let reset = bus::now() + HOUR;
        let mut s = stopped(&[id], id, false, reset);
        s.shows("", "half a sentence");
        assert_eq!(pass(&mut s, reset, reset + 400.0), 0, "{id}");
        assert_eq!(*s.term().written.borrow(), "", "{id}");
        assert!(s.term().waiting, "{id}");
        s.shows("", "");
        assert_eq!(pass(&mut s, reset + 402.0, reset + 500.0), 1, "{id}");
    }
}

#[test]
fn an_open_question_is_left_to_the_user() {
    for id in &ALL[1..] {
        let reset = bus::now() + HOUR;
        let mut s = stopped(&[id], id, false, reset);
        s.report("blocked:kind=permission:id=one");
        assert_eq!(s.pane().status, "asking");
        assert_eq!(pass(&mut s, reset, reset + 600.0), 0, "{id}");
        assert_eq!(*s.term().written.borrow(), "", "{id}");
    }
}

#[test]
fn a_limit_that_is_full_again_is_waited_for_and_not_tried_in_a_loop() {
    let now = bus::now();
    let mut s = stopped(&[".claude"], ".claude", false, now - 1.0);
    s.core.exhausted.clear();
    assert_eq!(pass(&mut s, now, now + 300.0), 1);
    claude(&mut s, "working");
    claude(&mut s, "limit");
    let first = s.core.goes_on_at(TAB).unwrap();
    assert!(first >= now + 1700.0, "{}", first - now);
    s.core.exhausted.clear();
    assert_eq!(pass(&mut s, now + 302.0, now + 1700.0), 0);
    fill(&mut s, ".claude", false, now + 5.0 * HOUR);
    assert_eq!(pass(&mut s, now + 1700.0, now + 5.0 * HOUR - 1.0), 0);
    let next = s.core.goes_on_at(TAB).unwrap();
    assert!((next - now - 5.0 * HOUR).abs() < 61.0, "{}", next - now);
    assert_eq!(pass(&mut s, now + 5.0 * HOUR, now + 5.0 * HOUR + 300.0), 1);
}

#[test]
fn a_refused_agent_is_tried_less_and_less_often() {
    let now = bus::now();
    let mut s = stopped(&[".claude"], ".claude", false, now - 1.0);
    let mut pauses = Vec::new();
    for _ in 0..3 {
        s.core.note_wait(TAB, |w| w.sent = Some(now));
        claude(&mut s, "limit");
        pauses.push((s.core.resets.waits[TAB].not_before - now) / 60.0);
    }
    let rounded: Vec<i32> = pauses.iter().map(|p| p.round() as i32).collect();
    assert_eq!(rounded, [30, 60, 120]);
}

#[test]
fn an_account_that_gets_room_earlier_takes_over() {
    let now = bus::now();
    let mut s = Stage::new(&[".claude", ".claude2"]);
    fill(&mut s, ".claude2", false, now + HOUR);
    fill(&mut s, ".claude", false, now + 4.0 * HOUR);
    s.put(None, "idle");
    claude(&mut s, "working");
    claude(&mut s, "limit");
    assert!(s.term().handover.is_none());
    let at = s.core.goes_on_at(TAB).unwrap();
    assert!((at - now - HOUR).abs() < 61.0, "{}", at - now);
    pass(&mut s, now + HOUR, now + HOUR + 300.0);
    let to = s.term().handover.as_ref().map(|h| h.to.clone());
    assert_eq!(to.as_deref(), Some(".claude2"));
}

#[test]
fn a_woken_agent_whose_session_is_not_reported_yet_can_be_taken_over() {
    for id in &ALL[1..] {
        let now = bus::now();
        let mut s = Stage::new(&[".claude", id]);
        fill(&mut s, id, false, now + 9.0 * HOUR);
        fill(&mut s, ".claude", false, now + HOUR);
        s.app = bus::kind_of(id);
        s.put(Some(bus::kind_of(id)), "idle");
        s.report("idle");
        let agent = s.core.layout.tabs.get_mut(TAB).unwrap();
        let agent = agent.agent.as_mut().unwrap();
        agent.session = Some(SESSION.into());
        assert!(s.pane().session_id.is_none());
        let wait = Wait {
            account: id.to_string(),
            session: Some(SESSION.into()),
            restarted: true,
            woken: Some(now),
            ..Wait::default()
        };
        s.core.resets.waits.insert(TAB.into(), wait);
        s.shows("", "");
        pass(&mut s, now + HOUR, now + HOUR + 300.0);
        assert!(s.term().handover.is_some(), "{id}");
        assert_eq!(s.pane().session_id.as_deref(), Some(SESSION), "{id}");
        s.shows("", "");
        assert!(s.wait(5.0).contains("/exit"), "{id}");
        s.put(Some(bus::kind_of(id)), "ended");
        assert!(s.wait(3.0).contains("You take over a task"), "{id}");
    }
}

#[test]
fn an_agent_without_a_known_session_is_not_ended_for_a_move() {
    let now = bus::now();
    let mut s = stopped(&[".codex", ".claude"], ".codex", false, now + 9.0 * HOUR);
    s.core.end_handover(TAB, None);
    let mut pane = s.pane();
    pane.session_id = None;
    s.core.bus.save_pane(&pane).unwrap();
    let agent = s.core.layout.tabs.get_mut(TAB).unwrap();
    agent.agent.as_mut().unwrap().session = None;
    pass(&mut s, now, now + 600.0);
    assert!(s.term().handover.is_none());
    assert!(waits(&s));
}

#[test]
fn after_a_failed_move_only_its_own_reset_counts() {
    let now = bus::now();
    let mut s = Stage::new(&[".claude", ".claude2"]);
    fill(&mut s, ".claude", false, now + HOUR);
    s.put(None, "idle");
    claude(&mut s, "working");
    claude(&mut s, "limit");
    assert!(s.term().handover.is_some());
    s.core.end_handover(TAB, Some("Claude did not exit."));
    pass(&mut s, now, now + 600.0);
    assert!(s.term().handover.is_none());
    assert_eq!(pass(&mut s, now + HOUR, now + HOUR + 300.0), 1);
}

#[test]
fn a_computer_that_slept_over_the_reset_gets_time_to_come_up() {
    let now = bus::now();
    let mut s = stopped(&[".codex"], ".codex", false, now + HOUR);
    pass(&mut s, now, now + 10.0);
    let up = now + 9.0 * HOUR;
    assert_eq!(pass(&mut s, up, up + 50.0), 0);
    assert_eq!(pass(&mut s, up + 52.0, up + 300.0), 1);
}

#[test]
fn a_wait_outlives_the_host_and_wakes_the_agent() {
    for id in ALL {
        let now = bus::now();
        let mut s = stopped(&[id], id, false, now + HOUR);
        pass(&mut s, now, now + 10.0);
        let at = s.core.goes_on_at(TAB);
        let (tx, _) = std::sync::mpsc::channel();
        s.core.save();
        let accounts = std::mem::take(&mut s.core.accounts);
        let mut next = Core::new(tx, s.core.runtime.clone());
        next.accounts = accounts;
        next.usage.by_account.clear();
        next.put_to_sleep(TAB);
        assert!(next.full_account(id, now + 60.0).is_some(), "{id}");
        next.watch_resets(now + 60.0);
        assert_eq!(next.goes_on_at(TAB), at, "{id}");
        assert!(next.asleep.contains(TAB), "{id}");
        let listed = next.bus.set_asleep(&[TAB.to_string()]);
        listed.unwrap();
        assert_eq!(next.bus.agents()[0].goes_on_at, at, "{id}");
        assert_eq!(next.bus.agents()[0].status, "asleep", "{id}");
    }
}

#[test]
fn a_fresh_agent_is_not_told_to_go_on_for_the_one_that_waited() {
    for id in ALL {
        let mut s = stopped(&[id], id, false, bus::now() + HOUR);
        assert!(waits(&s), "{id}");
        let folder = s.root.to_string_lossy().into_owned();
        s.core.empty_for(TAB, id, &folder);
        assert!(!waits(&s), "{id}");
    }
}

#[test]
fn a_sleeping_agent_that_waits_is_not_replaced_for_rework() {
    let now = bus::now();
    let mut s = stopped(&[".claude"], ".claude", false, now + HOUR);
    s.core.tasks.list.push(super::super::tasks::Task {
        waits: true,
        agent: Some(TAB.into()),
        branch: Some("task/menu".into()),
        worktree: Some(s.root.join("tree").to_string_lossy().into_owned()),
        ..Default::default()
    });
    s.core.layout.tabs.get_mut(TAB).unwrap().used = Some(now - 2.0 * HOUR);
    s.core.terms.remove(TAB);
    s.core.put_to_sleep(TAB);
    claude(&mut s, "ended");
    let who = |s: &Stage| s.core.who_goes_on(&s.core.tasks.list[0], now);
    assert_eq!(who(&s), Who::Same(TAB.into()));
    s.core.stop_waiting(TAB);
    assert_eq!(who(&s), Who::Fresh);
}

#[test]
fn an_agent_that_does_not_begin_is_shown_to_the_user() {
    let reset = bus::now() + HOUR;
    let mut s = stopped(&[".codex"], ".codex", false, reset);
    s.core.seen(TAB);
    assert_eq!(pass(&mut s, reset, reset + 260.0), 1);
    assert!(!s.term().waiting);
    pass(&mut s, reset + 262.0, reset + 500.0);
    assert!(s.term().waiting);
}

#[test]
fn a_finished_agent_is_left_alone() {
    let now = bus::now();
    let mut s = Stage::new(&[".claude"]);
    fill(&mut s, ".claude", false, now + HOUR);
    s.put(None, "working");
    s.core.watch_agents(bus::now());
    claude(&mut s, "idle");
    assert_eq!(pass(&mut s, now, now + 2.0 * HOUR), 0);
    assert!(!waits(&s));
}

#[test]
fn only_what_claude_noted_itself_counts_as_its_plan() {
    let limit = json!({"type": "assistant", "isApiErrorMessage": true, "error": "rate_limit"});
    let quoted = json!({"type": "user", "message": {"content":
        "Usage limit reached · set to continue automatically at 4pm"}});
    let on = said("Usage limit reached · set to continue automatically at 4pm");
    let off = said("Automatic continue cancelled · /rate-limit-options to wait again");
    let left = said("Automatic continue cancelled · Claude Code exited during the wait");
    let went = said("Usage limit reset · Continuing automatically");
    let plan = |lines: &[&serde_json::Value]| {
        let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        plan_in(&lines.join("\n"))
    };
    assert_eq!(plan(&[&limit]), Plan::None);
    assert_eq!(plan(&[&limit, &quoted]), Plan::None);
    assert_eq!(plan(&[&limit, &on]), Plan::GoesOn);
    assert_eq!(plan(&[&limit, &on, &limit]), Plan::GoesOn);
    assert_eq!(plan(&[&limit, &on, &off]), Plan::Cancelled);
    assert_eq!(plan(&[&limit, &on, &left]), Plan::None);
    assert_eq!(plan(&[&limit, &on, &went, &limit]), Plan::None);
}
