//! Several pull requests with a conflict, from what GitHub says to who is told, with no process.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::checks::{Report, Seen};
use super::codex_flow::Stage;
use super::conflicts::Open;
use super::github::Branch;
use super::*;
use crate::worked::Head;

fn url(number: u64) -> String {
    format!("https://github.com/o/app/pull/{number}")
}

/// A ready pull request with a conflict in `a.rs` that is merged by itself.
fn pr(number: u64) -> Open {
    Open {
        number,
        url: url(number),
        auto_merge: true,
        head: format!("head{number}"),
        base: "main".into(),
        conflict: Some(true),
        files: ["a.rs".to_string()].into(),
        ..Open::default()
    }
}

/// A computer with an agent for each of the pull requests `numbers`.
fn stage(numbers: &[u64]) -> Stage {
    let mut s = Stage::new(&[".claude"]);
    for number in numbers {
        let tab = Tab {
            agent: Some(crate::model::Agent::default()),
            ..Tab::default()
        };
        let (_, made) = s.core.layout.create_workspace(tab, ".claude");
        let tab = s.core.layout.tabs.remove(&made).unwrap();
        s.core.layout.tabs.insert(format!("p{number}"), tab);
    }
    s
}

/// GitHub answers twice that `open` are open, long enough apart for a commit to count.
fn github_says(s: &mut Stage, numbers: &[u64], open: &[Open], main: &str) {
    for _ in 0..2 {
        let here = open.iter().filter(|o| numbers.contains(&o.number));
        let mut seen: Vec<Seen> = here
            .map(|o| Seen {
                tab: format!("p{}", o.number),
                project: "o/app".into(),
                asked: Branch::from(("o/app".into(), Head::Number(o.number))),
                report: Report {
                    number: o.number,
                    url: o.url.clone(),
                    draft: o.draft,
                    head: o.head.clone(),
                    base: o.base.clone(),
                    base_head: main.into(),
                    conflict: o.conflict,
                    busy_before: Some(false),
                    ..Report::default()
                },
                rank: 1.0,
            })
            .collect();
        let asked = s.core.line.asked.iter();
        let lists: HashMap<_, _> = asked.map(|p| (p.clone(), open.to_vec())).collect();
        s.core.line_up(&mut seen, &lists);
        s.core.note_checks(seen, Vec::new());
        s.core.checks.values_mut().for_each(|e| e.settle());
    }
}

/// Which of the agents have a message.
fn told(s: &Stage, numbers: &[u64]) -> Vec<u64> {
    let has = |n: &u64| s.core.bus.has_messages(&format!("p{n}"));
    numbers.iter().copied().filter(has).collect()
}

fn waits(s: &Stage, number: u64) -> Option<u64> {
    s.core.waits_for(&url(number)).map(|front| front.number)
}

const ALL: [u64; 3] = [1, 2, 3];

/// Three of which the first was told; GitHub is asked for all of the repository from the second
/// answer on.
fn first_told() -> (Stage, Vec<Open>) {
    let mut s = stage(&ALL);
    let open: Vec<Open> = ALL.map(pr).to_vec();
    github_says(&mut s, &ALL, &open, "m1");
    assert_eq!(told(&s, &ALL), [0u64; 0], "the order is not known yet");
    github_says(&mut s, &ALL, &open, "m1");
    assert_eq!(told(&s, &ALL), [1]);
    assert_eq!(ALL.map(|n| waits(&s, n)), [None, Some(1), Some(1)]);
    (s, open)
}

#[test]
fn the_next_is_told_after_the_merge_of_the_first_also_after_a_restart() {
    let (mut s, mut open) = first_told();
    let (book, line) = (super::checks::load(), super::conflicts::Line::default());
    (s.core.checks, s.core.line) = (book, line);
    open[0].conflict = Some(false);
    open[0].head = "solved".into();
    for _ in 0..2 {
        github_says(&mut s, &ALL, &open, "m1");
    }
    assert_eq!(told(&s, &ALL), [1], "solved but not merged");
    open.remove(0);
    github_says(&mut s, &ALL, &open, "m2");
    assert_eq!(told(&s, &ALL), [1, 2]);
    assert_eq!(ALL.map(|n| waits(&s, n)), [None, None, Some(2)]);
}

#[test]
fn the_line_goes_on_past_one_that_lost_its_label_or_was_given_up() {
    let (mut s, mut open) = first_told();
    open[0].auto_merge = false;
    github_says(&mut s, &ALL, &open, "m1");
    assert_eq!(told(&s, &ALL), [1, 2]);

    let (mut s, open) = first_told();
    s.core.layout.tabs.remove("p1");
    github_says(&mut s, &ALL, &open, "m1");
    assert_eq!(told(&s, &ALL), [1, 2], "its agent is gone");
}

#[test]
fn the_hour_of_the_first_goes_on_while_github_does_not_know_of_a_conflict() {
    let (mut s, open) = first_told();
    s.core.line.settle(&url(1));
    let mut thinks = open.clone();
    thinks.iter_mut().for_each(|o| o.conflict = None);
    github_says(&mut s, &ALL, &thinks, "m2");
    for _ in 0..2 {
        github_says(&mut s, &ALL, &open, "m2");
    }
    assert_eq!(told(&s, &ALL), [1, 2]);
    assert_eq!(ALL.map(|n| waits(&s, n)), [None, None, Some(2)]);
}

#[test]
fn giving_up_without_a_window_or_phone_is_sent_to_the_other_computers() {
    let mut s = stage(&[1]);
    let open = [pr(1)];
    for _ in 0..2 {
        github_says(&mut s, &[1], &open, "m1");
    }
    assert_eq!(told(&s, &[1]), [1]);
    s.core.layout.tabs.remove("p1");
    s.core.state_dirty = false;
    github_says(&mut s, &[1], &open, "m1");
    assert!(s.core.state_dirty);
    let gave_up = s.core.snapshot()["conflicts"]["gaveUp"].clone();
    assert_eq!(gave_up, json!([url(1)]));
}

#[test]
fn without_a_common_file_all_are_told() {
    let mut s = stage(&ALL);
    let mut open: Vec<Open> = ALL.map(pr).to_vec();
    for o in &mut open {
        o.files = [format!("{}.rs", o.number)].into();
    }
    for _ in 0..2 {
        github_says(&mut s, &ALL, &open, "m1");
    }
    assert_eq!(told(&s, &ALL), ALL);
}

#[test]
fn two_computers_solve_one_conflict_at_a_time() {
    let open: Vec<Open> = [1, 2].map(pr).to_vec();
    let mut s = stage(&[2]);
    s.core.devices.group.me = "b".into();
    let there = |conflicts: Value| json!({"workspaces": [{"answersFor": [url(1)]}], "answersFor": [], "conflicts": conflicts});
    s.core.put_peer("a", there(Value::Null));
    for _ in 0..2 {
        github_says(&mut s, &[2], &open, "m1");
    }
    assert_eq!(told(&s, &[2]), [0u64; 0], "the other computer's goes first");
    s.core.put_peer("a", there(json!({"gaveUp": [url(1)]})));
    github_says(&mut s, &[2], &open, "m1");
    assert_eq!(told(&s, &[2]), [2]);
    let state = s.core.snapshot()["conflicts"].clone();
    assert_eq!(state, json!({"solving": [url(2)], "gaveUp": []}));

    let mut s = stage(&[1]);
    s.core.put_peer("b", {
        json!({"workspaces": [{"answersFor": [url(2)]}], "conflicts": state})
    });
    for _ in 0..2 {
        github_says(&mut s, &[1], &open, "m1");
    }
    assert_eq!(
        told(&s, &[1]),
        [0u64; 0],
        "that one is being solved already"
    );
}
