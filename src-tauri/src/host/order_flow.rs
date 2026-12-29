//! Which account an agent gets when nobody names one.

use serde_json::json;

use super::codex_flow::{full_claude, Stage, TAB};
use super::tasks::Task;
use crate::bus;
use crate::limits::{Usage, Window};

const DAY: f64 = 86_400.0;

/// A main account and three to work on.
fn stage() -> Stage {
    let mut s = Stage::new(&[".claude", ".claude2", ".claude3", ".claude4"]);
    s.core.settings.main_account = ".claude".into();
    s
}

/// Sets both limits; the week ends in `days`, or nobody knows when.
fn limits(s: &mut Stage, id: &str, five: f64, week: f64, days: Option<f64>) {
    let window = |used: f64, ends: Option<f64>| {
        Some(Window {
            utilization: Some(used),
            resets_at: ends.map(|at| crate::codex::iso((bus::now() + at) as i64)),
        })
    };
    let usage = Usage {
        five_hour: window(five, Some(3600.0)),
        seven_day: window(week, days.map(|d| d * DAY + 60.0)),
        ..Usage::default()
    };
    s.core.usage.by_account.insert(id.into(), usage);
}

fn new_task(s: &Stage) -> Result<String, String> {
    s.core.account_for("")
}

#[test]
fn a_new_task_goes_where_the_week_ends_first_and_never_to_the_main_account() {
    let mut s = stage();
    limits(&mut s, ".claude", 0.0, 0.0, Some(0.5));
    limits(&mut s, ".claude2", 5.0, 5.0, Some(6.0));
    limits(&mut s, ".claude3", 90.0, 95.0, Some(1.0));
    limits(&mut s, ".claude4", 0.0, 0.0, None);
    assert_eq!(new_task(&s), Ok(".claude3".into()));
    let why = |s: &Stage, id: &str| s.core.why_picked(id, bus::now());
    assert_eq!(
        why(&s, ".claude3"),
        "the work account whose week ends first, in 1 day"
    );

    limits(&mut s, ".claude3", 0.0, 100.0, Some(1.0));
    assert_eq!(new_task(&s), Ok(".claude2".into()), "its week is full");
    limits(&mut s, ".claude2", 100.0, 5.0, Some(6.0));
    assert_eq!(
        new_task(&s),
        Ok(".claude4".into()),
        "an unknown week is last"
    );
    assert_eq!(why(&s, ".claude4"), "the only work account with room");
}

#[test]
fn full_work_accounts_leave_the_main_one_alone_and_say_when_it_goes_on() {
    let mut s = stage();
    limits(&mut s, ".claude", 0.0, 0.0, Some(3.0));
    limits(&mut s, ".claude2", 100.0, 100.0, Some(2.0));
    limits(&mut s, ".claude3", 0.0, 100.0, Some(1.0));
    limits(&mut s, ".claude4", 0.0, 100.0, Some(4.0));
    let why = new_task(&s).unwrap_err();
    for part in [
        "Every work account is at its usage limit.",
        "Claude 3 has room again in 1 day.",
        "Claude 1 is the main account",
        "Nothing was started.",
    ] {
        assert!(why.contains(part), "{part} is missing in {why}");
    }
    assert_eq!(s.core.account_for("Claude 1"), Ok(".claude".into()));
    assert!(s.core.account_for("Claude 2").is_err());
}

#[test]
fn the_model_overview_names_no_main_account_to_agents() {
    let mut s = stage();
    for id in [".claude2", ".claude3", ".claude4"] {
        limits(&mut s, id, 100.0, 100.0, Some(1.0));
    }
    let view = s.core.guide_view();
    let tasks = view["tasks"].as_array().unwrap().iter();
    let told: String = tasks
        .map(|t| s.core.guide_tell(t["id"].as_str().unwrap()).unwrap())
        .collect();
    assert!(told.contains("Claude 2"), "{told}");
    assert!(!told.contains("Claude 1"), "{told}");
}

#[test]
fn takes_over_does_not_matter_for_a_new_task() {
    let mut s = stage();
    limits(&mut s, ".claude2", 0.0, 0.0, Some(1.0));
    s.core.settings.takes_over.insert(".claude2".into(), false);
    assert_eq!(new_task(&s), Ok(".claude2".into()));
    let next = s.core.pick(".claude3", bus::now(), true);
    assert_eq!(next.as_deref(), Some(".claude4"));
}

#[test]
fn without_a_main_or_a_second_account_it_starts_as_before() {
    let mut s = Stage::new(&[".claude", ".claude2"]);
    limits(&mut s, ".claude", 60.0, 0.0, Some(1.0));
    limits(&mut s, ".claude2", 10.0, 0.0, Some(6.0));
    assert_eq!(new_task(&s), Ok(".claude2".into()), "most room");
    limits(&mut s, ".claude", 100.0, 0.0, Some(1.0));
    limits(&mut s, ".claude2", 100.0, 0.0, Some(6.0));
    assert_eq!(new_task(&s), Ok(".claude".into()));

    let mut s = Stage::new(&[".claude", ".codex"]);
    s.core.settings.main_account = ".claude".into();
    for used in [10.0, 100.0] {
        limits(&mut s, ".claude", used, 0.0, Some(1.0));
        assert_eq!(new_task(&s), Ok(".claude".into()));
    }
    let why = s.core.why_picked(".claude", bus::now());
    assert_eq!(why, "the only Claude account");
}

#[test]
fn a_task_at_its_limit_moves_in_the_same_order_but_only_a_session_to_the_main_account() {
    let mut s = stage();
    limits(&mut s, ".claude", 0.0, 0.0, Some(0.5));
    limits(&mut s, ".claude2", 100.0, 5.0, Some(2.0));
    limits(&mut s, ".claude3", 0.0, 5.0, Some(6.0));
    limits(&mut s, ".claude4", 80.0, 5.0, Some(1.0));
    let next = |s: &Stage, task| s.core.pick(".claude2", bus::now(), task);
    assert_eq!(next(&s, true).as_deref(), Some(".claude4"));
    assert_eq!(next(&s, false).as_deref(), Some(".claude4"));
    for id in [".claude3", ".claude4"] {
        limits(&mut s, id, 100.0, 5.0, Some(1.0));
    }
    assert_eq!(next(&s, true), None);
    assert_eq!(next(&s, false).as_deref(), Some(".claude"));
    s.core.settings.takes_over.insert(".claude".into(), false);
    assert_eq!(next(&s, false), None, "the user turned it off");
}

#[test]
fn a_running_task_stays_where_it_is_full_instead_of_moving_to_the_main_account() {
    let mut s = full_claude(".claude3", Some(false));
    s.core.terms.get_mut(TAB).unwrap().handover = None;
    s.core.settings.main_account = ".claude2".into();
    s.uses(".claude2", 0.0);
    let event = serde_json::to_value(s.pane()).unwrap();
    s.core.begin_handover(TAB, &event, true);
    assert!(s.term().handover.is_none());
    let why = s.core.why_none(".claude", true, bus::now());
    assert!(why.contains("Claude 1 has room again in"), "{why}");
    assert!(why.contains("Claude 2 is the main account"), "{why}");
}

#[test]
fn the_answer_to_a_picked_task_says_why() {
    let mut s = stage();
    limits(&mut s, ".claude2", 0.0, 0.0, Some(2.0));
    let mut task = Task {
        title: "Fix it".into(),
        account: ".claude2".into(),
        picked: true,
        ..Task::default()
    };
    let said = s.core.sentence(&task);
    assert!(
        said.ends_with(
            "with the account Claude 2, the work account whose week ends first, in 2 days."
        ),
        "{said}"
    );
    task.picked = false;
    assert!(s
        .core
        .sentence(&task)
        .ends_with("with the account Claude 2."));
    let (line, _) = s.core.limits_brief(bus::now());
    assert!(!line.contains("reserve"), "{line}");
    assert_eq!(json!(s.core.settings).get("reserve"), None);
}
