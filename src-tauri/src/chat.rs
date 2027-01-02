use serde::Serialize;
use serde_json::Value;
use std::path::Path;

const TAIL: u64 = 2_000_000;

/// How many lines of a change a chat shows.
const DIFF_MOST: usize = 60;

#[derive(Serialize, Debug, PartialEq, Clone, Default)]
pub struct Item {
    pub role: &'static str,
    pub text: String,
    pub detail: Option<String>,
    /// When it was written, as the session file says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// What a tool call does: `read`, `edit`, `run`, `search`, `web` or `other`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub does: Option<&'static str>,
    /// The file, command or address a tool call is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff: Option<Diff>,
    /// The title of the task a call hands out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hands: Option<String>,
}

#[derive(Serialize, Debug, PartialEq, Clone, Default)]
pub struct Diff {
    pub file: String,
    pub added: usize,
    pub removed: usize,
    /// The first lines, each with `+`, `-` or a blank in front.
    pub lines: Vec<String>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Choice {
    pub key: String,
    pub label: String,
    pub selected: bool,
    /// What stands below the label.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Question {
    pub text: String,
    pub choices: Vec<Choice>,
}

/// What shellrunner puts below a message for agents that only hear from it that way.
const TOLD: &str = "\n\n[shellrunner] Your name is ";

fn item(role: &'static str, text: &str) -> Option<Item> {
    let text = text.split(TOLD).next().unwrap_or(text).trim();
    (!text.is_empty()).then(|| Item {
        role,
        text: text.to_string(),
        ..Default::default()
    })
}

/// What kind of work a tool of Claude Code, Codex or Antigravity does.
fn does(name: &str) -> &'static str {
    let name = name
        .rsplit("__")
        .next()
        .unwrap_or(name)
        .to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if has(&["edit", "write_to", "replace", "apply_patch"]) || name == "write" {
        "edit"
    } else if has(&["web", "fetch", "url", "browser"]) {
        "web"
    } else if has(&["grep", "glob", "search", "find", "list_dir"]) || name == "ls" {
        "search"
    } else if has(&["bash", "powershell", "shell", "exec", "run_command"]) {
        "run"
    } else if has(&["read", "view"]) {
        "read"
    } else {
        "other"
    }
}

impl Diff {
    fn add(&mut self, sign: char, text: &str) {
        for line in text.lines() {
            match sign {
                '+' => self.added += 1,
                '-' => self.removed += 1,
                _ => {}
            }
            if self.lines.len() < DIFF_MOST {
                self.lines.push(format!("{sign}{line}"));
            }
        }
    }

    /// Adds the change from `old` to `new`; lines both begin or end with are its surroundings.
    fn change(&mut self, old: &str, new: &str) {
        let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
        let same = |x: &(&&str, &&str)| x.0 == x.1;
        let head = a.iter().zip(&b).take_while(same).count();
        let tail = a[head..]
            .iter()
            .rev()
            .zip(b[head..].iter().rev())
            .take_while(same)
            .count();
        let put = |diff: &mut Diff, sign, lines: &[&str]| diff.add(sign, &lines.join("\n"));
        put(self, ' ', &a[..head]);
        put(self, '-', &a[head..a.len() - tail]);
        put(self, '+', &b[head..b.len() - tail]);
        put(self, ' ', &a[a.len() - tail..]);
    }

    /// The change a tool call makes, where its input names it.
    fn of(input: &Value) -> Option<Diff> {
        let any = |keys: &[&str]| keys.iter().find_map(|k| input[*k].as_str());
        let patch = any(&["patch", "input", "cmd"]).filter(|p| p.starts_with("*** Begin Patch"));
        if let Some(patch) = patch {
            return Diff::of_patch(patch);
        }
        let mut diff = Diff {
            file: any(&["file_path", "TargetFile"])?.to_string(),
            ..Default::default()
        };
        if let Some(edits) = input["edits"].as_array() {
            for e in edits {
                let text = |k: &str| e[k].as_str().unwrap_or("");
                diff.change(text("old_string"), text("new_string"));
            }
        } else if let Some(new) = any(&["new_string", "ReplacementContent"]) {
            diff.change(any(&["old_string", "TargetContent"]).unwrap_or(""), new);
        } else {
            diff.add('+', any(&["content", "CodeContent"])?);
        }
        (diff.added + diff.removed > 0).then_some(diff)
    }

    fn of_patch(patch: &str) -> Option<Diff> {
        let mut diff = Diff::default();
        let mut files = 0;
        for line in patch.lines() {
            let file = ["*** Update File: ", "*** Add File: ", "*** Delete File: "]
                .iter()
                .find_map(|k| line.strip_prefix(k));
            if let Some(file) = file {
                files += 1;
                if files == 1 {
                    diff.file = file.trim().into();
                }
            } else if let Some(sign) = line.chars().next().filter(|c| "+- ".contains(*c)) {
                diff.add(sign, &line[1..]);
            }
        }
        if files > 1 {
            diff.file = format!("{} and {} more", diff.file, files - 1);
        }
        (files > 0).then_some(diff)
    }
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
    let target = [
        "file_path",
        "TargetFile",
        "AbsolutePath",
        "path",
        "Path",
        "command",
        "cmd",
        "CommandLine",
        "pattern",
        "query",
        "url",
    ]
    .iter()
    .find_map(|k| input[*k].as_str())
    .and_then(|t| t.lines().next())
    .map(|t| t.chars().take(160).collect::<String>())
    .filter(|t| !t.trim().is_empty());
    Item {
        role: "tool",
        text: format!("{name} {short}").trim().to_string(),
        detail: Some(serde_json::to_string_pretty(input).unwrap_or_default()),
        does: Some(does(name)),
        target,
        diff: Diff::of(input),
        hands: name
            .ends_with("start_task")
            .then(|| input["title"].as_str().map(|t| t.trim().to_string()))
            .flatten(),
        ..Default::default()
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
        let before = out.len();
        if e.get("payload").is_some() {
            codex_line(&e, &mut out);
        } else if e.get("step_index").is_some() {
            antigravity_line(&e, &mut out);
        } else {
            claude_line(&e, &mut out);
        }
        let at = e["timestamp"].as_str().or_else(|| e["created_at"].as_str());
        for item in &mut out[before..] {
            item.at = at.map(str::to_owned);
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

/// Whether a line only says which keys work.
fn is_hint(line: &str) -> bool {
    let words = [
        "Esc",
        "esc",
        "Enter",
        "Tab",
        "↑",
        "↓",
        "to cancel",
        "to select",
    ];
    words.iter().any(|w| line.contains(w))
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
        if !is_hint(plain) {
            return true;
        }
    }
    false
}

/// How many lines above the choices are taken for the question at most.
const QUESTION_LINES: usize = 4;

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
                detail: String::new(),
            }),
            None if unframe(line).is_empty() && choices.len() > 1 => break,
            None => {
                let below = unframe(line);
                let indented = line.starts_with([' ', '│', '┃', '|']);
                let of = choices.last_mut().filter(|_| indented && !below.is_empty());
                if let Some(c) = of.filter(|_| !is_hint(below)) {
                    c.detail = format!("{} {below}", c.detail).trim().to_string();
                }
            }
        }
    }
    if choices.len() < 2 || answered(&lines, marked) {
        return None;
    }
    let says = |l: &&&str| unframe(l).chars().any(char::is_alphanumeric);
    let above = lines[..first].iter().rev();
    let mut text: Vec<&str> = above
        .skip_while(|l| !says(l))
        .take_while(says)
        .take(QUESTION_LINES)
        .map(|l| unframe(l))
        .collect();
    // A line that asks says it all; above it often stands what it is about, such as a command.
    if text.first().is_some_and(|l| l.ends_with('?')) {
        text.truncate(1);
    }
    text.reverse();
    (!text.is_empty()).then(|| Question {
        text: text.join(" "),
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
    fn a_tool_call_says_what_it_does_and_what_it_changes() {
        let items = parse(
            &[
                r#"{"type":"assistant","timestamp":"2027-01-02T08:26:00Z","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"src/a.ts","old_string":"one\ntwo\nend","new_string":"one\n2\nzwei\nend"}}]}}"#,
                r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"src/b.ts"}}]}}"#,
                r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__shellrunner__start_task","input":{"title":"Menu","task":"Fix it"}}]}}"#,
                r#"{"type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","input":"*** Begin Patch\n*** Update File: x.rs\n@@\n-old\n+new\n*** Add File: y.rs\n+more\n*** End Patch"}}"#,
            ]
            .join("\n"),
        );
        assert_eq!(items[0].at.as_deref(), Some("2027-01-02T08:26:00Z"));
        let diff = items[0].diff.as_ref().unwrap();
        assert_eq!((diff.added, diff.removed), (2, 1));
        assert_eq!(diff.lines, [" one", "-two", "+2", "+zwei", " end"]);
        assert_eq!((items[1].does, &items[1].diff), (Some("read"), &None));
        assert_eq!(
            (items[2].hands.as_deref(), items[2].does),
            (Some("Menu"), Some("other"))
        );
        assert_eq!(items[1].target.as_deref(), Some("src/b.ts"));
        let patch = items[3].diff.as_ref().unwrap();
        assert_eq!(patch.file, "x.rs and 1 more");
        assert_eq!((patch.added, patch.removed), (2, 1));
    }

    #[test]
    fn a_question_is_read_with_all_of_its_lines() {
        let screen = "  earlier text\n\n  Switch the model?\n  Your next message means the full history\n  gets re-read.\n\n ❯ 1. Yes\n   2. No\n";
        let asked = question(screen).unwrap();
        assert_eq!(
            asked.text,
            "Switch the model? Your next message means the full history gets re-read."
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
    fn a_prompt_to_create_a_file_keeps_what_stands_below_its_choices() {
        let screen = " Do you want to create note.txt?        \n ❯ 1. Yes                              \n   2. Yes, and switch to accept edits  \n      for this session                 \n   3. No                               \n                                       \n tab to amend · esc to cancel          \n";
        let q = question(screen).unwrap();
        assert_eq!(q.text, "Do you want to create note.txt?");
        assert_eq!(
            (q.choices.len(), q.choices[1].detail.as_str()),
            (3, "for this session")
        );
        assert!(q.choices[2].detail.is_empty());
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
