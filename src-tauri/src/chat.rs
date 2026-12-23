use serde::Serialize;
use serde_json::Value;
use std::path::Path;

const TAIL: u64 = 2_000_000;

#[derive(Serialize, Debug, PartialEq, Clone)]
pub struct Item {
    pub role: &'static str,
    pub text: String,
    pub detail: Option<String>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Choice {
    pub key: String,
    pub label: String,
    pub selected: bool,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Question {
    pub text: String,
    pub choices: Vec<Choice>,
}

fn item(role: &'static str, text: &str) -> Option<Item> {
    let text = text.trim();
    (!text.is_empty()).then(|| Item {
        role,
        text: text.to_string(),
        detail: None,
    })
}

fn tool(name: &str, input: &Value) -> Item {
    let summary = [
        "description",
        "command",
        "cmd",
        "file_path",
        "path",
        "CommandLine",
        "Path",
        "pattern",
        "query",
        "url",
        "prompt",
    ]
    .iter()
    .find_map(|k| input[*k].as_str())
    .unwrap_or("")
    .lines()
    .next()
    .unwrap_or("");
    let short: String = summary.chars().take(120).collect();
    Item {
        role: "tool",
        text: format!("{name} {short}").trim().to_string(),
        detail: Some(serde_json::to_string_pretty(input).unwrap_or_default()),
    }
}

fn injected(text: &str) -> bool {
    let text = text.trim_start();
    text.starts_with('<') || text.starts_with("# AGENTS.md instructions")
}

fn claude_line(e: &Value, out: &mut Vec<Item>) {
    let kind = e["type"].as_str().unwrap_or("");
    if !matches!(kind, "user" | "assistant")
        || e["isMeta"].as_bool() == Some(true)
        || e["isSidechain"].as_bool() == Some(true)
    {
        return;
    }
    let role = if kind == "user" { "user" } else { "agent" };
    match &e["message"]["content"] {
        Value::String(s) if !injected(s) => out.extend(item(role, s)),
        Value::Array(parts) => {
            for p in parts {
                match p["type"].as_str() {
                    Some("text") => {
                        let text = p["text"].as_str().unwrap_or("");
                        if !(role == "user" && injected(text)) {
                            out.extend(item(role, text));
                        }
                    }
                    Some("tool_use") => {
                        out.push(tool(p["name"].as_str().unwrap_or("Tool"), &p["input"]))
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

fn codex_line(e: &Value, out: &mut Vec<Item>) {
    let p = &e["payload"];
    if e["type"] != "response_item" {
        return;
    }
    match p["type"].as_str() {
        Some("message") => {
            let role = match p["role"].as_str() {
                Some("user") => "user",
                Some("assistant") => "agent",
                _ => return,
            };
            for part in p["content"].as_array().into_iter().flatten() {
                let text = part["text"].as_str().unwrap_or("");
                if !injected(text) {
                    out.extend(item(role, text));
                }
            }
        }
        Some("function_call" | "custom_tool_call" | "local_shell_call") => {
            let raw = p["arguments"].as_str().or_else(|| p["input"].as_str());
            let input = raw
                .map(|s| serde_json::from_str(s).unwrap_or_else(|_| serde_json::json!({"cmd": s})))
                .unwrap_or_else(|| p["action"].clone());
            out.push(tool(p["name"].as_str().unwrap_or("shell"), &input));
        }
        _ => {}
    }
}

/// The prompt in the text Antigravity sends to its model.
fn antigravity_prompt(text: &str) -> &str {
    let inner = text.split_once("<USER_REQUEST>").map(|(_, rest)| rest);
    inner
        .and_then(|rest| rest.split_once("</USER_REQUEST>"))
        .map_or(text, |(prompt, _)| prompt)
}

fn antigravity_line(e: &Value, out: &mut Vec<Item>) {
    let text = e["content"].as_str().unwrap_or("");
    match e["type"].as_str() {
        Some("USER_INPUT") if e["source"] == "USER_EXPLICIT" => {
            out.extend(item("user", antigravity_prompt(text)))
        }
        Some("PLANNER_RESPONSE") => {
            out.extend(item("agent", text));
            for call in e["tool_calls"].as_array().into_iter().flatten() {
                let mut args = call["args"].clone();
                // Each value is JSON of its own.
                for value in args
                    .as_object_mut()
                    .into_iter()
                    .flat_map(|a| a.values_mut())
                {
                    let plain = value.as_str().and_then(|s| serde_json::from_str(s).ok());
                    if let Some(plain) = plain {
                        *value = plain;
                    }
                }
                out.push(tool(call["name"].as_str().unwrap_or("Tool"), &args));
            }
        }
        _ => {}
    }
}

/// The messages in the session lines of Claude Code, Codex or Antigravity.
pub fn parse(lines: &str) -> Vec<Item> {
    let mut out = Vec::new();
    for line in lines.lines() {
        let Ok(e) = serde_json::from_str::<Value>(line.trim_start_matches('\u{feff}')) else {
            continue;
        };
        if e.get("payload").is_some() {
            codex_line(&e, &mut out);
        } else if e.get("step_index").is_some() {
            antigravity_line(&e, &mut out);
        } else {
            claude_line(&e, &mut out);
        }
    }
    out
}

/// The latest messages of a session file.
pub fn read(path: &Path) -> Vec<Item> {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = file.seek(SeekFrom::Start(size.saturating_sub(TAIL)));
    let mut buf = Vec::new();
    let _ = file.read_to_end(&mut buf);
    parse(&String::from_utf8_lossy(&buf))
}

/// The prompt a session began with.
pub fn first_prompt(path: &Path) -> Option<String> {
    use std::io::{BufRead, Read};
    let head = std::fs::File::open(path).ok()?.take(4 * TAIL);
    std::io::BufReader::new(head)
        .lines()
        .map_while(Result::ok)
        .find_map(|line| parse(&line).into_iter().find(|i| i.role == "user"))
        .map(|i| i.text)
}

fn unframe(line: &str) -> &str {
    line.trim_matches(|c: char| c.is_whitespace() || "│┃|".contains(c))
}

/// A numbered option: whether it is marked, its number and its label.
fn choice(line: &str) -> Option<(bool, &str, &str)> {
    let line = unframe(line);
    let rest = line.trim_start_matches(['❯', '›', '>']);
    let marked = rest.len() != line.len();
    let rest = rest.trim_start();
    let (key, label) = rest.split_once(". ")?;
    (!key.is_empty() && key.len() <= 2 && key.bytes().all(|b| b.is_ascii_digit()))
        .then(|| (marked, key, label.trim()))
}

/// Whether output follows the choices, so the menu was answered and only remains on the screen.
fn answered(lines: &[&str], marked: usize) -> bool {
    let last = lines
        .iter()
        .rposition(|l| choice(l).is_some())
        .unwrap_or(marked);
    let mut described = true;
    for line in &lines[last + 1..] {
        let plain = unframe(line);
        if !plain.chars().any(char::is_alphanumeric) {
            described = false;
            continue;
        }
        let indented = line.starts_with(char::is_whitespace) || line.starts_with(['│', '┃', '|']);
        if described && indented {
            continue;
        }
        described = false;
        let hint = [
            "Esc",
            "esc",
            "Enter",
            "Tab",
            "↑",
            "↓",
            "to cancel",
            "to select",
        ];
        if !hint.iter().any(|h| plain.contains(h)) {
            return true;
        }
    }
    false
}

/// The question with numbered choices an agent shows at the bottom, if any.
pub fn question(screen: &str) -> Option<Question> {
    let lines: Vec<&str> = screen.lines().collect();
    let marked = lines.iter().rposition(|l| choice(l).is_some_and(|c| c.0))?;
    let first = lines[..=marked]
        .iter()
        .rposition(|l| choice(l).is_some_and(|c| c.1 == "1"))
        .filter(|&i| !lines[i..marked].iter().any(|l| unframe(l).is_empty()))
        .unwrap_or(marked);
    let mut choices = Vec::new();
    for line in &lines[first..] {
        match choice(line) {
            Some((selected, key, label)) => choices.push(Choice {
                key: key.into(),
                label: label.into(),
                selected,
            }),
            None if unframe(line).is_empty() && choices.len() > 1 => break,
            None => {}
        }
    }
    if choices.len() < 2 || answered(&lines, marked) {
        return None;
    }
    let text = lines[..first]
        .iter()
        .rev()
        .map(|l| unframe(l))
        .find(|l| l.chars().any(char::is_alphanumeric))?;
    Some(Question {
        text: text.to_string(),
        choices,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn short(items: &[Item]) -> Vec<(&str, &str)> {
        items.iter().map(|i| (i.role, i.text.as_str())).collect()
    }

    #[test]
    fn a_claude_session_becomes_chat_items() {
        let items = parse(
            &[
                r#"{"type":"user","message":{"content":"fix the build"}}"#,
                r#"{"type":"user","message":{"content":"<system-reminder>x</system-reminder>"}}"#,
                r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"hm"},{"type":"text","text":"Looking."},{"type":"tool_use","name":"Bash","input":{"command":"cargo build\ncargo test"}}]}}"#,
                r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"ok"}]}}"#,
                r#"{"type":"assistant","isSidechain":true,"message":{"content":"inner"}}"#,
                r#"{"type":"summary"}"#,
            ]
            .join("\n"),
        );
        assert_eq!(
            short(&items),
            [
                ("user", "fix the build"),
                ("agent", "Looking."),
                ("tool", "Bash cargo build")
            ]
        );
        assert!(items[2].detail.as_ref().unwrap().contains("cargo test"));
    }

    #[test]
    fn a_codex_session_becomes_chat_items() {
        let items = parse(
            &[
                r#"{"type":"session_meta","payload":{"id":"a"}}"#,
                r#"{"type":"response_item","payload":{"type":"message","role":"developer","content":[{"type":"input_text","text":"rules"}]}}"#,
                r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"draw a cat"}]}}"#,
                r#"{"type":"response_item","payload":{"type":"function_call","name":"shell","arguments":"{\"command\":\"ls\"}"}}"#,
                r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Done."}]}}"#,
            ]
            .join("\n"),
        );
        assert_eq!(
            short(&items),
            [
                ("user", "draw a cat"),
                ("tool", "shell ls"),
                ("agent", "Done.")
            ]
        );
    }

    #[test]
    fn a_permission_question_is_read_from_the_screen() {
        let screen = "● Bash(rm -rf dist)\n\n╭──────────────╮\n│ Bash command │\n│ rm -rf dist  │\n│ Do you want to proceed? │\n│ ❯ 1. Yes │\n│   2. Yes, and don't ask again │\n│   3. No, and tell Claude what to do (esc) │\n╰──────────────╯\n";
        let q = question(screen).unwrap();
        assert_eq!(q.text, "Do you want to proceed?");
        assert_eq!(q.choices.len(), 3);
        assert!(q.choices[0].selected && !q.choices[2].selected);
        assert_eq!(q.choices[2].key, "3");
    }

    #[test]
    fn a_menu_with_the_second_choice_marked() {
        let q = question("Select a model\n  1. Opus\n❯ 2. Sonnet\n").unwrap();
        assert_eq!(q.text, "Select a model");
        assert!(q.choices[1].selected);
    }

    #[test]
    fn choices_with_descriptions_are_all_read() {
        let q = question("Pick one\n  1. Opus\n     slow\n❯ 2. Sonnet\n     fast\n").unwrap();
        assert_eq!(q.text, "Pick one");
        assert_eq!(q.choices.len(), 2);
    }

    #[test]
    fn an_answered_menu_is_no_question_any_more() {
        let asked = "Pick one\n❯ 1. Yes\n  2. No\n";
        assert!(question(asked).is_some());
        assert_eq!(question(&format!("{asked}\nchose-2\n% ")), None);
        assert!(question(&format!("{asked}\nEsc to cancel · Tab to amend\n")).is_some());
    }

    #[test]
    fn a_numbered_answer_is_no_question() {
        assert_eq!(question("Steps:\n1. build\n2. test\n> "), None);
        assert_eq!(question(""), None);
    }
}
