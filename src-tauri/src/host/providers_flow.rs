//! Codex and Antigravity agents that another agent started: their account, and the options they
//! keep after a restart or a takeover.

use serde_json::json;

use super::antigravity_flow::{full, works, PLACEHOLDER};
use super::codex_flow::{full_claude, Stage, TAB};
use super::*;
use crate::antigravity::ID;
use crate::bus::PaneState;

const SHELLRUNNER: &str = "[mcp_servers.shellrunner]\ncommand = 'x'\n";

fn write(home: &str, file: &str, text: &str) {
    let file = crate::paths::home().unwrap().join(home).join(file);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

/// Makes the agent of the terminal one that another agent started with a model of its own.
fn handed_out(s: &Stage, model: &str) {
    let kind = s.pane().kind;
    let state = PaneState {
        starter: Some("lead".into()),
        profile: Some("lite".into()),
        model: Some(model.into()),
        chosen_for: kind,
        ..s.pane()
    };
    s.core.bus.save_pane(&state).unwrap();
}

fn antigravity(accounts: &[&str]) -> Stage {
    let mut s = Stage::new(accounts);
    s.app = "antigravity";
    s.put(Some("antigravity"), "idle");
    s.report("idle");
    let servers = json!({"mcpServers": {"shellrunner": {}, "mail": {}}});
    write(ID, "config/mcp_config.json", &servers.to_string());
    s
}

fn resumed(s: &mut Stage) -> String {
    let mut term = Term::new();
    term.resume = true;
    s.core.terms.insert(TAB.into(), term);
    s.core.resume(TAB);
    let typed = s.term().written.borrow().clone();
    typed
}

#[test]
fn a_restart_keeps_the_options_of_an_agent_that_was_started_and_leaves_the_users_own_alone() {
    let mut s = antigravity(&[ID]);
    works(&mut s);
    s.report("done");
    let own = resumed(&mut s);
    assert!(
        own.contains("--conversation") && !own.contains("--mode"),
        "{own}"
    );
    handed_out(&s, "gemini-carbon");
    let held = resumed(&mut s);
    for part in [
        "--conversation",
        "--mode",
        "auto",
        "--settings",
        "gemini-carbon",
    ] {
        assert!(held.contains(part), "{part} is missing in {held}");
    }
}

#[test]
fn a_claude_that_takes_over_stays_light_and_in_auto_mode_without_the_model() {
    let mut s = antigravity(&[".claude", ID]);
    handed_out(&s, "gemini-carbon");
    full(&mut s);
    s.shows("", PLACEHOLDER);
    assert_eq!(s.wait(4.0), "/exit\r");
    s.put(Some("antigravity"), "ended");
    let typed = s.wait(3.0);
    for part in [
        "claude",
        "--permission-mode",
        "--strict-mcp-config",
        "--tools",
    ] {
        assert!(typed.contains(part), "{part} is missing in {typed}");
    }
    assert!(!typed.contains("gemini-carbon"), "{typed}");
}

#[test]
fn a_codex_that_takes_over_a_task_starts_like_one_that_was_handed_out() {
    let mut s = full_claude(".codex", Some(true));
    write(
        ".codex",
        "config.toml",
        &format!("sandbox_mode = 'danger-full-access'\n{SHELLRUNNER}"),
    );
    let state = PaneState {
        model: Some("opus".into()),
        ..s.pane()
    };
    s.core.bus.save_pane(&state).unwrap();
    s.shows("", "");
    let mut typed = s.wait(4.0);
    s.put(None, "ended");
    typed.push_str(&s.wait(3.0));
    for part in ["codex", "--no-daemon", "--disable"] {
        assert!(typed.contains(part), "{part} is missing in {typed}");
    }
    assert!(
        !typed.contains("opus") && !typed.contains("sandbox"),
        "{typed}"
    );
}

#[test]
fn an_account_with_room_is_taken_and_a_full_or_reserved_one_only_by_its_name() {
    let mut s = Stage::new(&[".claude", ".codex", ".codex2"]);
    let of = |s: &Stage, name: &str| s.core.account_with("codex", name);
    s.uses(".codex", 60.0);
    s.uses(".codex2", 20.0);
    assert_eq!(of(&s, ""), Ok(".codex2".into()));
    s.core.settings.main_account = ".codex2".into();
    assert_eq!(of(&s, ""), Ok(".codex".into()), "the main one comes last");
    s.uses(".codex", 100.0);
    s.uses(".codex2", 99.0);
    let why = of(&s, "").unwrap_err();
    assert!(
        why.contains("as a reserve") && why.contains("Nothing was started"),
        "{why}"
    );
    let named = s.core.settings.name_of(".codex2");
    assert_eq!(of(&s, &named), Ok(".codex2".into()));
    s.uses(".codex2", 100.0);
    let why = of(&s, "").unwrap_err();
    assert!(why.contains("usage limit"), "{why}");
    let named = s.core.settings.name_of(".codex");
    assert!(of(&s, &named).is_err());
}

#[test]
fn a_message_for_an_agent_that_is_still_starting_waits_for_it() {
    let mut s = Stage::new(&[".codex"]);
    s.put(Some("codex"), "ended");
    s.core.terms.get_mut(TAB).unwrap().starting = true;
    s.core.tell_agent(TAB, "one more thing");
    s.core.bus_events();
    s.core.deliver_held();
    assert_eq!(s.core.held_events.len(), 1);
    s.put(Some("codex"), "idle");
    s.core.watch_agents(bus::now());
    assert!(!s.term().starting);
    s.core.deliver_held();
    assert!(s.core.held_events.is_empty());
}
