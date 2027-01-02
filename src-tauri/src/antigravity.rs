//! Antigravity (`agy`), Google's agent CLI: its one account, its limits and its sessions. Its login
//! is never read; the limits come from its own `agy usage`.

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime};

use crate::bus;
use crate::codex::{from_end, same_folder, Found, Turn, TURN_WITHIN};
use crate::limits::{unix_time, Failure, Window};

/// The folder of the account in the user's folder, and its id.
pub const ID: &str = ".gemini";
/// How old its limits may be in the background. Each look starts the CLI, which takes it two
/// seconds and 0.4 of the processor.
pub const LIMITS_EVERY: f64 = 120.0;
/// Makes `agy` report its state in a terminal that does not answer its question for OSC 7501;
/// under Windows the answer never reaches it.
pub const REPORTS: &str = "AGY_CLI_OSC7501";
pub const NOT_SIGNED_IN: &str = "Not signed in – start agy once";

const PATIENCE: Duration = Duration::from_secs(30);
/// The server `agy` cannot do without.
const SERVER: (&str, u16) = ("oauth2.googleapis.com", 443);
/// How old the quota in its status line may be while it asks its model, in seconds: it reads the
/// quota about once a minute then, and not at all while it rests.
const QUOTA_AGE: f64 = 75.0;
/// How much of the end of the prompt history is read.
const HISTORY: u64 = 256 * 1024;

pub fn home() -> Option<PathBuf> {
    crate::paths::home().map(|h| h.join(ID))
}

fn data(home: &Path) -> PathBuf {
    home.join("antigravity-cli")
}

/// The model the user set in the CLI, by its name there, such as `Gemini Neon (High)`.
pub fn set_model() -> Option<String> {
    let text = std::fs::read_to_string(data(&home()?).join("settings.json")).ok()?;
    let settings: serde_json::Value = serde_json::from_str(&text).ok()?;
    settings["model"].as_str().map(str::to_owned)
}

/// The folder of the account once the CLI was started here and someone signed in.
pub fn account() -> Option<PathBuf> {
    home().filter(|h| is_set_up(h) && h.join("antigravity-unified-session").is_file())
}

/// Whether the CLI was ever started here.
pub fn is_set_up(home: &Path) -> bool {
    data(home).is_dir()
}

/// Where the MCP servers of all of Antigravity stand.
pub fn mcp_config(home: &Path) -> PathBuf {
    home.join("config").join("mcp_config.json")
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
pub struct StatusLimits {
    pub at: f64,
    pub windows: [Option<Window>; 2],
    /// Since when it has been in a turn.
    #[serde(default)]
    working_since: Option<f64>,
}

pub fn status_limits_path(bus: &Path, pane: &str) -> PathBuf {
    bus.join("antigravity-usage").join(format!("{pane}.json"))
}

/// Gives a session a status line that keeps the limits. One of the user is run by it and shows the
/// same as before; the built-in one stays beside it.
pub fn status_line(user: &Value, options: &mut Value) {
    let own = user.get("statusLine").filter(|own| own["enabled"] != false);
    let command = own.and_then(|own| own["command"].as_str());
    if own.is_some() && command.is_none_or(|c| c.trim().is_empty()) {
        return;
    }
    let helper = if cfg!(windows) {
        "%SHELLRUNNER_HELPER%"
    } else {
        "$SHELLRUNNER_HELPER"
    };
    let collector = format!("\"{helper}\" agent antigravity-limits");
    options["statusLine"] = match (own, command) {
        (Some(own), Some(command)) => {
            let mut line = own.clone();
            line["command"] = json!(format!("{collector} {}", BASE64.encode(command)));
            line
        }
        _ => json!({"type": "command", "command": collector, "stack_with_default": true}),
    };
}

/// Runs the user's own status line the way `agy` does, with what `agy` told it.
pub fn run_status_line(encoded: &str, told: &[u8]) -> i32 {
    let command = BASE64.decode(encoded).ok().map(String::from_utf8);
    let Some(Ok(command)) = command else {
        return 2;
    };
    let Ok(mut child) = in_shell(&command).stdin(Stdio::piped()).spawn() else {
        return 1;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(told);
    }
    child.wait().ok().and_then(|s| s.code()).unwrap_or(1)
}

#[cfg(windows)]
fn in_shell(command: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let home = crate::paths::home().unwrap_or_default();
    let command = match command.strip_prefix('~') {
        Some(rest) if rest.starts_with(['/', '\\']) => format!("{}{rest}", home.display()),
        _ => command.to_string(),
    };
    let mut cmd = crate::proc::command("cmd.exe");
    cmd.raw_arg(format!("/d /s /c \"{command}\""));
    cmd
}

#[cfg(unix)]
fn in_shell(command: &str) -> std::process::Command {
    let mut cmd = crate::proc::command("sh");
    cmd.args(["-c", command]);
    cmd
}

fn window(bucket: &Value) -> Option<Window> {
    let left = bucket["remaining_fraction"].as_f64()?;
    Some(Window {
        utilization: Some(((1.0 - left) * 100.0).clamp(0.0, 100.0)),
        resets_at: bucket["reset_time"].as_str().map(str::to_owned),
    })
}

fn status_windows(data: &Value) -> Option<[Option<Window>; 2]> {
    if data["product"] != "antigravity" {
        return None;
    }
    let quota = &data["quota"];
    let windows = ["gemini-5h", "gemini-weekly"].map(|id| {
        let bucket = &quota[id];
        (bucket["disabled"] != true)
            .then(|| window(bucket))
            .flatten()
    });
    windows.iter().any(Option::is_some).then_some(windows)
}

pub fn save_status_limits(bus_dir: &Path, pane: &str, data: &Value) {
    let Some(windows) = status_windows(data) else {
        return;
    };
    let path = status_limits_path(bus_dir, pane);
    let last = bus::read_json::<StatusLimits>(&path);
    let state = data["agent_state"].as_str().unwrap_or("");
    let next = next_status(last.as_ref(), windows, state, bus::now());
    if last.as_ref() != Some(&next) {
        let _ = bus::write_json(&path, &next);
    }
}

/// What to keep after another run of the status line. Values that stay the same count as read
/// again only while the agent asks its model.
fn next_status(
    last: Option<&StatusLimits>,
    windows: [Option<Window>; 2],
    state: &str,
    now: f64,
) -> StatusLimits {
    let working_since = matches!(state, "working" | "tool_use")
        .then(|| last.and_then(|l| l.working_since).unwrap_or(now));
    let at = match last.filter(|l| l.windows == windows) {
        None => now,
        Some(last) => {
            let read = now - QUOTA_AGE;
            let again = state == "working"
                && working_since.is_some_and(|since| since <= read)
                && read - last.at >= QUOTA_AGE / 5.0;
            if again {
                read
            } else {
                last.at
            }
        }
    };
    StatusLimits {
        at,
        windows,
        working_since,
    }
}

/// The 5-hour and the weekly limit of the Gemini models.
pub fn parse_usage(answer: &Value) -> Option<[Option<Window>; 2]> {
    let groups = answer["command"]["data"]["groups"].as_array()?;
    let bucket = |id: &str| {
        let mut all = groups
            .iter()
            .filter_map(|g| g["buckets"].as_array())
            .flatten();
        let bucket = all.find(|b| b["id"] == id)?;
        window(bucket)
    };
    Some([bucket("gemini-5h"), bucket("gemini-weekly")])
}

fn read_usage(ok: bool, out: &[u8], err: &[u8]) -> Result<[Option<Window>; 2], Failure> {
    let text = String::from_utf8_lossy(out);
    if !ok {
        let said = format!("{text}{}", String::from_utf8_lossy(err)).to_lowercase();
        let signed_out = said.contains("sign in") || said.contains("not signed in");
        return Err(if signed_out {
            NOT_SIGNED_IN.into()
        } else if about_a_limit(&said) {
            Failure::TooMany(None)
        } else {
            "agy usage failed".into()
        });
    }
    let answer: Value =
        serde_json::from_str(text.trim()).map_err(|_| "agy usage was not understood")?;
    parse_usage(&answer).ok_or_else(|| "agy usage was not understood".into())
}

/// Asks the CLI for the limits. That starts no conversation and uses none of them up. Without a
/// network it is not started, so that the next try need not wait as long as after a start.
pub async fn fetch_usage() -> Result<[Option<Window>; 2], Failure> {
    if cfg!(debug_assertions) && crate::paths::is_isolated() {
        let file = std::env::var_os("SHELLRUNNER_ANTIGRAVITY_USAGE");
        let text = file.and_then(|f| std::fs::read(f).ok());
        return read_usage(true, &text.ok_or(Failure::Unreachable)?, b"");
    }
    if !crate::renew::is_online(SERVER).await {
        return Err(Failure::Unreachable);
    }
    let program = tokio::task::spawn_blocking(|| crate::clis::program("antigravity"))
        .await
        .ok()
        .flatten()
        .ok_or("agy was not found")?;
    let mut command = crate::proc::command(program);
    // One file that it writes anew, instead of another one in the user's folder each time.
    let log = crate::paths::state_dir().join("antigravity-usage.log");
    command
        .arg("--log-file")
        .arg(log)
        .args(["usage", "--json"])
        .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
        .stdin(Stdio::null());
    if let Some(home) = crate::paths::home() {
        command.current_dir(home);
    }
    let mut command = tokio::process::Command::from(command);
    let answer = tokio::time::timeout(PATIENCE, command.kill_on_drop(true).output()).await;
    let out = answer
        .map_err(|_| "agy usage took too long")?
        .map_err(|_| "agy could not be started")?;
    read_usage(out.status.success(), &out.stdout, &out.stderr)
}

/// Whether an error says that the account is used up, not that Google is busy for the moment.
fn used_up(error: &str) -> bool {
    let error = error.to_lowercase();
    [
        "quota reached",
        "quota limit reached",
        "reached your quota",
        "quota_exhausted",
        "exhausted your quota",
        "credits balance is too low",
    ]
    .iter()
    .any(|said| error.contains(said))
}

/// Whether an error speaks of a limit without saying that the account is used up.
fn about_a_limit(error: &str) -> bool {
    let error = error.to_lowercase();
    ["resource_exhausted", "quota", "429", "rate limit"]
        .iter()
        .any(|said| error.contains(said))
}

/// The seconds in `Resets in 53h16m34s`.
fn resets_in(error: &str) -> Option<f64> {
    let lower = error.to_lowercase();
    let rest = &lower[lower.find("resets in ")? + "resets in ".len()..];
    let (mut total, mut number) = (0.0, String::new());
    for c in rest.chars() {
        let unit = match c {
            '0'..='9' => {
                number.push(c);
                continue;
            }
            ' ' if number.is_empty() => continue,
            'd' => 86_400.0,
            'h' => 3600.0,
            'm' => 60.0,
            's' => 1.0,
            _ => break,
        };
        let Ok(n) = number.parse::<f64>() else { break };
        total += n * unit;
        number.clear();
    }
    (total > 0.0).then_some(total)
}

fn turn_in(lines: &str) -> Option<Turn> {
    let mut turn: Option<Turn> = None;
    for line in lines.lines() {
        let Ok(step) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let at = step["created_at"].as_str().and_then(unix_time);
        if step["type"] == "USER_INPUT" {
            if step["source"] == "USER_EXPLICIT" {
                turn = at.map(|started| Turn {
                    started,
                    ..Turn::default()
                });
            }
            continue;
        }
        let Some(turn) = turn.as_mut() else { continue };
        let error = step["content"].as_str().unwrap_or("");
        let failed = step["type"] == "ERROR_MESSAGE";
        turn.limit = failed && used_up(error);
        turn.maybe_limit = failed && !turn.limit && about_a_limit(error);
        turn.until = at
            .filter(|_| turn.limit)
            .and_then(|at| Some(at + resets_in(error)?));
        let answered = step["type"] == "PLANNER_RESPONSE"
            && step["tool_calls"].as_array().is_none_or(Vec::is_empty);
        turn.ended = failed || answered;
    }
    turn
}

/// The latest turn of a session.
pub fn last_turn(transcript: &Path) -> Option<Turn> {
    from_end(transcript, turn_in)
}

fn transcript(home: &Path, id: &str) -> PathBuf {
    data(home)
        .join("brain")
        .join(id)
        .join(".system_generated")
        .join("logs")
        .join("transcript.jsonl")
}

/// The sessions of each folder, as the CLI notes them: the latest one per folder and those a prompt
/// was typed into.
fn folders(home: &Path) -> Vec<(String, String)> {
    let latest: Value = bus::read_json(&data(home).join("cache").join("last_conversations.json"))
        .unwrap_or_default();
    let mut out: Vec<(String, String)> = latest
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(folder, id)| Some((id.as_str()?.to_string(), folder.clone())))
        .collect();
    let mut end = Vec::new();
    if let Ok(mut file) = std::fs::File::open(data(home).join("history.jsonl")) {
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let _ = file.seek(SeekFrom::Start(len.saturating_sub(HISTORY)));
        let _ = file.read_to_end(&mut end);
    }
    out.extend(String::from_utf8_lossy(&end).lines().filter_map(|line| {
        let prompt: Value = serde_json::from_str(line).ok()?;
        let text = |key: &str| prompt[key].as_str().map(str::to_owned);
        Some((text("conversationId")?, text("workspace")?))
    }));
    out
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The sessions whose latest turn started in `cwd` at about `at`. One whose folder is not noted
/// counts too, so that it is not mistaken for another.
pub fn sessions_of_turn(home: &Path, cwd: &str, at: f64) -> Vec<Found> {
    let since = SystemTime::UNIX_EPOCH + Duration::from_secs_f64((at - 5.0).max(0.0));
    let folders = folders(home);
    let brain = std::fs::read_dir(data(home).join("brain"));
    brain
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            let path = transcript(home, &id);
            if !bus::valid_session_id(&id) || modified(&path)? < since {
                return None;
            }
            let mut noted = folders.iter().filter(|(of, _)| *of == id).peekable();
            let here = noted.peek().is_none() || noted.any(|(_, folder)| same_folder(folder, cwd));
            let started = last_turn(&path).filter(|_| here)?.started;
            let fits = started >= at.floor() - 1.0 && started <= at + TURN_WITHIN;
            fits.then(|| Found {
                id,
                path,
                home: home.to_path_buf(),
                started,
            })
        })
        .collect()
}

/// The latest session of `cwd`, if it was written since `since` and no terminal has it yet.
pub fn session_for(
    home: &Path,
    cwd: &str,
    since: f64,
    taken: &[String],
) -> Option<(String, PathBuf)> {
    let since = SystemTime::UNIX_EPOCH + Duration::from_secs_f64(since.max(0.0));
    let taken: HashSet<&String> = taken.iter().collect();
    folders(home)
        .into_iter()
        .filter(|(id, folder)| {
            bus::valid_session_id(id) && !taken.contains(id) && same_folder(folder, cwd)
        })
        .filter_map(|(id, _)| {
            let path = transcript(home, &id);
            Some((modified(&path).filter(|m| *m >= since)?, id, path))
        })
        .max_by_key(|(at, ..)| *at)
        .map(|(_, id, path)| (id, path))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// Writes what `agy` writes when a prompt starts a turn, with the steps that follow it.
    pub(crate) fn write_session(home: &Path, id: &str, folder: Option<&str>, steps: &[Value]) {
        let path = transcript(home, id);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text: Vec<String> = steps.iter().map(Value::to_string).collect();
        std::fs::write(&path, text.join("\n")).unwrap();
        if let Some(folder) = folder {
            let file = data(home).join("cache").join("last_conversations.json");
            let mut latest: Value = bus::read_json(&file).unwrap_or_else(|| json!({}));
            latest[folder] = json!(id);
            bus::write_json(&file, &latest).unwrap();
        }
    }

    pub(crate) fn asked(at: f64, prompt: &str) -> Value {
        json!({"step_index": 0, "source": "USER_EXPLICIT", "type": "USER_INPUT", "status": "DONE",
            "created_at": crate::codex::iso(at as i64),
            "content": format!("<USER_REQUEST>\n{prompt}\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nThe current local time is: now.\n</ADDITIONAL_METADATA>")})
    }

    pub(crate) fn said(at: f64, kind: &str, text: &str) -> Value {
        json!({"step_index": 1, "source": "MODEL", "type": kind, "status": "DONE",
            "created_at": crate::codex::iso(at as i64), "content": text})
    }

    const ONE: &str = "4e239735-23d9-4c07-8887-81641ee4a515";
    const TWO: &str = "55712caf-db10-4ed5-bcda-58006a300701";
    const AT: f64 = 1_765_065_600.0;

    struct Home(PathBuf);

    impl Home {
        fn new() -> Home {
            Home(std::env::temp_dir().join(format!("sr-agy-{}", bus::unique())))
        }

        fn of(&self, cwd: &str, at: f64) -> Vec<String> {
            let mut ids: Vec<String> = sessions_of_turn(&self.0, cwd, at)
                .into_iter()
                .map(|f| f.id)
                .collect();
            ids.sort();
            ids
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn every_session_gets_the_collector_and_keeps_the_users_status_line() {
        let with = |user: Value| {
            let mut options = json!({});
            status_line(&user, &mut options);
            options["statusLine"].take()
        };
        let off = json!({"type": "command", "command": "echo mine", "enabled": false});
        for user in [json!({}), json!({ "statusLine": off })] {
            let line = with(user);
            assert_eq!(line["stack_with_default"], true);
            let command = line["command"].as_str().unwrap();
            assert!(command.ends_with("agent antigravity-limits"));
        }
        let own = json!({"type": "command", "command": "echo mine", "padding": 1});
        let line = with(json!({ "statusLine": own }));
        assert_eq!(line["padding"], 1, "the rest stays the user's");
        assert!(line.get("stack_with_default").is_none());
        let command = line["command"].as_str().unwrap();
        let (_, encoded) = command.split_once("agent antigravity-limits ").unwrap();
        assert_eq!(BASE64.decode(encoded).unwrap(), b"echo mine");
        assert!(with(json!({"statusLine": false})).is_null());
    }

    #[test]
    fn unchanged_quota_counts_as_read_again_only_while_the_model_is_asked() {
        let windows = |used: f64| {
            let window = Window {
                utilization: Some(used),
                resets_at: None,
            };
            [Some(window), None]
        };
        let mut last = next_status(None, windows(10.0), "idle", 1000.0);
        let mut at = |used: f64, state: &str, now: f64| {
            last = next_status(Some(&last), windows(used), state, now);
            last.at
        };
        assert_eq!(at(10.0, "idle", 5000.0), 1000.0, "nobody asked Google");
        assert_eq!(at(10.0, "working", 5001.0), 1000.0, "not yet");
        assert_eq!(at(10.0, "tool_use", 5100.0), 1000.0, "a tool uses nothing");
        assert_eq!(at(10.0, "working", 5110.0), 5110.0 - QUOTA_AGE);
        assert_eq!(at(10.0, "working", 5111.0), 5110.0 - QUOTA_AGE);
        assert_eq!(at(11.0, "working", 5112.0), 5112.0);
        assert_eq!(at(11.0, "idle", 9000.0), 5112.0);
        assert_eq!(at(11.0, "working", 9001.0), 5112.0, "the next turn");
    }

    #[test]
    fn a_status_line_stores_only_changed_available_windows() {
        let root = std::env::temp_dir().join(format!("sr-quota-{}", bus::unique()));
        let path = status_limits_path(&root, "sample");
        let empty = json!({"product":"antigravity", "quota":{"gemini-weekly":{"disabled":true,"remaining_fraction":0.0}}});
        save_status_limits(&root, "sample", &empty);
        assert!(!path.exists());
        let data = json!({"product":"antigravity", "email":"example@example.org", "quota":{
            "gemini-5h":{"remaining_fraction":0.75, "reset_time":"2099-01-01T00:00:00Z"},
            "gemini-weekly":{"remaining_amount":20},
            "other":{"remaining_fraction":0.1}}});
        save_status_limits(&root, "sample", &data);
        let recorded = std::fs::read_to_string(&path).unwrap();
        let reading = serde_json::from_str::<StatusLimits>(&recorded).unwrap();
        assert_eq!(reading.windows[0].as_ref().unwrap().utilization, Some(25.0));
        assert!(reading.windows[1].is_none());
        assert!(!recorded.contains("example"));
        save_status_limits(&root, "sample", &data);
        assert_eq!(std::fs::read_to_string(path).unwrap(), recorded);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_limits_are_those_of_the_gemini_models() {
        let bucket = |id: &str, left: Value| json!({"id": id, "remaining_fraction": left, "reset_time": "2026-01-08T00:00:00Z"});
        let answer = json!({"status": "SUCCESS", "command": {"name": "usage", "data": {"groups": [
            {"name": "Claude and GPT models", "buckets": [bucket("3p-weekly", json!(0)), bucket("3p-5h", json!(0))]},
            {"name": "Gemini Models", "buckets": [bucket("gemini-weekly", json!(0.75)), bucket("gemini-5h", json!(0))]},
        ]}}});
        let [five, week] = read_usage(true, answer.to_string().as_bytes(), b"").unwrap();
        assert_eq!(five.unwrap().utilization, Some(100.0));
        let week = week.unwrap();
        assert_eq!(week.utilization, Some(25.0));
        assert_eq!(week.resets_at.as_deref(), Some("2026-01-08T00:00:00Z"));
        let open = json!({"command": {"data": {"groups": [{"buckets": [{"id": "gemini-5h"}]}]}}});
        assert_eq!(parse_usage(&open), Some([None, None]));
    }

    #[test]
    fn an_answer_without_limits_is_an_error() {
        let signed_out = b"Error: Please sign in to view account usage. Launch the CLI without arguments to sign in.";
        assert_eq!(
            read_usage(false, b"", signed_out),
            Err(NOT_SIGNED_IN.into())
        );
        assert_eq!(
            read_usage(false, b"", b"boom"),
            Err("agy usage failed".into())
        );
        assert!(read_usage(true, b"what?", b"").is_err());
        assert!(read_usage(true, b"{}", b"").is_err());
    }

    #[test]
    fn a_used_up_account_is_told_from_a_busy_google() {
        for full in [
            "RESOURCE_EXHAUSTED (code 429): Individual quota reached. Resets in 53h16m34s.",
            "Third-party quota reached.",
            "You've reached your quota limit.",
            "Your AI credits balance is too low to continue.",
        ] {
            assert!(used_up(full), "{full}");
        }
        for passing in [
            "RESOURCE_EXHAUSTED (code 429): Resource has been exhausted (e.g. check quota).",
            "Agent execution terminated due to error.",
            "The model is overloaded.",
        ] {
            assert!(!used_up(passing), "{passing}");
        }
        assert!(about_a_limit(
            "Resource has been exhausted (e.g. check quota)."
        ));
        assert!(!about_a_limit("The model is overloaded."));
        assert_eq!(
            resets_in("Resets in 53h16m34s."),
            Some(53.0 * 3600.0 + 994.0)
        );
        assert_eq!(resets_in("resets in 2d 3h"), Some(183_600.0));
        assert_eq!(resets_in("Resets in a while"), None);
        assert_eq!(resets_in("Quota reached"), None);
    }

    #[test]
    fn a_turn_ends_with_an_answer_or_an_error() {
        let turn = |steps: &[Value]| {
            let text: Vec<String> = steps.iter().map(Value::to_string).collect();
            turn_in(&text.join("\n")).unwrap()
        };
        let start = asked(AT, "Translate the menu");
        assert!(!turn(std::slice::from_ref(&start)).ended);
        let mut call = said(AT + 1.0, "PLANNER_RESPONSE", "");
        call["tool_calls"] = json!([{"name": "run_command"}]);
        assert!(!turn(&[start.clone(), call.clone()]).ended);
        let done = turn(&[
            start.clone(),
            call,
            said(AT + 2.0, "PLANNER_RESPONSE", "OK"),
        ]);
        assert!(done.ended && !done.limit && !done.maybe_limit);
        assert_eq!(done.started, AT);
        let error = "Individual quota reached. Resets in 1h0m0s.";
        let full = turn(&[start.clone(), said(AT + 2.0, "ERROR_MESSAGE", error)]);
        assert!(full.ended && full.limit && !full.maybe_limit);
        let busy = "RESOURCE_EXHAUSTED: Resource has been exhausted.";
        let open = turn(&[start.clone(), said(AT + 2.0, "ERROR_MESSAGE", busy)]);
        assert!(open.ended && !open.limit && open.maybe_limit);
        assert_eq!(full.until, Some(AT + 3602.0));
        let next = turn(&[
            start,
            said(AT + 2.0, "ERROR_MESSAGE", error),
            asked(AT + 9.0, "Go on"),
        ]);
        assert!(!next.ended && !next.limit && next.until.is_none());
    }

    #[test]
    fn a_turn_finds_the_session_of_its_folder_and_time() {
        let h = Home::new();
        write_session(&h.0, ONE, Some(r"c:\work\shop"), &[asked(AT, "One")]);
        write_session(&h.0, TWO, Some(r"c:\work\blog"), &[asked(AT, "Two")]);
        assert_eq!(h.of("C:/work/shop/", AT + 0.4), [ONE]);
        assert_eq!(h.of(r"C:\work\blog", AT), [TWO]);
        assert!(h.of(r"C:\work", AT).is_empty());
        assert!(h.of(r"C:\work\shop", AT + 5.0).is_empty(), "an older turn");
        let taken = [ONE.to_string()];
        assert!(session_for(&h.0, r"C:\work\shop", AT, &taken).is_none());
        let found = session_for(&h.0, r"C:\work\shop", AT, &[]).unwrap();
        assert_eq!(found.0, ONE);
        assert!(session_for(&h.0, r"C:\work\shop", bus::now() + 60.0, &[]).is_none());
    }

    #[test]
    fn two_sessions_of_one_folder_and_second_are_both_named() {
        let h = Home::new();
        write_session(&h.0, ONE, Some("/work/shop"), &[asked(AT, "One")]);
        write_session(&h.0, TWO, Some("/work/shop"), &[asked(AT, "Two")]);
        assert_eq!(h.of("/work/shop", AT), [ONE, TWO]);
        let typed = |folder: &str| {
            json!({"display": "One", "workspace": folder, "conversationId": ONE}).to_string()
        };
        std::fs::write(data(&h.0).join("history.jsonl"), typed("/work/blog")).unwrap();
        assert_eq!(h.of("/work/shop", AT), [TWO]);
        std::fs::write(data(&h.0).join("history.jsonl"), typed("/work/shop")).unwrap();
        assert_eq!(h.of("/work/shop", AT), [ONE, TWO]);
    }
}
