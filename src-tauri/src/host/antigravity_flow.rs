//! Antigravity in a terminal from its first report to the takeover, with made-up folders and no
//! process.

use serde_json::{json, Value};

use super::codex_flow::{full_claude, Stage, TAB};
use super::*;
use crate::antigravity::tests::{asked, said, write_session};
use crate::antigravity::{home, ID};
use crate::bus::PaneState;

const ONE: &str = "4e239735-23d9-4c07-8887-81641ee4a515";
const TWO: &str = "55712caf-db10-4ed5-bcda-58006a300701";
const FULL: &str = "RESOURCE_EXHAUSTED (code 429): Individual quota reached. Resets in 2h0m0s.";
pub(super) const PLACEHOLDER: &str =
    "\x1b[38;2;154;160;166mAuto mode: edits & safe commands\x1b[0m";

fn stage(accounts: &[&str]) -> Stage {
    let mut s = Stage::new(accounts);
    s.app = "antigravity";
    s.put(Some("antigravity"), "idle");
    s.report("idle");
    s
}

fn write(s: &Stage, id: &str, more: &[Value]) {
    let mut steps = vec![asked(bus::now(), "Translate the menu")];
    steps.extend_from_slice(more);
    write_session(&home().unwrap(), id, Some(&s.cwd()), &steps);
}

/// Lets a turn begin whose session is known.
pub(super) fn works(s: &mut Stage) {
    s.report("working");
    write(s, ONE, &[]);
    s.look_until(|pane| pane.session_id.is_some());
    assert_eq!(s.pane().session_id.as_deref(), Some(ONE));
}

fn ends(s: &mut Stage, state: &str, last: Value) {
    let done = said(
        bus::now(),
        "PLANNER_RESPONSE",
        "The menu is done, the footer is open.",
    );
    write(s, ONE, &[done, last]);
    s.report(state);
}

pub(super) fn full(s: &mut Stage) {
    works(s);
    ends(s, "error", said(bus::now(), "ERROR_MESSAGE", FULL));
}

fn hands_over(s: &mut Stage, target: &str) {
    let mut event = serde_json::to_value(s.pane()).unwrap();
    event["target"] = json!(target);
    s.core.begin_handover(TAB, &event, false);
}

#[test]
fn the_host_takes_status_line_limits_while_the_agent_is_working() {
    let mut s = stage(&[ID]);
    works(&mut s);
    let status = |remaining: f64| {
        json!({"product":"antigravity", "quota":{"gemini-5h": {
            "remaining_fraction":remaining, "reset_time":"2099-01-01T00:00:00Z"
        }}})
    };
    crate::antigravity::save_status_limits(&s.core.bus.dir, TAB, &status(0.75));
    s.core.refresh_limits();
    let usage = &s.core.usage.by_account[ID];
    assert_eq!(usage.five_hour.as_ref().unwrap().utilization, Some(25.0));
    assert!(!usage.loading);
    s.core.after_turn(ID);
    assert!(!s.core.usage.by_account[ID].loading);
}

#[test]
fn it_works_asks_and_is_done_like_claude() {
    let mut s = stage(&[ID]);
    assert!(!s.term().busy() && !s.term().waiting);
    s.report("working");
    assert!(s.term().busy() && !s.term().waiting);
    for kind in ["permission", "question"] {
        s.report(&format!("blocked:kind={kind}"));
        assert_eq!(s.pane().status, "asking");
        assert_eq!(s.pane().asks.as_deref(), Some(kind));
        assert!(s.term().waiting);
        s.core.seen(TAB);
        s.report("working");
        assert!(s.term().busy() && !s.term().waiting);
    }
    s.report("done");
    assert_eq!(s.pane().status, "idle");
    assert!(s.term().waiting && !s.term().busy());
    let agent = s.core.layout.tabs[TAB].agent.clone().unwrap();
    assert_eq!(agent.kind, "antigravity");
}

#[test]
fn the_login_it_looks_up_at_the_start_is_no_question() {
    let mut s = Stage::new(&[ID]);
    s.app = "antigravity";
    s.put(Some("antigravity"), "idle");
    s.report("blocked:kind=auth");
    assert_eq!(s.pane().status, "idle");
    assert!(!s.term().waiting);
    s.core.watch_agents(bus::now() + 6.0);
    assert_eq!(s.pane().status, "asking");
    assert!(s.term().waiting);
    s.core.seen(TAB);
    s.report("blocked:kind=permission");
    assert_eq!(s.pane().asks.as_deref(), Some("permission"));
    s.report("idle");
    assert_eq!(s.pane().status, "idle");
    assert!(!s.term().waiting);
}

#[test]
fn only_its_own_process_counts() {
    let mut s = Stage::new(&[ID]);
    s.app = "antigravity";
    s.report("working");
    assert_eq!(s.pane().status, "");
    s.put(Some("codex"), "idle");
    s.report("working");
    assert_eq!(s.pane().status, "idle");
}

#[test]
fn the_same_session_goes_on_after_a_restart() {
    let mut s = stage(&[ID]);
    works(&mut s);
    s.report("done");
    let mut term = Term::new();
    term.resume = true;
    s.core.terms.insert(TAB.into(), term);
    s.core.resume(TAB);
    let typed = s.term().written.borrow().clone();
    assert!(typed.contains("agy") && typed.contains("--conversation"));
    assert!(typed.contains(ONE) && typed.contains("AGY_CLI_OSC7501"));
}

#[test]
fn a_new_conversation_takes_the_place_of_the_old_one() {
    let mut s = stage(&[ID]);
    works(&mut s);
    s.report("done");
    let old = asked(bus::now() - 60.0, "Translate the menu");
    write_session(&home().unwrap(), ONE, None, &[old]);
    s.report("working");
    write(&s, TWO, &[]);
    s.look_until(|pane| pane.session_id.as_deref() == Some(TWO));
}

#[test]
fn a_full_one_goes_on_with_a_free_claude() {
    let mut s = stage(&[".claude", ".claude2", ID]);
    s.core
        .settings
        .account_names
        .insert(ID.into(), "Google work".into());
    s.uses(".claude", 100.0);
    s.uses(".claude2", 10.0);
    full(&mut s);
    assert_eq!(s.pane().status, "limit");
    let left = s.core.exhausted[ID] - bus::now();
    assert!((7100.0..7300.0).contains(&left), "{left}");
    s.shows("", PLACEHOLDER);
    assert_eq!(s.wait(4.0), "/exit\r");
    s.put(Some("antigravity"), "ended");
    let typed = s.wait(3.0);
    assert!(typed.contains("claude") && typed.contains(".claude2"));
    assert!(!typed.contains("--resume"));
    for part in [
        "You take over a task from an Antigravity agent",
        "Google work reached its usage limit",
        "Translate the menu",
        "the footer is open",
        "transcript.jsonl",
        "shop",
    ] {
        assert!(typed.contains(part), "{part} is missing in {typed}");
    }
    assert!(!typed.contains("USER_REQUEST"));
    assert_eq!(s.core.layout.tabs[TAB].account, ".claude2");
}

#[test]
fn a_full_one_that_offers_what_to_do_is_left_too() {
    let mut s = stage(&[".claude", ID]);
    works(&mut s);
    ends(
        &mut s,
        "blocked:kind=question",
        said(bus::now(), "ERROR_MESSAGE", FULL),
    );
    assert_eq!(s.pane().status, "limit");
    s.core
        .output(TAB, b"\x1b[2J\x1b[HQuota limit reached\r\n> 1. Wait");
    assert!(s.wait(2.5).starts_with('\x1b'));
    s.shows("", PLACEHOLDER);
    assert!(s.wait(12.0).contains("/exit\r"));
}

#[test]
fn a_turn_that_goes_on_after_the_limit_menu_is_no_longer_full() {
    let mut s = stage(&[".claude", ID]);
    s.uses(".claude", 100.0);
    works(&mut s);
    ends(
        &mut s,
        "blocked:kind=question",
        said(bus::now(), "ERROR_MESSAGE", FULL),
    );
    assert_eq!(s.pane().status, "limit");
    s.report("working");
    assert_eq!(s.pane().status, "working");
    ends(
        &mut s,
        "idle",
        said(bus::now(), "PLANNER_RESPONSE", "All done."),
    );
    assert_eq!(s.pane().status, "idle");
}

#[test]
fn an_unclear_error_counts_once_the_limits_say_so() {
    let busy = "RESOURCE_EXHAUSTED: Resource has been exhausted (e.g. check quota).";
    let mut s = stage(&[".claude", ID]);
    works(&mut s);
    ends(&mut s, "error", said(bus::now(), "ERROR_MESSAGE", busy));
    assert_eq!(s.pane().status, "idle");
    assert!(s.term().handover.is_none());
    s.uses(ID, 100.0);
    let usage = s.core.usage.by_account.get_mut(ID).unwrap();
    usage.fetched_at = Some((bus::now() + 1.0) * 1000.0);
    s.core.watch_agents(bus::now());
    assert_eq!(s.pane().status, "limit");
    assert!(s.term().handover.is_some());
}

#[test]
fn a_full_one_stays_when_nobody_is_free() {
    let mut s = stage(&[".claude", ID]);
    s.uses(".claude", 100.0);
    full(&mut s);
    assert_eq!(s.pane().status, "limit");
    assert!(s.term().handover.is_none());
    assert_eq!(s.wait(5.0), "");
}

#[test]
fn text_not_sent_holds_the_takeover() {
    for (above, input) in [
        ("", "half a sentence"),
        ("▸ and the footer (alt+m to send immediately)", PLACEHOLDER),
        (
            "",
            "\x1b[38;2;154;160;166mPress up to edit queued messages\x1b[0m",
        ),
    ] {
        let mut s = stage(&[".claude", ID]);
        s.shows(above, input);
        full(&mut s);
        assert!(s.term().handover.is_some());
        assert_eq!(s.wait(60.0), "", "{above}{input}");
        s.shows("", PLACEHOLDER);
        assert!(s.wait(5.0).contains("/exit"));
    }
}

#[test]
fn a_message_waits_while_it_asks() {
    let mut s = stage(&[ID]);
    s.report("working");
    s.report("blocked:kind=permission");
    let rule = "─".repeat(60);
    let asks = format!(
        "\x1b[2J\x1b[H{}\r\n> Translate the menu\r\n\r\nCommand\r\n{rule}\r\nAllow?\r\n> 1. Yes",
        "─".repeat(40)
    );
    s.core.output(TAB, asks.as_bytes());
    assert_eq!(s.term().screen.input_empty(), None);
    let long_ago = bus::now() - 60.0;
    let input = &mut s.core.terms.get_mut(TAB).unwrap().input;
    input.queue("[shellrunner] Hello", false, long_ago);
    assert_eq!(s.wait(3.0), "");
    s.report("done");
    s.shows("", PLACEHOLDER);
    assert_eq!(s.wait(1.0), "[shellrunner] Hello");
}

#[test]
fn a_full_claude_goes_on_with_it_where_the_user_allows_it() {
    let mut s = full_claude(ID, Some(true));
    assert_eq!(s.wait(4.0), "/exit\r");
    s.put(None, "ended");
    let typed = s.wait(3.0);
    for part in [
        "AGY_CLI_OSC7501",
        "agy ",
        "-i",
        "You take over a task from a Claude Code agent",
        "Fix the login",
        "The test is red.",
        "shop",
    ] {
        assert!(typed.contains(part), "{part} is missing in {typed}");
    }
    let left = s.pane();
    assert_eq!(left.kind.as_deref(), Some("antigravity"));
    assert_eq!(left.account, None);
    assert_eq!(left.task.as_deref(), Some("T1"));
    assert_eq!(s.core.layout.tabs[TAB].account, ID);
}

#[test]
fn a_full_claude_stays_unless_the_user_allows_it() {
    for takes_over in [None, Some(false)] {
        let mut s = full_claude(ID, takes_over);
        assert!(s.term().handover.is_none());
        assert_eq!(s.wait(5.0), "");
    }
}

#[test]
fn it_comes_after_every_claude_and_codex() {
    let mut s = Stage::new(&[".claude", ".claude2", ".codex", ID]);
    for id in [".codex", ID] {
        s.core.settings.takes_over.insert(id.into(), true);
        s.uses(id, 0.0);
    }
    s.uses(".claude2", 95.0);
    let next = |s: &Stage, from: &str| s.core.pick(from, bus::now(), true);
    assert_eq!(next(&s, ".claude").as_deref(), Some(".claude2"));
    s.uses(".claude2", 100.0);
    assert_eq!(next(&s, ".claude").as_deref(), Some(".codex"));
    s.uses(".codex", 100.0);
    assert_eq!(next(&s, ".claude").as_deref(), Some(ID));
    s.uses(ID, 100.0);
    assert_eq!(next(&s, ".claude"), None);
    assert_eq!(next(&s, ID).as_deref(), Some(".claude"));
}

#[test]
fn a_session_can_be_handed_to_it_by_name() {
    let mut s = Stage::new(&[".claude", ID]);
    let mut state = s.pane();
    state.pane = TAB.into();
    state.status = "idle".into();
    state.session_id = Some(ONE.into());
    s.core.bus.save_pane(&state).unwrap();
    hands_over(&mut s, "antigravity");
    assert_eq!(s.wait(4.0), "/exit\r");
    s.put(None, "ended");
    assert!(s.wait(3.0).contains("agy "));
}

/// Asks as the Claude desktop app to move the agent, which needs no yes of the user.
fn switched(s: &mut Stage, account: &str) -> Result<String, String> {
    let asked = json!({"action": "switch", "account": account, "caller": "desktop"});
    let said = s.core.switch_agent(TAB, &asked, false)?;
    Ok(said["note"].as_str().unwrap_or_default().to_string())
}

fn resting_claude() -> Stage {
    let mut s = Stage::new(&[".claude", ID]);
    s.put(None, "idle");
    let state = PaneState {
        session_id: Some(ONE.into()),
        ..s.pane()
    };
    s.core.bus.save_pane(&state).unwrap();
    s.core.layout.tabs.get_mut(TAB).unwrap().agent = Some(crate::model::Agent::default());
    s
}

#[test]
fn a_claude_moves_to_it_by_name_though_it_may_not_take_over() {
    let mut s = resting_claude();
    assert!(!s.core.settings.takes_over(ID));
    let said = switched(&mut s, "Antigravity").unwrap();
    assert!(said.contains("goes on on Antigravity now"), "{said}");
    assert_eq!(s.wait(4.0), "/exit\r");
    s.put(None, "ended");
    let typed = s.wait(3.0);
    assert!(typed.contains("agy ") && typed.contains("You take over a task"));
    assert_eq!(s.core.layout.tabs[TAB].account, ID);
}

#[test]
fn it_moves_to_a_named_claude_once_its_turn_is_over() {
    let mut s = stage(&[".claude", ".claude2", ID]);
    works(&mut s);
    let said = switched(&mut s, "Claude 2").unwrap();
    assert!(said.contains("once its turn has ended"), "{said}");
    s.shows("", PLACEHOLDER);
    assert_eq!(s.wait(1000.0), "");
    s.report("done");
    assert_eq!(s.wait(4.0), "/exit\r");
    s.put(Some("antigravity"), "ended");
    let typed = s.wait(3.0);
    assert!(typed.contains("claude") && typed.contains(".claude2"));
    assert!(!typed.contains("--resume"), "{typed}");
}

#[test]
fn a_move_that_cannot_work_is_refused_and_the_agent_stays() {
    let mut s = resting_claude();
    s.uses(ID, 100.0);
    let why = switched(&mut s, "Antigravity").unwrap_err();
    assert!(why.contains("at its usage limit") && why.contains("stays on"));
    s.uses(ID, 0.0);
    s.core.asleep.insert(TAB.into());
    let why = switched(&mut s, "Antigravity").unwrap_err();
    assert!(why.contains("It is asleep"), "{why}");
    assert!(s.term().handover.is_none());

    let mut s = stage(&[".claude", ID]);
    works(&mut s);
    let why = switched(&mut s, "Antigravity").unwrap_err();
    assert!(why.contains("already runs on Antigravity"), "{why}");
}

#[test]
fn a_task_does_not_start_on_it() {
    let s = Stage::new(&[".claude", ID]);
    let why = s.core.account_for("Antigravity").unwrap_err();
    assert!(why.contains("no Claude account called \"Antigravity\""));
    assert!(why.contains("Nothing was started."), "{why}");
}

#[test]
fn a_move_goes_on_after_an_interrupted_turn_or_question() {
    for state in ["working", "blocked:kind=permission"] {
        let mut s = stage(&[".claude", ".claude2", ID]);
        works(&mut s);
        s.report(state);
        switched(&mut s, "Claude 2").unwrap();
        s.shows("", PLACEHOLDER);
        assert_eq!(s.wait(60.0), "", "{state}");
        s.report("idle");
        assert_eq!(s.wait(4.0), "/exit\r", "{state}");
    }
}

#[test]
fn a_limit_before_the_move_goes_on_there_or_where_there_is_room() {
    for (filled, there) in [(false, ".claude2"), (true, ".claude3")] {
        let mut s = stage(&[".claude", ".claude2", ".claude3", ID]);
        s.uses(".claude", 100.0);
        s.uses(".claude3", 90.0);
        works(&mut s);
        switched(&mut s, "Claude 2").unwrap();
        assert_eq!(s.wait(60.0), "");
        if filled {
            s.uses(".claude2", 100.0);
        }
        ends(&mut s, "error", said(bus::now(), "ERROR_MESSAGE", FULL));
        assert_eq!(s.pane().status, "limit");
        s.shows("", PLACEHOLDER);
        assert_eq!(s.wait(4.0), "/exit\r");
        s.put(Some("antigravity"), "ended");
        let typed = s.wait(3.0);
        assert!(typed.contains(there), "{typed}");
        assert!(typed.contains("reached its usage limit"), "{typed}");
    }
}

#[test]
fn a_claude_at_its_limit_still_moves_to_it_as_asked() {
    let mut s = resting_claude();
    s.put(None, "working");
    switched(&mut s, "Antigravity").unwrap();
    assert_eq!(s.wait(60.0), "");
    s.put(None, "limit");
    let event = serde_json::to_value(s.pane()).unwrap();
    s.core.step_handover(TAB, bus::now());
    s.core.begin_handover(TAB, &event, true);
    assert_eq!(s.wait(4.0), "/exit\r");
    s.put(None, "ended");
    let typed = s.wait(3.0);
    assert!(typed.contains("agy ") && typed.contains("reached its usage limit"));
}
