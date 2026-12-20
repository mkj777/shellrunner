//! Claude Code's own permission dialogs and auto mode blocks, on the same list as the approvals.

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

use super::approvals::{command_text, same, text, Approval, BLOCKED, PROMPT};
use super::Core;
use crate::{bus, levels};

/// A hook that has not asked for this long is gone.
const STALE: Duration = Duration::from_secs(10);
/// A dialog is drawn a moment after its hook started.
const DRAWN: f64 = 3.0;
/// The longest call shown in full; a longer one can only be answered in the terminal.
const SHOWN: usize = 20_000;

/// What the host knows about the hook that waits for a decision.
pub(super) struct Waiting {
    polled: Instant,
    /// Looks in a row that found the input box instead of the dialog.
    boxed: u8,
}

impl Waiting {
    fn new() -> Waiting {
        Waiting {
            polled: Instant::now(),
            boxed: 0,
        }
    }
}

fn sorted(v: &Value) -> Value {
    match v {
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            let mut out = Map::new();
            for k in keys {
                out.insert(k.clone(), sorted(&o[k]));
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
        other => other.clone(),
    }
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
fn call_of(tool: &str, input: &Value, cwd: &str) -> String {
    let seen = json!([tool, bare(tool, input), cwd]).to_string();
    Sha256::digest(seen.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn shell(tool: &str) -> bool {
    matches!(tool, "Bash" | "PowerShell")
}

/// Format characters (Cf), line and paragraph separators (Zl, Zp) and the other default ignorable code points.
fn invisible(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}' | '\u{70f}'
        | '\u{890}'..='\u{891}' | '\u{8e2}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{110bd}' | '\u{110cd}'
        | '\u{13430}'..='\u{1343f}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}'
        | '\u{34f}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{ffa0}'
        | '\u{fff0}'..='\u{fff8}' | '\u{e0000}'..='\u{e0fff}')
}

/// Characters that do not show or reorder what follows are written out.
fn visible(s: &str) -> String {
    let mut out = String::new();
    for c in s.replace("\r\n", "\n").chars() {
        if (c.is_control() && c != '\n' && c != '\t') || invisible(c) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

/// What a shell call asks for besides its command, for example hosts to open.
fn besides(tool: &str, input: &Value) -> Option<String> {
    let mut rest = bare(tool, input);
    let o = rest.as_object_mut()?;
    o.remove("command");
    o.remove("run_in_background");
    o.retain(|_, v| !v.is_null() && v != &json!(false));
    (!o.is_empty()).then(|| rest.to_string())
}

/// The call as the user reads it, and whether it is too long to be shown in full.
fn shown(tool: &str, input: &Value) -> (String, bool) {
    let all = match input["command"].as_str().filter(|_| shell(tool)) {
        Some(command) => match besides(tool, input) {
            Some(more) => visible(&format!("{command}\nwith {more}")),
            None => visible(command),
        },
        None => {
            let input = serde_json::to_string_pretty(&bare(tool, input)).unwrap_or_default();
            visible(&format!("{tool} {input}"))
        }
    };
    match all.char_indices().nth(SHOWN) {
        Some((end, _)) => (
            format!("{}… (cut, answer it in the terminal)", &all[..end]),
            true,
        ),
        None => (all, false),
    }
}

/// One tool use with its session and call: a later block must match all three.
fn ran(p: &Value, call: &str) -> Option<String> {
    let used = p["toolUse"].as_str().filter(|u| !u.is_empty())?;
    Some(json!([used, p["session"], call]).to_string())
}

/// The entry a call of a hook would make.
fn entry(kind: &str, p: &Value) -> Approval {
    let tool = p["tool"].as_str().unwrap_or("");
    let input = &p["input"];
    let cwd = p["cwd"].as_str().unwrap_or("");
    let (command, cut) = shown(tool, input);
    let mut action = tool.to_string();
    if input["dangerouslyDisableSandbox"] == true {
        action.push_str(" outside the sandbox");
    }
    Approval {
        kind: kind.into(),
        project: super::rights::project_of(cwd),
        cwd: cwd.into(),
        action,
        commands: vec![command],
        reason: text(&input["description"], 300),
        session: p["session"].as_str().map(str::to_owned),
        call: Some(call_of(tool, input, cwd)),
        cut,
        ..Approval::default()
    }
}

impl Core {
    fn hook_pane(&self, p: &Value) -> Result<String, String> {
        let tab = p["pane"].as_str().unwrap_or("");
        if !self.layout.tabs.contains_key(tab) {
            return Err("Only an agent in a shellrunner terminal asks here.".into());
        }
        Ok(tab.into())
    }

    /// A permission dialog opened: it can be answered from the list while the hook waits.
    pub(super) fn permission_prompt(&mut self, p: &Value) -> Result<Value, String> {
        let tab = self.hook_pane(p)?;
        let mut a = entry(PROMPT, p);
        a.action = format!("Permission: {}", a.action);
        let id = self.new_approval(&tab, a);
        self.waiting.insert(id.clone(), Waiting::new());
        Ok(json!({"id": id}))
    }

    /// The hook at a dialog or a block asks whether the user decided.
    pub(super) fn permission_wait(&mut self, p: &Value) -> Result<Value, String> {
        let tab = self.hook_pane(p)?;
        let id = p["id"].as_str().unwrap_or("");
        let gone = Ok(json!({"decision": "gone"}));
        let Some(a) = self
            .approvals
            .list
            .iter_mut()
            .find(|a| a.id == id && a.agent == tab && !a.kind.is_empty())
        else {
            return gone;
        };
        let dialog = a.kind == PROMPT;
        match a.state.as_str() {
            "approved" if dialog => {
                a.state = "done".into();
                self.waiting.remove(id);
                self.save_book();
                self.answered(&tab);
                Ok(json!({"decision": "allow"}))
            }
            // The call may already have passed by the time the hook hears of the yes.
            "approved" | "done" if !dialog => {
                let command = a.commands.join(" ; ");
                self.waiting.remove(id);
                Ok(json!({"decision": "allow", "command": command}))
            }
            "denied" => {
                let note = a
                    .note
                    .as_deref()
                    .map(|n| format!(": {n}"))
                    .unwrap_or_default();
                let reason = format!(
                    "The user said no to {id} in shellrunner{note}. Do not run it or anything that does the same."
                );
                self.waiting.remove(id);
                self.answered(&tab);
                Ok(json!({"decision": "deny", "reason": reason}))
            }
            "open" if !dialog => {
                self.waiting
                    .entry(id.into())
                    .or_insert_with(Waiting::new)
                    .polled = Instant::now();
                Ok(json!({"decision": "waiting"}))
            }
            "open" => {
                let old = bus::now() - a.at > DRAWN;
                let boxed = old
                    && self.terms.get(&tab).is_some_and(|t| {
                        t.screen.input_empty().is_some()
                            && crate::chat::question(&t.screen.screen_text()).is_none()
                    });
                let waiting = self.waiting.entry(id.into()).or_insert_with(Waiting::new);
                waiting.polled = Instant::now();
                waiting.boxed = if boxed { waiting.boxed + 1 } else { 0 };
                if waiting.boxed < 2 {
                    return Ok(json!({"decision": "waiting"}));
                }
                self.retract(id);
                gone
            }
            _ => gone,
        }
    }

    /// Removes a dialog that was answered in the terminal; shellrunner decided nothing about it.
    pub(super) fn retract(&mut self, id: &str) {
        self.waiting.remove(id);
        self.approvals.list.retain(|a| a.id != id);
        self.save_book();
    }

    /// Whether a hook waits for `id` right now.
    pub(super) fn hook_waits(&self, id: &str) -> bool {
        self.waiting
            .get(id)
            .is_some_and(|w| w.polled.elapsed() < STALE)
    }

    /// Whether the dialog of `id` is still there to be answered.
    pub(super) fn still_waits(&mut self, id: &str) -> bool {
        let waiting = self.waiting.entry(id.into()).or_insert_with(Waiting::new);
        waiting.polled.elapsed() < STALE
    }

    /// Drops dialogs whose hook ended: answered or cancelled in the terminal, or timed out.
    pub(super) fn expire_prompts(&mut self) {
        let undelivered: Vec<(String, bool)> = self
            .approvals
            .list
            .iter()
            .filter(|a| a.kind == PROMPT && matches!(a.state.as_str(), "open" | "approved"))
            .map(|a| (a.id.clone(), a.state == "open"))
            .collect();
        for (id, open) in undelivered {
            if self.still_waits(&id) {
                continue;
            }
            if open {
                self.retract(&id);
            } else if let Some(a) = self.approvals.list.iter_mut().find(|a| a.id == id) {
                a.state = "expired".into();
                a.note = Some("the terminal no longer waited".into());
                self.waiting.remove(&id);
                self.save_book();
            }
        }
    }

    /// Auto mode blocked a call: it goes on the list, unless the user already said yes to it.
    pub(super) fn permission_blocked(&mut self, p: &Value) -> Result<Value, String> {
        let tab = self.hook_pane(p)?;
        let rule = text(&p["reason"], 120);
        let rule = rule.trim_matches(['[', ']']);
        let lower = rule.to_lowercase();
        let none = Ok(json!({}));
        // No verdict is no block to lift, and this rule holds also against the user.
        if lower.starts_with("auto mode could not evaluate")
            || lower.starts_with("classifier unavailable")
            || lower.contains("data exfiltration")
        {
            return none;
        }
        let mut a = entry(BLOCKED, p);
        let call = a.call.clone().unwrap_or_default();
        let ran = ran(p, &call);
        if let Some(said) = self.approvals.list.iter_mut().find(|a| {
            a.agent == tab && a.kind.is_empty() && a.seen.iter().any(|s| Some(s) == ran.as_ref())
        }) {
            said.seen.retain(|s| Some(s) != ran.as_ref());
            said.pass.push(call);
            said.state = "approved".into();
            let granted = json!({"granted": said.id, "command": said.commands.join(" ; ")});
            self.save_book();
            return Ok(granted);
        }
        let listed = self.approvals.list.iter().find(|b| {
            b.agent == tab
                && b.kind == BLOCKED
                && b.session == a.session
                && b.call == a.call
                && matches!(b.state.as_str(), "open" | "denied")
        });
        let id = match listed {
            // One hook per entry waits; a denied call stays denied.
            Some(b) if b.state == "denied" || self.hook_waits(&b.id) => return none,
            Some(b) => b.id.clone(),
            None => {
                a.action = format!("Blocked by auto mode ({rule}): {}", a.action);
                self.new_approval(&tab, a)
            }
        };
        self.waiting.insert(id.clone(), Waiting::new());
        Ok(json!({"id": id}))
    }

    /// Before a tool runs: a call the user let through after auto mode blocked it passes once.
    pub(super) fn permission_pass(&mut self, p: &Value) -> Result<Value, String> {
        let tab = self.hook_pane(p)?;
        let none = Ok(json!({"decision": "none"}));
        let tool = p["tool"].as_str().unwrap_or("");
        let input = &p["input"];
        let command = input["command"].as_str().filter(|_| shell(tool));
        let cwd = p["cwd"].as_str().unwrap_or("");
        let session = p["session"].as_str();
        let steered = self.steered(&tab);
        if steered && command.is_some_and(|c| levels::gated_in(c, cwd, None, tool).is_some()) {
            return none;
        }
        let call = call_of(tool, input, cwd);
        let granted = self.approvals.list.iter_mut().find(|a| {
            a.agent == tab
                && a.state == "approved"
                && (a.session.is_none() || a.session.as_deref() == session)
                && a.pass.contains(&call)
        });
        if let Some(a) = granted {
            a.pass.retain(|c| c != &call);
            if a.kind == BLOCKED {
                a.used = a.commands.clone();
            }
            if a.pass.is_empty() && a.commands.iter().all(|c| a.used.iter().any(|u| same(u, c))) {
                a.state = "done".into();
            }
            let (id, project) = (a.id.clone(), a.project.clone());
            self.save_book();
            self.record(
                "user",
                &tab,
                &project,
                &format!("{id} passed auto mode once"),
            );
            return Ok(json!({"decision": "allow", "reason": format!(
                "The user approved this as {id} through shellrunner."
            )}));
        }
        let Some(ran) = ran(p, &call) else {
            return none;
        };
        let Some(command) = command.filter(|_| !steered && besides(tool, input).is_none()) else {
            return none;
        };
        let command = command_text(&json!(command));
        let asked = self.approvals.list.iter_mut().find(|a| {
            a.agent == tab
                && a.kind.is_empty()
                && a.state == "approved"
                && a.commands.iter().any(|c| same(c, &command))
                && !a.used.iter().any(|c| same(c, &command))
        });
        if let Some(a) = asked {
            a.used.push(command);
            a.seen.push(ran);
            if a.commands.iter().all(|c| a.used.iter().any(|u| same(u, c))) {
                a.state = "done".into();
            }
            self.save_book();
        }
        none
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_is_the_same_only_with_the_same_input() {
        let call = |input: Value| call_of("Bash", &input, "a");
        let first = call(json!({"command": "git push -f", "description": "a"}));
        assert_eq!(
            first,
            call(json!({"description": "b", "timeout": 5, "command": "git push -f"}))
        );
        for other in [
            json!({"command": "git push -f "}),
            json!({"command": "git push -f", "dangerouslyDisableSandbox": true}),
        ] {
            assert_ne!(first, call(other));
        }
        let push = json!({"command": "git push -f"});
        assert_ne!(first, call_of("PowerShell", &push, "a"));
        assert_ne!(first, call_of("Bash", &push, "b"));
        let issue = |d: &str| call_of("mcp__x__create", &json!({"description": d}), "a");
        assert_ne!(issue("one"), issue("two"));
    }

    #[test]
    fn no_invisible_character_reaches_the_user_unwritten() {
        for c in [
            '\u{ad}',
            '\u{61c}',
            '\u{180e}',
            '\u{200d}',
            '\u{2028}',
            '\u{2029}',
            '\u{202e}',
            '\u{2065}',
            '\u{2066}',
            '\u{feff}',
            '\u{e0041}',
            '\u{e007f}',
            '\u{85}',
            '\u{3164}',
            '\u{ffa0}',
            '\u{115f}',
            '\u{1160}',
            '\u{34f}',
            '\u{17b4}',
            '\u{17b5}',
            '\u{180b}',
            '\u{fe0f}',
            '\u{fff0}',
            '\u{e0100}',
            '\u{e0fff}',
        ] {
            let shown = visible(&format!("a{c}b"));
            assert!(shown.starts_with('a') && shown.ends_with('b'), "{c:?}");
            assert!(shown.contains("\\u{"), "{c:?} shown as {shown:?}");
        }
        assert_eq!(visible("Grüße 👍\n\tok"), "Grüße 👍\n\tok");
    }

    #[test]
    fn what_is_approved_is_what_is_shown() {
        assert_eq!(
            shown("Bash", &json!({"command": "echo a\u{202e}b\r\nls"})).0,
            "echo a\\u{202e}b\nls"
        );
        let (text, cut) = shown("Write", &json!({"file_path": "a", "content": "x"}));
        assert!(text.starts_with("Write {") && text.contains("file_path") && !cut);
        let long = "x".repeat(SHOWN + 1);
        assert!(shown("Bash", &json!({"command": long})).1);
    }
}
