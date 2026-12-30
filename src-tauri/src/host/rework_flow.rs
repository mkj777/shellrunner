//! Who goes on with a task that needs more work, with no process.

use serde_json::json;

use super::checks::Agent;
use super::codex_flow::{Stage, TAB};
use super::rework::{brief, rules, Due, Rework, Who};
use super::task_helper::Sent;
use super::tasks::{Question, Task, DONE, NEEDS_YOU, STOPPED, WORKING};
use super::*;

const URL: &str = "https://github.com/o/app/pull/7";
const HOUR: f64 = 3600.0;

/// A task that is handed in and whose agent last worked `ago` seconds before `now`.
fn handed_in(now: f64, ago: f64) -> Stage {
    let mut s = Stage::new(&[".claude"]);
    s.put(None, "idle");
    s.core.tasks.list.push(Task {
        id: "T1".into(),
        title: "Menu".into(),
        text: "Paint it blue.".into(),
        project: "o/app".into(),
        state: DONE.into(),
        waits: true,
        agent: Some(TAB.into()),
        branch: Some("task/menu-t1".into()),
        worktree: Some(s.root.join("tree").to_string_lossy().into_owned()),
        pull_request: Some(json!({"number": 7, "url": URL})),
        ..Task::default()
    });
    let tab = s.core.layout.tabs.get_mut(TAB).unwrap();
    tab.agent = Some(crate::model::Agent::default());
    tab.used = Some(now - ago);
    s
}

fn who(s: &Stage, now: f64) -> Who {
    s.core.who_goes_on(&s.core.tasks.list[0], now)
}

fn same() -> Who {
    Who::Same(TAB.into())
}

fn close(s: &mut Stage) {
    s.core.layout.tabs.remove(TAB);
    s.core.terms.remove(TAB);
}

#[test]
fn an_agent_goes_on_for_an_hour_and_then_a_fresh_one_does() {
    let now = bus::now();
    for (ago, expected) in [(0.0, same()), (HOUR - 1.0, same()), (HOUR, Who::Fresh)] {
        let mut s = handed_in(now, ago);
        assert_eq!(who(&s, now), expected, "{ago}");
        s.core.terms.remove(TAB);
        s.core.put_to_sleep(TAB);
        assert_eq!(who(&s, now), expected, "asleep, {ago}");
    }
    let mut s = handed_in(now, 0.0);
    close(&mut s);
    assert_eq!(who(&s, now), Who::Fresh, "its terminal is closed");
}

#[test]
fn an_agent_that_works_asks_or_has_unsent_text_is_not_replaced() {
    let now = bus::now();
    for status in ["working", "asking", "limit"] {
        let s = handed_in(now, 2.0 * HOUR);
        s.put(None, status);
        assert_eq!(who(&s, now), same(), "{status}");
    }
    let mut s = handed_in(now, 2.0 * HOUR);
    let term = s.core.terms.get_mut(TAB).unwrap();
    term.input.typed("half a sentence", now - 60.0);
    assert_eq!(who(&s, now), same());
    let mut s = handed_in(now, 2.0 * HOUR);
    s.core.tasks.list[0].helper = Some(Sent {
        state: "working".into(),
        ..Sent::default()
    });
    assert_eq!(who(&s, now), same(), "it waits for its helper");
}

#[test]
fn a_session_of_the_user_is_neither_replaced_nor_joined_by_a_second_agent() {
    let now = bus::now();
    let mut s = handed_in(now, 2.0 * HOUR);
    s.core.tasks.list[0].made_workspace = true;
    assert_eq!(who(&s, now), same());

    let mut s = handed_in(now, 2.0 * HOUR);
    let tab = Tab {
        cwd: s.root.join("tree").to_string_lossy().into_owned(),
        agent: Some(crate::model::Agent::default()),
        ..Tab::default()
    };
    let (_, opened) = s.core.layout.create_workspace(tab, ".claude");
    assert_eq!(who(&s, now), same(), "never two agents in one worktree");
    close(&mut s);
    assert_eq!(who(&s, now), Who::Same(opened.clone()));
    s.core.layout.tabs.get_mut(&opened).unwrap().agent = None;
    assert_eq!(who(&s, now), Who::Fresh, "a plain shell does no work");
}

#[test]
fn a_session_of_the_user_that_takes_an_answer_is_not_closed_with_the_task() {
    let mut s = handed_in(bus::now(), 0.0);
    close(&mut s);
    let tab = Tab {
        cwd: s.root.join("tree").to_string_lossy().into_owned(),
        agent: Some(crate::model::Agent::default()),
        ..Tab::default()
    };
    let (_, opened) = s.core.layout.create_workspace(tab, ".claude");
    let t = &mut s.core.tasks.list[0];
    (t.state, t.waits) = (STOPPED.into(), false);
    t.question = Some(Question {
        text: "Blue?".into(),
        kind: "question".into(),
        ..Question::default()
    });
    let who = s.core.take_answer("T1", "red".into());
    assert_eq!(who, Ok(Who::Same(opened.clone())));
    assert!(s.core.bus.has_messages(&opened));
    let t = &mut s.core.tasks.list[0];
    assert_eq!(
        (t.agent.as_ref(), t.state.as_str()),
        (Some(&opened), WORKING)
    );
    t.state = DONE.into();
    assert!(!t.agent_to_close());
}

#[test]
fn nobody_goes_on_with_a_task_that_is_over_or_has_no_branch() {
    let now = bus::now();
    for change in [
        |t: &mut Task| t.waits = false,
        |t: &mut Task| (t.state, t.waits) = (STOPPED.into(), false),
        |t: &mut Task| t.worktree = None,
    ] {
        let mut s = handed_in(now, 2.0 * HOUR);
        change(&mut s.core.tasks.list[0]);
        assert_eq!(who(&s, now), same());
        close(&mut s);
        assert_eq!(who(&s, now), Who::Nobody);
        assert_eq!(s.core.fixer(TAB, URL), Agent::Gone);
    }
}

#[test]
fn checks_find_a_closed_agent_and_leave_a_question_alone() {
    let now = bus::now();
    let mut s = handed_in(now, 0.0);
    assert_eq!(s.core.fixer(TAB, URL), Agent::Free);
    close(&mut s);
    assert_eq!(s.core.fixer(TAB, URL), Agent::Free);
    assert_eq!(s.core.fixer("", URL), Agent::Free, "asked by its number");
    assert_eq!(s.core.fixer("", "another"), Agent::Gone);
    let mut entry = super::checks::Entry::default();
    (entry.tab, entry.project, entry.number) = (TAB.into(), "o/app".into(), 7);
    s.core.checks.insert(URL.into(), entry);
    assert_eq!(s.core.snapshot()["answersFor"], json!([URL]));
    s.core.tasks.list[0].rework = Some(Rework::default());
    assert_eq!(s.core.fixer(TAB, URL), Agent::Busy, "one is on its way");

    let mut s = handed_in(now, 0.0);
    s.core.tasks.list[0].state = NEEDS_YOU.into();
    s.core.tasks.list[0].question = Some(Question {
        text: "Blue?".into(),
        kind: "question".into(),
        ..Question::default()
    });
    assert_eq!(s.core.fixer(TAB, URL), Agent::Busy);
}

#[test]
fn what_is_due_survives_a_restart_until_it_has_reached_an_agent() {
    let now = bus::now();
    let mut s = handed_in(now, 2.0 * HOUR);
    s.core.tasks.starting.insert("T1".into());
    s.core.rework("T1", Due::note("Make it red.".into()));
    let kept = super::tasks::Book::load().list.remove(0);
    let told = brief(&kept, kept.rework.as_ref().unwrap());
    assert!(told.contains("Make it red."), "{told}");
    assert_eq!(kept.state, DONE);

    let mut s = handed_in(now, 0.0);
    s.core.tasks.list[0].project = "somewhere".into();
    s.core.rework("T1", Due::note("Make it red.".into()));
    assert!(s.core.tasks.list[0].rework.is_none());
    assert!(s.core.bus.has_messages(TAB));
}

#[test]
fn a_fresh_agent_hears_of_the_issue_the_pull_request_and_what_is_due() {
    let mut s = handed_in(bus::now(), 0.0);
    let t = &mut s.core.tasks.list[0];
    let rework = |due: Due| {
        let mut r = Rework::default();
        r.push(due);
        r
    };
    let r = rework(Due::checks("The check `test` failed.".into()));
    let told = brief(t, &r);
    for part in ["Paint it blue.", URL, "`test` failed", "do not have its"] {
        assert!(told.contains(part), "{part}: {told}");
    }
    t.issues = vec![12];
    let told = brief(t, &r);
    assert!(told.contains("issue #12 of o/app"), "{told}");
    assert!(!told.contains("Paint it blue."), "{told}");

    t.state = WORKING.into();
    let told = rules(t, "USUAL");
    assert!(told.contains("USUAL"), "a question comes before the end");
    t.result = Some(Default::default());
    let told = rules(t, "USUAL");
    for part in ["never open a second one", "not pushed", "task/menu-t1"] {
        assert!(told.contains(part), "{part}: {told}");
    }
    assert!(!told.contains("USUAL"), "{told}");
    let r = rework(Due::answer("Blue?".into(), "No, red.".into()));
    let told = brief(t, &r);
    assert!(told.contains("Blue?") && told.contains("No, red."));
}
