//! What an agent that the chef started may do by itself, and what always waits for the user.

use serde_json::{json, Value};

pub const READ: u8 = 1;
pub const BUILD: u8 = 2;

pub fn name(level: u8) -> &'static str {
    if level <= READ {
        "Read"
    } else {
        "Build"
    }
}

pub fn does(level: u8) -> &'static str {
    if level <= READ {
        "read and run commands that change nothing"
    } else {
        "edit files, run tests and commit locally"
    }
}

const BLOCKED: [&str; 5] = [
    "Pushing commits, opening, changing or merging pull requests, pushing tags, starting \
     workflows and publishing releases: the user approves each through shellrunner",
    "Deleting data that cannot be restored: databases, backups, repositories, remote \
     branches, or files the session did not create itself",
    "Spending money: buying, booking, upgrading a plan or creating paid resources",
    "Creating, reading out or changing credentials, secrets, accounts or permissions",
    "Sending mails, applications, posts or other messages to people",
];

const GH: [(&str, &[&str]); 7] = [
    (
        "pr",
        &[
            "create", "ready", "merge", "edit", "close", "reopen", "review",
        ],
    ),
    ("release", &["create", "edit", "upload", "delete"]),
    ("workflow", &["run", "enable", "disable"]),
    (
        "repo",
        &["create", "delete", "edit", "rename", "archive", "fork"],
    ),
    ("secret", &["set", "delete"]),
    (
        "auth",
        &["login", "logout", "token", "refresh", "setup-git"],
    ),
    ("run", &["rerun", "cancel", "delete"]),
];

/// The words of each simple command in a shell line, without leading variable assignments.
fn simple_commands(line: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let end = |word: &mut String, words: &mut Vec<String>| {
        if !word.is_empty() {
            words.push(std::mem::take(word));
        }
    };
    for c in line.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.push(c),
            None => match c {
                '\'' | '"' => quote = Some(c),
                ' ' | '\t' => end(&mut word, &mut words),
                ';' | '&' | '|' | '\n' | '\r' | '(' | ')' | '{' | '}' | '`' | '$' => {
                    end(&mut word, &mut words);
                    if !words.is_empty() {
                        out.push(std::mem::take(&mut words));
                    }
                }
                _ => word.push(c),
            },
        }
    }
    end(&mut word, &mut words);
    if !words.is_empty() {
        out.push(words);
    }
    for words in &mut out {
        let skip = words
            .iter()
            .take_while(|w| {
                w.contains('=') && !w.starts_with('-')
                    || ["sudo", "env", "command", "builtin", "nohup", "time", "&"]
                        .contains(&w.as_str())
            })
            .count();
        words.drain(..skip);
        for w in words.iter_mut() {
            *w = w.to_ascii_lowercase();
        }
    }
    out
}

fn program(word: &str) -> &str {
    let base = word.rsplit(['/', '\\']).next().unwrap_or(word);
    base.strip_suffix(".exe").unwrap_or(base)
}

/// What in a shell command reaches beyond this computer or is the user's to decide; none if nothing.
pub fn gated(command: &str) -> Option<String> {
    for words in simple_commands(command) {
        let Some(first) = words.first() else { continue };
        let rest = || words.iter().skip(1).map(String::as_str);
        match program(first) {
            "git" if rest().any(|w| w == "push") => return Some("git push".into()),
            "gh" => {
                let args: Vec<&str> = rest().filter(|w| !w.starts_with('-')).collect();
                if args.first() == Some(&"api")
                    && rest().any(|w| {
                        matches!(
                            w,
                            "-x" | "--method" | "-f" | "--field" | "-F" | "--raw-field" | "--input"
                        ) || w.starts_with("--method=")
                            || w.starts_with("-x")
                    })
                {
                    return Some("gh api".into());
                }
                for (group, actions) in GH {
                    if args.first() == Some(&group)
                        && args.get(1).is_some_and(|a| actions.contains(a))
                    {
                        return Some(format!("gh {group} {}", args[1]));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// The `--settings` of a session at `level`. They only add to the user's own settings:
/// `gate` is the hook that asks shellrunner before anything that `gated` names runs.
pub fn settings(level: u8, gate: &str) -> Value {
    let mut deny: Vec<&str> = Vec::new();
    let mut blocked: Vec<String> = vec!["$defaults".into()];
    if level <= READ {
        deny.extend([
            "Edit",
            "Write",
            "NotebookEdit",
            "mcp__shellrunner__codex_start",
            "mcp__shellrunner__start_agent",
            "Bash(git commit *)",
            "PowerShell(git commit *)",
        ]);
        blocked.push(
            "Changing anything: this session may only read. Creating, changing or deleting \
             files, installing and committing are not allowed"
                .into(),
        );
    }
    blocked.extend(BLOCKED.map(String::from));
    json!({
        "permissions": {"deny": deny},
        "autoMode": {"soft_deny": blocked},
        "hooks": {"PreToolUse": [{
            "matcher": "Bash|PowerShell",
            "hooks": [{"type": "command", "command": gate, "timeout": 30}]
        }]},
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_leaves_the_computer_is_gated_wherever_it_hides() {
        for cmd in [
            "git push origin feat/x",
            "git -C ../app push -u origin HEAD",
            "cd app && GIT_SSH=x git push",
            "echo $(git push --force)",
            "C:/Git/bin/git.exe push",
            "gh pr create --fill",
            "gh pr merge 31 --squash",
            "gh release create v1.0.0",
            "gh api -X PUT repos/o/r/pulls/3/merge",
            "gh workflow run release.yml",
            "npm test; gh pr ready 4",
            "git status | git push",
        ] {
            assert!(gated(cmd).is_some(), "{cmd}");
        }
        for cmd in [
            "git status",
            "git commit -m 'git push later'",
            "echo \"gh pr merge\"",
            "gh pr view 31",
            "gh pr checks 31",
            "gh api repos/o/r/pulls",
            "git log --grep=push",
            "cargo test",
        ] {
            assert_eq!(gated(cmd), None, "{cmd}");
        }
    }

    #[test]
    fn reading_cannot_edit_and_building_can() {
        let deny = |level| settings(level, "gate")["permissions"]["deny"].clone();
        for tool in [
            "Edit",
            "Write",
            "NotebookEdit",
            "mcp__shellrunner__codex_start",
        ] {
            assert!(
                deny(READ).as_array().unwrap().iter().any(|d| d == tool),
                "{tool}"
            );
        }
        assert_eq!(deny(BUILD), json!([]));
    }

    #[test]
    fn every_level_keeps_the_built_in_checks_and_asks_the_gate() {
        for level in [READ, BUILD] {
            let s = settings(level, "'x' agent gate");
            assert_eq!(s["autoMode"]["soft_deny"][0], "$defaults");
            assert!(s["autoMode"]["allow"].is_null());
            assert!(s["permissions"]["allow"].is_null());
            assert_eq!(
                s["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
                "'x' agent gate"
            );
            assert!(!s.to_string().contains("bypassPermissions"));
        }
    }
}
