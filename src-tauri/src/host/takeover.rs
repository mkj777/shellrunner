//! What the next agent is told when a task goes on in a new conversation, as Codex or Antigravity
//! is on either side.

use std::path::Path;

use crate::bus::PaneState;

/// The most characters of one quoted text.
const MOST: usize = 1500;

fn quoted(label: &str, text: Option<String>) -> String {
    let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
        return String::new();
    };
    let cut = text.chars().count() > MOST;
    let mut short: String = text.trim().chars().take(MOST).collect();
    if cut {
        short.push_str(" […]");
    }
    format!(" {label}: «{short}»")
}

/// The prompt for the agent that takes over: the task, the folder and the state of the work.
pub(super) fn prompt(pane: &PaneState, from: &str, reason: &str) -> String {
    let transcript = pane.transcript.as_deref().unwrap_or("");
    let path = Path::new(transcript);
    let first = crate::chat::first_prompt(path).filter(|p| {
        !p.starts_with("[shellrunner] New task") || p.contains(super::providers::IN_FILE)
    });
    let items = crate::chat::read(path);
    let last_of = |role: &str| {
        let last = items.iter().rev().find(|i| i.role == role);
        last.map(|i| i.text.clone())
    };
    let last = last_of("user")
        .filter(|p| crate::agent_cli::typed_by_user(p))
        .or_else(|| pane.last_prompt.clone())
        .filter(|p| first.as_ref().is_none_or(|f| !f.starts_with(p.as_str())));
    let article = if from.starts_with('A') { "an" } else { "a" };
    let folder = pane.cwd.as_deref().unwrap_or("this folder");
    format!(
        "[shellrunner] You take over a task from {article} {from} agent ({reason}). You work in the same \
         folder: {folder}.{}{}{}{} The whole conversation is in the JSONL transcript {transcript}: \
         its beginning holds the task, its end where the work stopped. Read the end of it and look \
         at the changes in the folder, then go on with the task without starting over.",
        quoted("The conversation began with", first),
        quoted("The last request was", last),
        quoted("The last thing the agent said was", last_of("agent")),
        quoted("Its note for you", pane.note.clone()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn told(lines: &[serde_json::Value], note: Option<&str>) -> String {
        let name = format!("sr-takeover-{}.jsonl", crate::bus::unique());
        let file = std::env::temp_dir().join(name);
        let text: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        std::fs::write(&file, text.join("\n")).unwrap();
        let pane = PaneState {
            transcript: Some(file.to_string_lossy().into_owned()),
            cwd: Some("/work/shop".into()),
            note: note.map(Into::into),
            ..PaneState::default()
        };
        let said = prompt(&pane, "Codex", "its account reached its usage limit");
        assert!(said.contains(&*file.to_string_lossy()));
        let _ = std::fs::remove_file(file);
        said
    }

    fn codex(role: &str, text: &str) -> serde_json::Value {
        json!({"type": "response_item", "payload": {
            "type": "message", "role": role, "content": [{"type": "input_text", "text": text}],
        }})
    }

    #[test]
    fn the_next_agent_knows_task_folder_and_state() {
        let said = told(
            &[
                codex("user", "# AGENTS.md instructions\n\nBe brief."),
                codex("user", "<environment_context>x</environment_context>"),
                codex("user", "Translate the menu"),
                codex("assistant", "Starting."),
                codex("user", "Now the footer too"),
                codex("assistant", "The menu is done, the footer is open."),
            ],
            Some("Check the French"),
        );
        for part in [
            "from a Codex agent",
            "/work/shop",
            "began with: «Translate the menu»",
            "last request was: «Now the footer too»",
            "said was: «The menu is done, the footer is open.»",
            "note for you: «Check the French»",
        ] {
            assert!(said.contains(part), "{part} is missing in {said}");
        }
        assert!(!said.contains("Be brief") && !said.contains("environment_context"));
    }

    #[test]
    fn a_claude_conversation_is_told_the_same_way() {
        let line = |kind: &str, text: &str| json!({"type": kind, "message": {"content": text}});
        let said = told(
            &[
                line("user", "Fix the login"),
                line("assistant", "The test is red."),
            ],
            None,
        );
        assert!(said.contains("began with: «Fix the login»"));
        assert!(said.contains("said was: «The test is red.»"));
        assert!(!said.contains("last request") && !said.contains("note for you"));
    }

    #[test]
    fn a_task_in_a_file_is_named_again() {
        let task = "[shellrunner] New task from Lead. It stands in the file /x.md: read it.";
        assert!(told(&[codex("user", task)], None).contains("in the file /x.md"));
        let task = "[shellrunner] New task from Lead.";
        assert!(!told(&[codex("user", task)], None).contains("began with"));
    }

    #[test]
    fn long_texts_are_cut() {
        let said = told(&[codex("user", &"ä".repeat(9000))], None);
        assert!(said.contains(" […]»") && said.chars().count() < 3000);
    }
}
