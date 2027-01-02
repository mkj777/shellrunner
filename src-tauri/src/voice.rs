//! The voice conversations built into the agents' programs: how they are started and ended from
//! outside, and what the screen says about one. The sound itself never passes through shellrunner.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Start,
    Mute,
    Unmute,
    Stop,
}

impl Act {
    pub fn named(name: &str) -> Option<Act> {
        Some(match name {
            "start" => Act::Start,
            "mute" => Act::Mute,
            "unmute" => Act::Unmute,
            "stop" => Act::Stop,
            _ => return None,
        })
    }

    /// Whether the screen shows that it has happened.
    pub fn is_done(self, shown: Option<&str>) -> bool {
        match self {
            Act::Start => shown.is_some_and(|s| s != "connecting"),
            Act::Mute => shown == Some("muted"),
            Act::Unmute => shown.is_some_and(|s| s != "muted"),
            Act::Stop => shown.is_none(),
        }
    }
}

/// The line that does it. Codex and Antigravity have one command that mutes and unmutes.
pub fn command(kind: &str, act: Act) -> Option<&'static str> {
    Some(match (kind, act) {
        ("claude", Act::Start) => "/voice call",
        ("claude", Act::Mute) => "/voice mute",
        ("claude", Act::Unmute) => "/voice unmute",
        ("claude", Act::Stop) => "/voice hangup",
        ("codex", Act::Start) => "/voice",
        ("antigravity", Act::Start) => "/voice live",
        ("codex" | "antigravity", Act::Mute | Act::Unmute) => "/voice mute",
        ("codex" | "antigravity", Act::Stop) => "/voice stop",
        _ => return None,
    })
}

/// The row in which a program shows its running conversation.
fn row<'a>(kind: &str, rows: &'a str) -> Option<&'a str> {
    let last = rows.lines().rev().filter(|r| !r.trim().is_empty());
    match kind {
        "claude" => last
            .take(4)
            .find(|r| r.contains(" Call · ") || r.contains(" Call muted")),
        "codex" => last
            .take(16)
            .find(|r| r.trim_start().starts_with("voice ") && r.contains("/voice")),
        "antigravity" => last.take(16).find(|r| {
            let clock = r.trim_start().strip_prefix("● Live ");
            clock.is_some_and(|c| c.starts_with(|c: char| c.is_ascii_digit()))
        }),
        _ => None,
    }
}

/// What a running conversation does: connecting, listening, speaking, muted, or live where the
/// program says something else.
pub fn shown(kind: &str, rows: &str) -> Option<&'static str> {
    let row = row(kind, rows)?;
    let says = match kind {
        "claude" => row.rsplit_once(" Call ")?.1.trim_start_matches("· "),
        "codex" => row.split_whitespace().nth(2)?,
        _ => row.split(" · ").nth(1)?,
    };
    let says = says.split(" · ").next()?.to_lowercase();
    let known = [
        ("connecting", "connecting"),
        ("starting", "connecting"),
        ("muted", "muted"),
        ("listening", "listening"),
        ("heard", "listening"),
        ("speaking", "speaking"),
    ];
    let found = known.iter().find(|(word, _)| says.contains(word));
    Some(found.map_or("live", |(_, state)| state))
}

fn pressed(key: &str) -> Option<String> {
    let function = |n: u8| match n {
        1..=4 => Some(format!("\x1bO{}", (b'P' + n - 1) as char)),
        5 => Some("\x1b[15~".into()),
        6..=10 => Some(format!("\x1b[{}~", n + 11)),
        11 | 12 => Some(format!("\x1b[{}~", n + 12)),
        _ => None,
    };
    let one = |c: &str| (c.len() == 1).then(|| c.to_string());
    if let Some(letter) = key.strip_prefix("ctrl+") {
        let letter = one(letter)?.bytes().next()?;
        return letter
            .is_ascii_lowercase()
            .then(|| ((letter & 0x1f) as char).to_string());
    }
    match key.strip_prefix('f').and_then(|n| n.parse().ok()) {
        Some(n) => function(n),
        None if key == "esc" => Some("\x1b".into()),
        None => one(key),
    }
}

/// The keys the program names for it in its row. They work while its input holds text or its
/// agent is at work.
pub fn keys(kind: &str, rows: &str, act: Act) -> Option<String> {
    let row = row(kind, rows)?;
    let does = match act {
        Act::Start => return None,
        Act::Mute => "mute",
        Act::Unmute => "unmute",
        Act::Stop => "hang up",
    };
    let parts = row.split(" · ").flat_map(|p| p.split("   "));
    let named = parts.map(str::trim).find_map(|p| {
        let keys = p.strip_suffix(does)?;
        keys.strip_suffix(" to ").or(keys.strip_suffix(' '))
    })?;
    named.split_whitespace().map(pressed).collect()
}

/// What a program says about voice when it does not do what it was told, without what it says
/// when all is well.
fn remark(line: &str) -> Option<&str> {
    let marks = |c: char| !c.is_alphanumeric() && c != '/' && c != '"';
    let line = line.trim().trim_start_matches(marks);
    let low = line.to_lowercase();
    let about = [
        "voice",
        "call ended",
        "live mode",
        "microphone",
        "unknown mode",
    ];
    let well = [
        "/voice",
        "voice conversation started",
        "microphone muted",
        "microphone unmuted",
    ];
    let fine = well.iter().any(|w| low.starts_with(w)) || low.split_whitespace().count() < 3;
    (about.iter().any(|w| low.contains(w)) && !fine).then_some(line)
}

/// Everything the screen says about voice beside the row of a running conversation.
pub fn remarks(kind: &str, rows: &str) -> Vec<String> {
    let status = row(kind, rows);
    let lines: Vec<&str> = rows.lines().collect();
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(first) = remark(line).filter(|_| Some(*line) != status) else {
            continue;
        };
        let mut text = first.trim_end().to_string();
        let more = lines[i + 1..].iter().take(2);
        for next in more.take_while(|l| l.starts_with("  ") && !l.trim().is_empty()) {
            if text.ends_with(['.', '!', '?']) {
                break;
            }
            text.push(' ');
            text.push_str(next.trim());
        }
        found.push(text);
    }
    found
}

/// Whether a remark says that an account or this computer has no voice conversations at all.
pub fn has_none(remark: &str) -> bool {
    let low = remark.to_lowercase();
    [
        "unknown mode",
        "unknown command",
        "unrecognized command",
        "available for this account",
        "available on this computer",
        "available yet",
        "disabled by your organization",
        "turned off by enterprise",
        "voice requires",
    ]
    .iter()
    .any(|w| low.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: &str = "────────────────────────────────────────";

    fn claude(footer: &str) -> String {
        format!("● Done.\n\n{RULE}\n❯\n{RULE}\n  ⏵⏵ auto mode on  Opus 5.6  {footer}\n\n")
    }

    #[test]
    fn a_running_conversation_shows_in_the_row_of_its_program() {
        let claude = |row: &str| shown("claude", &claude(row));
        let keys = "ctrl+x m to mute · ctrl+x h to hang up";
        assert_eq!(
            claude(&format!("… Call · connecting… · {keys}")),
            Some("connecting")
        );
        assert_eq!(
            claude(&format!("… Call · reconnecting… · {keys}")),
            Some("connecting")
        );
        assert_eq!(
            claude(&format!("✔ Call · listening · {keys}")),
            Some("listening")
        );
        assert_eq!(claude(&format!("✔ Call · working · {keys}")), Some("live"));
        assert_eq!(claude("◯ Call muted · ctrl+x m to unmute"), Some("muted"));
        assert_eq!(claude("← 1 agent"), None);

        let codex = |row: &str| shown("codex", &format!("• Hi\n\n› Ask Codex\n\n {row}\n"));
        let tail = "f9 mute     /voice stop    mic ▁";
        assert_eq!(
            codex(&format!("voice ⠧ connecting    {tail}")),
            Some("connecting")
        );
        assert_eq!(
            codex(&format!("voice ● listening     {tail}")),
            Some("listening")
        );
        assert_eq!(
            codex(&format!("voice ● speaking      {tail}")),
            Some("speaking")
        );
        assert_eq!(
            codex("voice ◌ muted      f9 unmute   /voice stop"),
            Some("muted")
        );
        assert_eq!(codex("voice input is described in the docs"), None);

        let agy = |row: &str| shown("antigravity", &format!("> Ask\n  {row}\n"));
        assert_eq!(
            agy("● Live 00:00 · starting · f6 mute · esc hang up"),
            Some("connecting")
        );
        assert_eq!(
            agy("● Live 00:10 · muted · f6 unmute · f7 hang up"),
            Some("muted")
        );
        assert_eq!(agy("● Live results are in"), None);
    }

    #[test]
    fn the_keys_come_from_what_the_program_names() {
        let row = claude("✔ Call · listening · ctrl+x m to mute · ctrl+x h to hang up");
        assert_eq!(keys("claude", &row, Act::Mute).as_deref(), Some("\u{18}m"));
        assert_eq!(keys("claude", &row, Act::Stop).as_deref(), Some("\u{18}h"));
        assert_eq!(keys("claude", &row, Act::Unmute), None);
        let codex = " voice ◌ muted          f9 unmute   /voice stop    mic ▁\n";
        assert_eq!(
            keys("codex", codex, Act::Unmute).as_deref(),
            Some("\x1b[20~")
        );
        assert_eq!(keys("codex", codex, Act::Stop), None);
        let agy = "  ● Live 00:05 · listening · f6 mute · f7 hang up\n";
        assert_eq!(
            keys("antigravity", agy, Act::Stop).as_deref(),
            Some("\x1b[18~")
        );
    }

    #[test]
    fn a_program_says_why_there_is_no_conversation() {
        let said = |kind: &str, text: &str| remarks(kind, text);
        let none = "❯ /voice call\n  ⎿  Unknown mode: \"call\". Use hold, tap, or off.\n";
        let none = said("claude", none);
        assert_eq!(none, ["Unknown mode: \"call\". Use hold, tap, or off."]);
        assert!(has_none(&none[0]));
        let busy = "  ⎿  The voice service is busy. Try again shortly.\n";
        let busy = said("claude", busy);
        assert_eq!(busy, ["The voice service is busy. Try again shortly."]);
        assert!(!has_none(&busy[0]));
        let long =
            "■ Failed to start voice mode: the microphone could not\n  be opened.\n\n› Ask\n";
        assert_eq!(
            said("codex", long),
            ["Failed to start voice mode: the microphone could not be opened."]
        );
        let well = "• Voice conversation started. Use /voice mute to mute.\n› /voice stop\n voice ● listening   f9 mute   /voice stop\n";
        assert!(said("codex", well).is_empty());
    }
}
