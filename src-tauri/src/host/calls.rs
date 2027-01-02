//! Tool calls Claude Code itself holds, an open permission prompt or a block by auto mode, which
//! the user answers in shellrunner's window or on the phone. Kept in memory only: the hooks that
//! wait report their calls again to a host that does not know them.

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

use super::Core;
use crate::bus;

/// A hook that has not asked for this long is gone.
const STALE: Duration = Duration::from_secs(10);
/// Seconds after which a prompt is drawn, counted from the start of its hook.
const DRAWN: f64 = 3.0;
/// The longest call shown in full; a longer one gets no yes here.
const SHOWN: usize = 20_000;
/// Answered calls that are remembered.
const KEPT: usize = 200;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Prompt,
    Blocked,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Open,
    /// The user said yes; the call has not run yet.
    Allowed,
    Denied,
    /// Ran, or was answered in the terminal.
    Done,
}

pub(super) struct Call {
    id: String,
    tab: String,
    session: String,
    kind: Kind,
    /// Names the call: tool, input and folder.
    key: String,
    tool: String,
    /// The input as the agent has to repeat it.
    input: String,
    shown: String,
    /// Too long to be shown in full.
    cut: bool,
    cwd: String,
    /// What the agent says the call is for.
    about: String,
    /// Why auto mode blocked it.
    reason: String,
    at: f64,
    state: State,
    /// When its hook last asked; none once that hook can no longer reach the agent.
    polled: Option<Instant>,
    /// Boxes in a row that were seen instead of the prompt.
    boxed: u8,
    /// Whether the agent has the user's answer.
    told: bool,
}

impl Call {
    fn hook_waits(&self) -> bool {
        self.polled.is_some_and(|at| at.elapsed() < STALE)
    }

    /// What the agent of a blocked call reads once the user answered.
    fn answer(&self) -> String {
        if self.state == State::Denied {
            return format!(
                "The user said no in shellrunner to the call that auto mode blocked: {}\nDo not run it or anything that does the same.",
                self.shown
            );
        }
        format!(
            "The user said yes in shellrunner: the call that auto mode blocked may run once. Make that call again now, unchanged; there is nothing to look up first.\nTool: {}\nInput: {}\nFolder: {}\nshellrunner lets exactly this call through once. If it has run since, do not run it again.",
            self.tool, self.input, self.cwd
        )
    }
}

fn sorted(v: &Value) -> Value {
    match v {
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            let fields = keys.into_iter().map(|k| (k.clone(), sorted(&o[k])));
            Value::Object(fields.collect::<Map<_, _>>())
        }
        Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

/// Whether the terminal has moved on to another conversation than the one of this session.
fn past(bus: &bus::Bus, tab: &str, session: &str) -> bool {
    let now = bus.pane(tab).and_then(|p| p.session_id);
    !session.is_empty() && now.is_some_and(|s| s != session)
}

fn shell(tool: &str) -> bool {
    matches!(tool, "Bash" | "PowerShell")
}

/// The input without what an agent words anew each time it runs the same command. Every other
/// tool keeps all of its input, where a description is content.
fn bare(tool: &str, input: &Value) -> Value {
    let mut input = input.clone();
    if let Some(o) = input.as_object_mut().filter(|_| shell(tool)) {
        o.remove("description");
        o.remove("timeout");
    }
    sorted(&input)
}

/// Names one call: the same tool with the same input in the same folder.
fn key_of(tool: &str, input: &Value, cwd: &str) -> String {
    let call = json!([tool, bare(tool, input), cwd]).to_string();
    Sha256::digest(call.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Format characters, line and paragraph separators and the other code points that show nothing.
fn invisible(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}' | '\u{70f}'
        | '\u{890}'..='\u{891}' | '\u{8e2}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{110bd}' | '\u{110cd}'
        | '\u{13430}'..='\u{1343f}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}'
        | '\u{34f}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{ffa0}'
        | '\u{fff0}'..='\u{fff8}' | '\u{e0000}'..='\u{e0fff}')
}

/// Writes out the characters that do not show, that look like a space or that reorder what follows.
fn visible(s: &str) -> String {
    let mut out = String::new();
    for c in s.replace("\r\n", "\n").chars() {
        let plain = matches!(c, ' ' | '\n' | '\t');
        let blank = c.is_whitespace() || c == '\u{2800}';
        if !plain && (c.is_control() || blank || invisible(c)) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

/// A name or a folder as one line that hides nothing.
fn line(s: &str) -> String {
    visible(s).replace('\n', "\\n").replace('\t', "\\t")
}

/// The call as the user reads it, and whether it is too long to be shown in full.
fn shown(tool: &str, input: &Value) -> (String, bool) {
    let mut rest = bare(tool, input);
    let command = rest
        .as_object_mut()
        .filter(|o| shell(tool) && o.get("command").is_some_and(Value::is_string))
        .and_then(|o| {
            let command = o.remove("command")?;
            o.retain(|_, v| !v.is_null() && v != &json!(false));
            Some(command.as_str()?.to_string())
        });
    let all = match command {
        Some(command) if rest.as_object().is_none_or(Map::is_empty) => visible(&command),
        Some(command) => visible(&format!("{command}\nwith {rest}")),
        None => visible(&format!(
            "{tool} {}",
            serde_json::to_string_pretty(&rest).unwrap_or_default()
        )),
    };
    match all.char_indices().nth(SHOWN) {
        Some((end, _)) => (format!("{}…", &all[..end]), true),
        None => (all, false),
    }
}

fn short(v: &Value, longest: usize) -> String {
    visible(v.as_str().unwrap_or("").trim())
        .chars()
        .take(longest)
        .collect()
}

/// Whether a block can be lifted: a denial without a verdict is none, and Claude Code holds the
/// rule against data exfiltration also when the user asks for the call.
fn liftable(reason: &str) -> bool {
    let reason = reason.to_lowercase();
    !reason.contains("auto mode could not evaluate")
        && !reason.contains("classifier unavailable")
        && !reason.contains("data exfiltration")
}

impl Core {
    /// What the hooks of a Claude session ask; the terminal is the one the hook runs in.
    pub(super) fn call_hook(
        &mut self,
        client: u64,
        method: &str,
        p: &Value,
    ) -> Result<Value, String> {
        let tab = self
            .caller(client, p["pane"].as_str().unwrap_or(""))
            .filter(|tab| self.layout.tabs.contains_key(tab))
            .ok_or("Only an agent in a shellrunner terminal asks here.")?;
        let session = p["session"].as_str().unwrap_or("");
        Ok(match method {
            "calls.prompt" | "calls.blocked" if past(&self.bus, &tab, session) => json!({}),
            "calls.prompt" => json!({"id": self.hold_call(&tab, Kind::Prompt, p)}),
            "calls.blocked" => self.call_blocked(&tab, p),
            "calls.wait" => self.call_wait(&tab, p["id"].as_str().unwrap_or("")),
            _ => json!({"allow": self.call_passes(&tab, p)}),
        })
    }

    fn hold_call(&mut self, tab: &str, kind: Kind, p: &Value) -> String {
        let tool = p["tool"].as_str().unwrap_or("");
        let cwd = p["cwd"].as_str().unwrap_or("");
        let (shown, cut) = shown(tool, &p["input"]);
        let id = bus::unique();
        self.calls.push(Call {
            id: id.clone(),
            tab: tab.into(),
            session: p["session"].as_str().unwrap_or("").into(),
            kind,
            key: key_of(tool, &p["input"], cwd),
            tool: tool.into(),
            input: bare(tool, &p["input"]).to_string(),
            shown,
            cut,
            cwd: cwd.into(),
            about: short(&p["input"]["description"], 300),
            reason: short(&p["reason"], 1000),
            at: bus::now(),
            state: State::Open,
            polled: Some(Instant::now()),
            boxed: 0,
            told: false,
        });
        self.calls_changed();
        id
    }

    /// Auto mode blocked a call: it waits for the user unless it does already or got a no.
    fn call_blocked(&mut self, tab: &str, p: &Value) -> Value {
        if !liftable(p["reason"].as_str().unwrap_or("")) {
            return json!({});
        }
        let tool = p["tool"].as_str().unwrap_or("");
        let key = key_of(tool, &p["input"], p["cwd"].as_str().unwrap_or(""));
        let session = p["session"].as_str().unwrap_or("");
        let known = self.calls.iter_mut().find(|c| {
            c.kind == Kind::Blocked
                && c.tab == tab
                && c.session == session
                && c.key == key
                && matches!(c.state, State::Open | State::Denied)
        });
        match known {
            Some(c) if c.state == State::Denied || c.hook_waits() => json!({}),
            Some(c) => {
                c.polled = Some(Instant::now());
                json!({"id": c.id})
            }
            None => {
                let id = self.hold_call(tab, Kind::Blocked, p);
                if !self.watched(tab) {
                    let name = self.workspace_name_of(tab).unwrap_or_default();
                    self.notify(
                        Some(tab),
                        "Auto mode blocked a call",
                        &format!("{name}: {tool}"),
                    );
                }
                json!({"id": id})
            }
        }
    }

    /// The hook at a prompt or a block asks whether the user answered.
    fn call_wait(&mut self, tab: &str, id: &str) -> Value {
        let term = self.terms.get(tab);
        let box_shows = term.is_some_and(|t| {
            t.screen.input_empty().is_some()
                && crate::chat::question(&t.screen.rows_text()).is_none()
        });
        let Some(c) = self.calls.iter_mut().find(|c| c.id == id && c.tab == tab) else {
            return json!({"decision": "unknown"});
        };
        if c.polled.is_none() {
            return json!({"decision": "gone"});
        }
        c.polled = Some(Instant::now());
        let decision = match (c.kind, c.state) {
            (Kind::Prompt, State::Open) => {
                let answered = box_shows && bus::now() - c.at > DRAWN;
                c.boxed = if answered { c.boxed + 1 } else { 0 };
                if c.boxed < 2 {
                    return json!({"decision": "waiting"});
                }
                c.state = State::Done;
                "gone"
            }
            (Kind::Prompt, State::Allowed) => {
                c.state = State::Done;
                "allow"
            }
            (Kind::Prompt, State::Done) => "gone",
            (Kind::Blocked, State::Open) => return json!({"decision": "waiting"}),
            // The call may already have passed by the time its hook hears of the yes.
            (Kind::Blocked, State::Allowed | State::Done) => "allow",
            (_, State::Denied) => "deny",
        };
        c.told = true;
        let text = match c.kind {
            Kind::Prompt => "The user said no in shellrunner.".into(),
            Kind::Blocked => c.answer(),
        };
        if c.kind == Kind::Prompt && decision != "gone" {
            self.answered(tab);
        }
        self.calls_changed();
        json!({"decision": decision, "text": text})
    }

    /// Before a tool runs: a blocked call the user said yes to passes once.
    fn call_passes(&mut self, tab: &str, p: &Value) -> bool {
        let tool = p["tool"].as_str().unwrap_or("");
        let key = key_of(tool, &p["input"], p["cwd"].as_str().unwrap_or(""));
        let session = p["session"].as_str().unwrap_or("");
        let allowed = self.calls.iter_mut().find(|c| {
            c.kind == Kind::Blocked
                && c.state == State::Allowed
                && c.tab == tab
                && c.session == session
                && c.key == key
        });
        let Some(c) = allowed else {
            return false;
        };
        c.state = State::Done;
        self.calls_changed();
        true
    }

    /// The user's yes or no to a call. Who asks is checked before, by `decides`.
    pub(super) fn decide_call(&mut self, id: &str, yes: bool) -> Result<Value, String> {
        let c = self
            .calls
            .iter_mut()
            .find(|c| c.id == id && c.state == State::Open)
            .ok_or("This call no longer waits for an answer.")?;
        if c.kind == Kind::Prompt && !c.hook_waits() {
            c.state = State::Done;
            self.calls_changed();
            return Err("This call no longer waits for an answer.".into());
        }
        if yes && c.cut {
            return Err(
                "This call is too long to be shown in full, so it can only be allowed in the terminal."
                    .into(),
            );
        }
        c.state = if yes { State::Allowed } else { State::Denied };
        self.calls_changed();
        Ok(Value::Null)
    }

    /// Drops prompts whose hook ended, as they were answered in the terminal, and calls of a
    /// conversation that is over, and tells an agent the user's answer when no hook is left to do it.
    pub(super) fn watch_calls(&mut self) {
        let mut untold = Vec::new();
        let before = self.calls.len();
        let bus = &self.bus;
        self.calls.retain(|c| !past(bus, &c.tab, &c.session));
        let mut changed = self.calls.len() != before;
        for c in self.calls.iter_mut().filter(|c| !c.hook_waits()) {
            match (c.kind, c.state) {
                (Kind::Prompt, State::Open | State::Allowed) => {
                    c.state = State::Done;
                    changed = true;
                }
                (Kind::Blocked, State::Allowed | State::Denied) if !c.told => {
                    c.told = true;
                    untold.push((c.tab.clone(), c.answer()));
                }
                _ => {}
            }
        }
        for (tab, text) in untold {
            self.tell_agent(&tab, &text);
        }
        if changed {
            self.calls_changed();
        }
    }

    /// The Claude of a terminal is started anew with its session: hooks of the old one wake nobody.
    pub(super) fn unhook_calls(&mut self, tab: &str) {
        for c in self.calls.iter_mut().filter(|c| c.tab == tab) {
            c.polled = None;
        }
    }

    /// The agent of a terminal is gone, and with it every call it waited for.
    pub(super) fn drop_calls(&mut self, tab: &str) {
        self.calls.retain(|c| c.tab != tab);
        let _ = self.bus.set_pass(tab, false);
        self.state_dirty = true;
    }

    pub(super) fn holds_call(&self, tab: &str) -> bool {
        self.calls
            .iter()
            .any(|c| c.tab == tab && matches!(c.state, State::Open | State::Allowed))
    }

    /// The tool of the call in `tab` that waits for the user, and since when it does.
    pub(super) fn open_call(&self, tab: &str) -> Option<(String, f64)> {
        let mut open = self.calls.iter();
        let call = open.find(|c| c.tab == tab && c.state == State::Open)?;
        Some((line(&call.tool), call.at))
    }

    fn calls_changed(&mut self) {
        let closed = |c: &Call| matches!(c.state, State::Denied | State::Done);
        let mut over = self
            .calls
            .iter()
            .filter(|c| closed(c))
            .count()
            .saturating_sub(KEPT);
        self.calls.retain(|c| {
            let drop = over > 0 && closed(c);
            over -= usize::from(drop);
            !drop
        });
        for tab in self.layout.tabs.keys() {
            let passes = self
                .calls
                .iter()
                .any(|c| &c.tab == tab && c.kind == Kind::Blocked && c.state == State::Allowed);
            let _ = self.bus.set_pass(tab, passes);
        }
        self.state_dirty = true;
    }

    /// Whether the agent of a terminal stands still until the user allows or denies a call.
    pub(super) fn holds_a_prompt(&self, tab: &str) -> bool {
        let open = |c: &Call| c.kind == Kind::Prompt && c.state == State::Open;
        self.calls.iter().any(|c| c.tab == tab && open(c))
    }

    /// The calls that wait for the user, as the window and the phone show them.
    pub(super) fn calls_state(&self) -> Value {
        self.calls
            .iter()
            .filter(|c| c.state == State::Open)
            .map(|c| {
                json!({
                    "id": c.id,
                    "tab": c.tab,
                    "workspace": line(&self.workspace_name_of(&c.tab).unwrap_or_default()),
                    "kind": if c.kind == Kind::Prompt { "prompt" } else { "blocked" },
                    "tool": line(&c.tool),
                    "call": c.shown,
                    "cut": c.cut,
                    "cwd": line(&c.cwd),
                    "about": c.about,
                    "reason": c.reason,
                    "at": c.at,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_is_the_same_only_with_the_same_tool_input_and_folder() {
        let bash = |input: Value| key_of("Bash", &input, "a");
        let first = bash(json!({"command": "git push -f", "description": "a"}));
        assert_eq!(
            first,
            bash(json!({"description": "b", "timeout": 5, "command": "git push -f"}))
        );
        for other in [
            json!({"command": "git push -f "}),
            json!({"command": "git push -f", "run_in_background": true}),
            json!({"command": "git push -f", "dangerouslyDisableSandbox": true}),
        ] {
            assert_ne!(first, bash(other));
        }
        let push = json!({"command": "git push -f"});
        assert_ne!(first, key_of("PowerShell", &push, "a"));
        assert_ne!(first, key_of("Bash", &push, "b"));
        let issue = |d: &str| key_of("mcp__x__create", &json!({"description": d}), "a");
        assert_ne!(issue("one"), issue("two"));
        let nested = |v: Value| key_of("mcp__x__create", &v, "a");
        assert_eq!(
            nested(json!({"a": {"b": 1, "c": 2}})),
            nested(json!({"a": {"c": 2, "b": 1}}))
        );
    }

    #[test]
    fn what_is_approved_is_what_is_shown() {
        assert_eq!(
            shown("Bash", &json!({"command": "echo a\u{202e}b\r\nls"})).0,
            "echo a\\u{202e}b\nls"
        );
        let (more, _) = shown(
            "Bash",
            &json!({"command": "ls", "run_in_background": true, "timeout": 5, "other": false}),
        );
        assert_eq!(more, "ls\nwith {\"run_in_background\":true}");
        let (text, cut) = shown("Write", &json!({"file_path": "a", "content": "x"}));
        assert!(text.starts_with("Write {") && text.contains("file_path") && !cut);
        assert!(shown("Bash", &json!({})).0.starts_with("Bash"));
        let long = "x".repeat(SHOWN + 1);
        assert!(shown("Bash", &json!({"command": long})).1);
    }

    #[test]
    fn no_invisible_character_reaches_the_user_unwritten() {
        for c in [
            '\u{ad}',
            '\u{61c}',
            '\u{180e}',
            '\u{200d}',
            '\u{2028}',
            '\u{202e}',
            '\u{2066}',
            '\u{feff}',
            '\u{e0041}',
            '\u{85}',
            '\u{3164}',
            '\u{115f}',
            '\u{34f}',
            '\u{17b4}',
            '\u{fe0f}',
            '\u{fff0}',
            '\u{e0100}',
            '\u{a0}',
            '\u{3000}',
            '\u{2800}',
        ] {
            let shown = visible(&format!("a{c}b"));
            assert!(shown.starts_with('a') && shown.ends_with('b'), "{c:?}");
            assert!(shown.contains("\\u{"), "{c:?} shown as {shown:?}");
        }
        assert_eq!(line("C:/a\n\tb\u{202e}"), "C:/a\\n\\tb\\u{202e}");
        assert_eq!(visible("Grüße 👍\n\tok"), "Grüße 👍\n\tok");
    }

    #[test]
    fn only_a_block_with_a_verdict_the_user_may_lift_is_offered() {
        assert!(liftable("[Git Destructive]") && liftable("Blocked by classifier"));
        for none in [
            "[Data Exfiltration]",
            "Classifier unavailable",
            "Auto mode could not evaluate this action and is blocking it for safety",
        ] {
            assert!(!liftable(none), "{none}");
        }
    }
}
