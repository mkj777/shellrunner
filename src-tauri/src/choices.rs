//! The model and effort a Claude session is set to, so that it keeps them when it is started again.

use std::io::{Read, Seek, SeekFrom};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::bus::PaneState;

/// What an agent ran with before its account changed.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Choice {
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// Takes over what a hook tells about model and effort; answers with a text for the user when the
/// session no longer runs with what it took along to another account.
///
/// Hooks also report the effort a skill or `ultrathink` set for one turn, so what they say at the
/// end of a turn only counts for a turn without either. What the user set with `/effort` or `/model`
/// stands in the transcript, which is read on from where the last look ended.
pub fn heard(pane: &mut PaneState, event: &str, data: &Value) -> Option<String> {
    read_on(pane);
    let model = data["model"].as_str().filter(|m| !m.is_empty());
    match event {
        "SessionStart" => {
            if matches!(data["source"].as_str(), Some("startup" | "resume")) {
                pane.chosen_waits = false;
            }
            if let Some(m) = model {
                pane.model = Some(m.into());
            }
        }
        "UserPromptSubmit" => {
            let prompt = data["prompt"].as_str().unwrap_or("");
            pane.overridden =
                prompt.starts_with('/') || prompt.to_lowercase().contains("ultrathink");
        }
        "PostModelSwitch" => {
            let to = data["to_model"].as_str().filter(|m| !m.is_empty())?;
            pane.model = Some(to.into());
            if data["source"] == "command" {
                pane.moved = None;
                return None;
            }
            let told = differs(pane, Some(to), None);
            if let Some(moved) = pane.moved.as_mut().filter(|_| told.is_some()) {
                moved.model = None;
            }
            return told;
        }
        "Stop" if !pane.overridden && !pane.chosen_waits => {
            if let Some(m) = model {
                pane.model = Some(m.into());
            }
            let effort = data["effort"]["level"].as_str();
            if let Some(e) = effort {
                pane.effort = Some(e.into());
            }
            let told = differs(pane, model, effort);
            pane.moved = None;
            return told;
        }
        "StopFailure" if data["error"] == "model_not_found" => {
            let moved = pane.moved.take()?;
            let model = moved.model?;
            return Some(format!(
                "The account it continues on does not have the model {model}."
            ));
        }
        _ => {}
    }
    None
}

/// Applies what was written to the transcript since the last look. A transcript seen for the first
/// time is read from its end: a session that is resumed does not get back what was set before.
pub fn read_on(pane: &mut PaneState) {
    let Some(path) = pane.transcript.clone() else {
        return;
    };
    let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if pane.read_of.as_deref() != Some(&path) {
        pane.read_of = Some(path);
        pane.read_to = len;
        return;
    }
    if len <= pane.read_to {
        pane.read_to = len;
        return;
    }
    let mut new = Vec::new();
    let read = std::fs::File::open(&path).and_then(|mut f| {
        f.seek(SeekFrom::Start(pane.read_to))?;
        f.take(len - pane.read_to).read_to_end(&mut new)
    });
    if read.is_err() {
        return;
    }
    let Some(end) = new.iter().rposition(|b| *b == b'\n') else {
        return;
    };
    pane.read_to += end as u64 + 1;
    for line in new[..end].split(|b| *b == b'\n') {
        apply(pane, line);
    }
}

fn apply(pane: &mut PaneState, line: &[u8]) {
    let has = |word: &str| line.windows(word.len()).any(|w| w == word.as_bytes());
    let skill = has("\"Skill\"");
    if !skill && !has("<local-command-stdout>") {
        return;
    }
    let Ok(entry) = serde_json::from_slice::<Value>(line) else {
        return;
    };
    let content = &entry["message"]["content"];
    if entry["isSidechain"] == true {
        return;
    }
    if entry["type"] == "assistant" && skill {
        let blocks = content.as_array();
        pane.overridden |= blocks.is_some_and(|all| {
            all.iter()
                .any(|b| b["type"] == "tool_use" && b["name"] == "Skill")
        });
    }
    let said = content.as_str().filter(|_| entry["type"] == "user");
    let Some(said) = said.and_then(|s| s.strip_prefix("<local-command-stdout>")) else {
        return;
    };
    let word = |s: &str| -> String {
        s.trim_start_matches('`')
            .chars()
            .take_while(char::is_ascii_alphabetic)
            .collect()
    };
    if let Some(rest) = said.strip_prefix("Set effort level to ") {
        pane.effort = Some(word(rest));
    } else if said.starts_with("Effort level set to auto") {
        pane.effort = None;
    } else if said.starts_with("Set model to ") {
        let effort = said.rsplit_once(" with ").map(|(_, rest)| word(rest));
        match effort.filter(|_| said.contains(" effort")) {
            Some(e) => pane.effort = Some(e),
            None => return,
        }
    } else {
        return;
    }
    pane.moved = None;
}

/// Whether two names mean one model: a short name such as `opus` stands for its newest version.
fn same_model(asked: &str, runs: &str) -> bool {
    let plain = |m: &str| m.trim_end_matches("[1m]").to_lowercase();
    let (asked, runs) = (plain(asked), plain(runs));
    let short = ["fable", "opus", "sonnet", "haiku"].contains(&asked.as_str());
    let comparable = short || asked.starts_with("claude-");
    !comparable || asked == runs || short && runs.contains(&asked)
}

fn differs(pane: &PaneState, model: Option<&str>, effort: Option<&str>) -> Option<String> {
    let moved = pane.moved.as_ref()?;
    let mut told = Vec::new();
    if let (Some(asked), Some(runs)) = (moved.model.as_deref(), model) {
        if !same_model(asked, runs) {
            told.push(format!("the model {runs} instead of {asked}"));
        }
    }
    if let (Some(asked), Some(runs)) = (moved.effort.as_deref(), effort) {
        if asked != runs {
            told.push(format!("the effort {runs} instead of {asked}"));
        }
    }
    let told = told.join(" and ");
    (!told.is_empty()).then(|| format!("It continues on the other account with {told}."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn said(text: &str) -> String {
        let content = format!("<local-command-stdout>{text}</local-command-stdout>");
        json!({"type": "user", "isSidechain": false, "message": {"role": "user", "content": content}})
            .to_string()
            + "\n"
    }

    struct Session {
        file: std::path::PathBuf,
        pane: PaneState,
    }

    impl Session {
        fn new() -> Session {
            let file =
                std::env::temp_dir().join(format!("sr-choice-{}.jsonl", crate::bus::unique()));
            let mut pane = PaneState {
                transcript: Some(file.to_string_lossy().into_owned()),
                ..Default::default()
            };
            let start = json!({"source": "startup", "model": "claude-opus-5-6"});
            heard(&mut pane, "SessionStart", &start);
            std::fs::write(&file, "").unwrap();
            Session { file, pane }
        }

        fn write(&self, line: &str) {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&self.file)
                .unwrap();
            f.write_all(line.as_bytes()).unwrap();
        }

        fn turn(&mut self, prompt: &str, effort: &str) -> Option<String> {
            heard(
                &mut self.pane,
                "UserPromptSubmit",
                &json!({"prompt": prompt}),
            );
            let stop = json!({"model": "claude-opus-5-6", "effort": {"level": effort}});
            heard(&mut self.pane, "Stop", &stop)
        }

        fn chosen(&self) -> (Option<&str>, Option<&str>) {
            (self.pane.model.as_deref(), self.pane.effort.as_deref())
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.file);
        }
    }

    #[test]
    fn what_the_user_sets_in_the_chat_is_kept() {
        let mut s = Session::new();
        s.write(&said(
            "Set effort level to max (this session only): Maximum",
        ));
        read_on(&mut s.pane);
        assert_eq!(s.chosen().1, Some("max"));
        s.write(&said("Set effort level to low (saved as your default)"));
        read_on(&mut s.pane);
        assert_eq!(s.chosen().1, Some("low"));
        s.write(&said("Set model to `Opus 5.6` and saved as your default for new sessions with `xhigh` effort"));
        read_on(&mut s.pane);
        assert_eq!(s.chosen().1, Some("xhigh"));
        s.write(&said("Effort level set to auto"));
        read_on(&mut s.pane);
        assert_eq!(s.chosen().1, None);
    }

    #[test]
    fn a_changed_model_and_the_effort_of_a_turn_are_kept() {
        let mut s = Session::new();
        let switch = json!({"source": "command", "to_model": "claude-sonnet-5-6"});
        heard(&mut s.pane, "PostModelSwitch", &switch);
        assert_eq!(s.chosen().0, Some("claude-sonnet-5-6"));
        s.turn("go on", "max");
        assert_eq!(s.chosen(), (Some("claude-opus-5-6"), Some("max")));
    }

    #[test]
    fn the_effort_of_a_skill_or_of_ultrathink_does_not_stay() {
        let mut s = Session::new();
        s.turn("go on", "high");
        s.turn("please ultrathink about it", "xhigh");
        s.turn("/deep", "max");
        assert_eq!(s.chosen().1, Some("high"));
        heard(&mut s.pane, "UserPromptSubmit", &json!({"prompt": "go on"}));
        let call = json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "Skill"}]}});
        s.write(&format!("{call}\n"));
        let stop = json!({"effort": {"level": "max"}});
        heard(&mut s.pane, "Stop", &stop);
        assert_eq!(s.chosen().1, Some("high"));
        s.turn("and on", "low");
        assert_eq!(s.chosen().1, Some("low"));
    }

    #[test]
    fn a_choice_that_waits_to_be_typed_outlasts_the_end_of_the_turn() {
        let mut s = Session::new();
        s.pane.effort = Some("max".into());
        s.pane.chosen_waits = true;
        s.turn("go on", "low");
        assert_eq!(s.chosen().1, Some("max"));
        heard(&mut s.pane, "SessionStart", &json!({"source": "resume"}));
        s.turn("go on", "low");
        assert_eq!(s.chosen().1, Some("low"));
    }

    #[test]
    fn a_resumed_session_does_not_get_back_what_was_set_before() {
        let mut s = Session::new();
        s.write(&said("Set effort level to max (this session only)"));
        s.pane.read_of = None;
        heard(&mut s.pane, "SessionStart", &json!({"source": "resume"}));
        assert_eq!(s.chosen().1, None);
    }

    #[test]
    fn the_user_is_told_when_the_other_account_runs_something_else() {
        let mut s = Session::new();
        let moved = |model: &str, effort: &str| {
            Some(Choice {
                model: Some(model.into()),
                effort: Some(effort.into()),
            })
        };
        s.pane.moved = moved("opus", "max");
        assert_eq!(s.turn("go on", "max"), None);
        assert_eq!(s.pane.moved, None);
        s.pane.moved = moved("claude-opus-5-6[1m]", "max");
        let told = s.turn("go on", "high").unwrap();
        assert!(told.contains("the effort high instead of max"), "{told}");
        assert!(!told.contains("model"), "{told}");
        s.pane.moved = moved("claude-fable-5-2", "max");
        let fallback = json!({"source": "fallback", "to_model": "claude-opus-5-6"});
        let told = heard(&mut s.pane, "PostModelSwitch", &fallback).unwrap();
        assert!(told.contains("instead of claude-fable-5-2"), "{told}");
        let stop = json!({"model": "claude-opus-5-6", "effort": {"level": "high"}});
        let told = heard(&mut s.pane, "Stop", &stop).unwrap();
        assert!(told.contains("the effort high instead of max"), "{told}");
        assert!(!told.contains("model"), "{told}");
        s.pane.moved = moved("claude-fable-5-2", "max");
        let failed = json!({"error": "model_not_found"});
        assert!(heard(&mut s.pane, "StopFailure", &failed).is_some());
    }
}
