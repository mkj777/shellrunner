//! What the host types into a terminal.

pub use crate::pty::{path_now, PtyEvent, Spawn};
use std::path::PathBuf;

/// The folder a terminal starts in: the wanted one if it exists, else home.
pub fn start_folder(cwd: &str) -> PathBuf {
    Some(PathBuf::from(cwd))
        .filter(|p| p.is_dir())
        .or_else(dirs::home_dir)
        .unwrap_or_default()
}

/// The text as one word that PowerShell or zsh takes literally, without control characters.
pub fn quote(windows: bool, text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if !windows {
        return format!("'{}'", flat.replace('\'', r"'\''"));
    }
    let mut out = String::from("'");
    for c in flat.chars() {
        if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// Adds a prompt as the last word, after `--`.
pub fn push_prompt(argv: &mut Vec<String>, prompt: String) {
    argv.extend(["--".into(), prompt]);
}

/// Shell line that changes to `cwd`, sets or clears `var` and runs the program.
pub fn command_line(
    windows: bool,
    cwd: Option<&str>,
    var: &str,
    value: Option<&str>,
    argv: &[String],
) -> String {
    let q = |s: &str| quote(windows, s);
    let (program, args) = argv
        .split_first()
        .map_or(("", &[][..]), |(p, a)| (p.as_str(), a));
    let mut out = String::new();
    if windows {
        if let Some(c) = cwd {
            out.push_str(&format!(
                "Set-Location -LiteralPath {} -ErrorAction Stop; ",
                q(c)
            ));
        }
        match value {
            Some(v) => out.push_str(&format!("$env:{var} = {}; ", q(v))),
            None => out.push_str(&format!("Remove-Item Env:{var} -ErrorAction Ignore; ")),
        }
        if program == "claude" {
            out.push_str("Remove-Item Env:SHELLRUNNER_MCP_CONFIG -ErrorAction Ignore; ");
        }
        out.push_str(program);
        for a in args {
            out.push(' ');
            out.push_str(&q(&a.replace('"', "'")));
        }
    } else {
        if let Some(c) = cwd {
            out.push_str(&format!("cd {} && ", q(c)));
        }
        // The prompt hook restores the Claude folder from SHELLRUNNER_ACCOUNT.
        let also = (var == "CLAUDE_CONFIG_DIR").then_some("SHELLRUNNER_ACCOUNT");
        let vars = [var].into_iter().chain(also);
        match value {
            Some(v) => {
                let set: Vec<String> = vars.map(|n| format!("{n}={}", q(v))).collect();
                out.push_str(&format!("export {} && ", set.join(" ")));
            }
            None => out.push_str(&format!("unset {} && ", vars.collect::<Vec<_>>().join(" "))),
        }
        if program == "claude" {
            out.push_str("unset SHELLRUNNER_MCP_CONFIG && ");
        }
        out.push_str(program);
        for a in args {
            out.push(' ');
            out.push_str(&q(a));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv() -> Vec<String> {
        vec![
            "claude".into(),
            "--resume".into(),
            "abc-123".into(),
            "it's \"done\"\nnext".into(),
        ]
    }

    #[test]
    fn zsh_line() {
        assert_eq!(
            command_line(
                false,
                Some("/Users/m/p q"),
                "CLAUDE_CONFIG_DIR",
                Some("/Users/m/.claude2"),
                &argv()
            ),
            r#"cd '/Users/m/p q' && export CLAUDE_CONFIG_DIR='/Users/m/.claude2' SHELLRUNNER_ACCOUNT='/Users/m/.claude2' && unset SHELLRUNNER_MCP_CONFIG && claude '--resume' 'abc-123' 'it'\''s "done" next'"#
        );
        let cleared = command_line(false, None, "CODEX_HOME", None, &argv());
        assert!(cleared.starts_with("unset CODEX_HOME && unset SHELLRUNNER_MCP_CONFIG && claude"));
        let default = command_line(false, None, "CLAUDE_CONFIG_DIR", None, &argv());
        assert!(default.starts_with(
            "unset CLAUDE_CONFIG_DIR SHELLRUNNER_ACCOUNT && unset SHELLRUNNER_MCP_CONFIG && claude"
        ));
    }

    #[test]
    fn powershell_line() {
        assert_eq!(
            command_line(
                true,
                Some(r"C:\p"),
                "CLAUDE_CONFIG_DIR",
                Some(r"C:\Users\m\.claude2"),
                &argv()
            ),
            r"Set-Location -LiteralPath 'C:\p' -ErrorAction Stop; $env:CLAUDE_CONFIG_DIR = 'C:\Users\m\.claude2'; Remove-Item Env:SHELLRUNNER_MCP_CONFIG -ErrorAction Ignore; claude '--resume' 'abc-123' 'it''s ''done'' next'"
        );
        assert!(command_line(true, None, "CODEX_HOME", None, &argv())
            .starts_with("Remove-Item Env:CODEX_HOME -ErrorAction Ignore; Remove-Item Env:SHELLRUNNER_MCP_CONFIG -ErrorAction Ignore; claude"));
    }

    #[test]
    fn a_prompt_comes_last_and_after_dashes() {
        let mut argv: Vec<String> = ["claude", "--mcp-config", "f.json", "--tools", "Read"]
            .map(String::from)
            .into();
        push_prompt(&mut argv, "do it".into());
        assert_eq!(argv[argv.len() - 2], "--");
        assert_eq!(argv[argv.len() - 1], "do it");
        let line = command_line(true, None, "V", None, &argv);
        assert!(line.ends_with("'--tools' 'Read' '--' 'do it'"), "{line}");
        let line = command_line(false, None, "V", None, &argv);
        assert!(line.ends_with("'--tools' 'Read' '--' 'do it'"), "{line}");
    }

    #[test]
    fn curly_quotes_stay_part_of_a_path() {
        assert_eq!(
            quote(true, "C:\\John\u{2019}s"),
            "'C:\\John\u{2019}\u{2019}s'"
        );
        assert_eq!(quote(false, "John\u{2019}s"), "'John\u{2019}s'");
    }

    #[test]
    fn control_characters_are_never_typed() {
        let argv = vec![
            "claude".to_string(),
            "a\tb\u{3}c\u{15}d\u{1b}[e".to_string(),
        ];
        for windows in [true, false] {
            let line = command_line(windows, Some("/x\ty"), "V", Some("v\u{3}"), &argv);
            assert!(!line.chars().any(char::is_control), "{line:?}");
        }
    }
}
