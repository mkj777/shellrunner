//! What a session of the user runs with: its model, effort and permission mode, how they are read
//! and with which options a session starts with others.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A permission mode the user chose for a chat; the modes differ between the programs.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Mode {
    pub kind: String,
    pub id: String,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Runs {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: Option<String>,
}

/// How much of the end of a transcript is read.
const TAIL: u64 = 256 * 1024;

const CLAUDE: [(&str, &str, &str); 5] = [
    ("auto", "auto", "auto mode on"),
    ("edits", "acceptEdits", "accept edits on"),
    ("plan", "plan", "plan mode on"),
    ("manual", "manual", "manual mode on"),
    ("full", "bypassPermissions", "bypass permissions on"),
];

/// The modes of a program, as the chat names them.
pub fn modes(kind: &str) -> &'static [&'static str] {
    match kind {
        "claude" => &["auto", "edits", "plan", "manual", "full"],
        "codex" => &["workspace", "suggest", "full"],
        "antigravity" => &["auto", "ask", "full"],
        _ => &[],
    }
}

fn mode_options(kind: &str, mode: &str) -> Vec<&'static str> {
    match (kind, mode) {
        ("claude", id) => CLAUDE
            .iter()
            .find(|m| m.0 == id)
            .map_or(Vec::new(), |m| vec!["--permission-mode", m.1]),
        ("codex", "workspace") => vec!["-s", "workspace-write", "-a", "on-request"],
        ("codex", "suggest") => vec!["-s", "read-only", "-a", "on-request"],
        ("codex", "full") => vec!["-s", "danger-full-access", "-a", "never"],
        ("antigravity", "auto") => vec!["--mode", "auto"],
        ("antigravity", "ask") => vec!["--mode", "accept-edits"],
        ("antigravity", "full") => vec!["--dangerously-skip-permissions"],
        _ => Vec::new(),
    }
}

/// Whether the user told Claude Code before that it may run without asking. Until then it asks at each
/// such start, and a no ends the session.
pub fn takes_full(config_dir: Option<&str>) -> bool {
    let Some(home) = crate::paths::home() else {
        return false;
    };
    match config_dir {
        Some(dir) => accepted(Path::new(dir), &Path::new(dir).join(".claude.json")),
        None => accepted(&home.join(".claude"), &home.join(".claude.json")),
    }
}

fn accepted(config_dir: &Path, state: &Path) -> bool {
    let says = |file: &Path, key: &str| {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        serde_json::from_str::<Value>(&text).is_ok_and(|v| v[key] == true)
    };
    says(
        &config_dir.join("settings.json"),
        "skipDangerousModePermissionPrompt",
    ) || says(state, "bypassPermissionsModeAccepted")
}

/// The options that start a session with a permission mode.
pub fn mode_flags(kind: &str, mode: Option<&Mode>) -> Vec<String> {
    let mode = mode.filter(|m| m.kind == kind);
    let options = mode.map_or(Vec::new(), |m| mode_options(kind, &m.id));
    options.into_iter().map(str::to_owned).collect()
}

/// The options of Codex or Antigravity for a model and an effort.
pub fn model_flags(kind: &str, model: Option<String>, effort: Option<String>) -> Vec<String> {
    let mut flags = Vec::new();
    if let Some(model) = model {
        flags.extend(["--model".into(), model]);
    }
    if let Some(effort) = effort {
        match kind {
            "codex" => flags.extend(["-c".into(), format!("model_reasoning_effort=\"{effort}\"")]),
            _ => flags.extend(["--effort".into(), effort]),
        }
    }
    flags
}

/// The mode Claude Code shows below its input.
pub fn shown_mode(rows: &str) -> Option<&'static str> {
    let last: Vec<&str> = rows.lines().rev().take(6).collect();
    CLAUDE
        .iter()
        .find(|m| last.iter().any(|row| row.contains(m.2)))
        .map(|m| m.0)
}

/// What the newest turns in a transcript ran with.
pub fn read(path: &Path) -> Runs {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(path) else {
        return Runs::default();
    };
    let size = file.metadata().map_or(0, |m| m.len());
    let _ = file.seek(SeekFrom::Start(size.saturating_sub(TAIL)));
    let mut buf = Vec::new();
    let _ = file.read_to_end(&mut buf);
    of_lines(&String::from_utf8_lossy(&buf))
}

fn of_lines(text: &str) -> Runs {
    let mut runs = Runs::default();
    for line in text.lines().rev() {
        let worth = ["\"assistant\"", "\"permissionMode\"", "\"turn_context\""];
        if !worth.iter().any(|w| line.contains(w)) {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if entry["isSidechain"] == true {
            continue;
        }
        let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
        if entry["type"] == "turn_context" {
            let p = &entry["payload"];
            let (sandbox, asks) = (&p["sandbox_policy"]["type"], &p["approval_policy"]);
            return Runs {
                model: text(&p["model"]),
                effort: text(&p["effort"]),
                mode: match (sandbox.as_str(), asks.as_str()) {
                    (Some("danger-full-access"), _) => Some("full".into()),
                    (Some("workspace-write"), _) => Some("workspace".into()),
                    (Some("read-only"), _) => Some("suggest".into()),
                    _ => None,
                },
            };
        }
        if runs.mode.is_none() {
            let said = entry["permissionMode"].as_str();
            let known = CLAUDE.iter().find(|m| Some(m.1) == said);
            runs.mode = match said {
                Some("default") => Some("manual".into()),
                _ => known.map(|m| m.0.into()),
            };
        }
        if runs.model.is_none() && entry["type"] == "assistant" {
            runs.model = text(&entry["message"]["model"]).filter(|m| !m.starts_with('<'));
        }
        if runs.model.is_some() && runs.mode.is_some() {
            break;
        }
    }
    runs
}

/// A model and effort from one name, such as `Gemini Neon (XHigh)`.
pub fn split_effort(name: &str) -> (String, Option<String>) {
    match name.strip_suffix(')').and_then(|n| n.rsplit_once(" (")) {
        Some((model, effort)) => (model.into(), Some(effort.to_lowercase())),
        None => (name.into(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lines(all: &[Value]) -> String {
        all.iter().map(|v| format!("{v}\n")).collect()
    }

    #[test]
    fn full_access_counts_only_once_claude_was_told() {
        let dir = std::env::temp_dir().join(format!("sr-full-{}", crate::bus::unique()));
        std::fs::create_dir_all(&dir).unwrap();
        let (settings, state) = (dir.join("settings.json"), dir.join(".claude.json"));
        assert!(!accepted(&dir, &state));
        std::fs::write(&settings, r#"{"skipDangerousModePermissionPrompt":false}"#).unwrap();
        assert!(!accepted(&dir, &state));
        std::fs::write(&state, r#"{"bypassPermissionsModeAccepted":true}"#).unwrap();
        assert!(accepted(&dir, &state));
        std::fs::remove_file(&state).unwrap();
        std::fs::write(&settings, r#"{"skipDangerousModePermissionPrompt":true}"#).unwrap();
        assert!(accepted(&dir, &state));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_claude_session_tells_its_last_model_and_mode() {
        let text = lines(&[
            json!({"type": "user", "permissionMode": "plan", "message": {"content": "a"}}),
            json!({"type": "assistant", "message": {"model": "claude-opus-5-6"}}),
            json!({"type": "user", "permissionMode": "acceptEdits", "message": {"content": "b"}}),
            json!({"type": "assistant", "message": {"model": "claude-sonnet-5-6"}}),
            json!({"type": "assistant", "isSidechain": true, "message": {"model": "claude-haiku-5-5"}}),
            json!({"type": "assistant", "message": {"model": "<synthetic>"}}),
        ]);
        let runs = of_lines(&text);
        assert_eq!(runs.model.as_deref(), Some("claude-sonnet-5-6"));
        assert_eq!(runs.mode.as_deref(), Some("edits"));
    }

    #[test]
    fn a_codex_session_tells_model_effort_and_rights() {
        let turn = |model: &str, sandbox: &str| {
            json!({"type": "turn_context", "payload": {"model": model, "effort": "high",
                "approval_policy": "on-request", "sandbox_policy": {"type": sandbox}}})
        };
        let text = lines(&[turn("gpt-a", "read-only"), turn("gpt-b", "workspace-write")]);
        let runs = of_lines(&text);
        assert_eq!(runs.model.as_deref(), Some("gpt-b"));
        assert_eq!(runs.effort.as_deref(), Some("high"));
        assert_eq!(runs.mode.as_deref(), Some("workspace"));
    }

    #[test]
    fn the_mode_is_read_below_the_input_only() {
        let rows = |foot: &str| format!("plan mode on\n{}> \n\n  {foot}\n", "text\n".repeat(8));
        assert_eq!(
            shown_mode(&rows("⏵⏵ auto mode on (shift+tab)")),
            Some("auto")
        );
        assert_eq!(shown_mode(&rows("⏸ manual mode on")), Some("manual"));
        assert_eq!(shown_mode(&rows("? for shortcuts")), None);
    }

    #[test]
    fn every_mode_has_its_options_and_none_goes_to_another_program() {
        for kind in ["claude", "codex", "antigravity"] {
            for id in modes(kind) {
                let mode = Mode {
                    kind: kind.into(),
                    id: id.to_string(),
                };
                assert!(!mode_flags(kind, Some(&mode)).is_empty(), "{kind} {id}");
                let other = if kind == "codex" { "claude" } else { "codex" };
                assert!(mode_flags(other, Some(&mode)).is_empty());
            }
        }
    }

    #[test]
    fn a_name_with_its_effort_is_split() {
        assert_eq!(
            split_effort("Gemini Neon (XHigh)"),
            ("Gemini Neon".into(), Some("xhigh".into()))
        );
        assert_eq!(split_effort("opus"), ("opus".into(), None));
    }
}
