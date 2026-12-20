//! Which text of a bash line nothing runs: the heredocs that only end up in a file, a message or
//! a variable.

use super::code::{self, Kind, Source};
use super::program;
use super::words::{read, Command, Line, Word};

/// Programs that pass on or show what they read and run nothing.
const PASSING: [&str; 17] = [
    "cat", "tee", "grep", "head", "tail", "wc", "jq", "sort", "uniq", "tr", "cut", "nl", "echo",
    "printf", "diff", "pbcopy", "clip",
];

/// Programs that run text or files they are given in a way this does not follow, wherever they
/// stand in a command.
const RUNNING: [&str; 13] = [
    "bash",
    "sh",
    "zsh",
    "dash",
    "ksh",
    "fish",
    "pwsh",
    "powershell",
    "cmd",
    "eval",
    "source",
    "xargs",
    "parallel",
];

/// The same for programs whose names are common words: only at the start of a command.
const RUNNING_FIRST: [&str; 7] = [".", "ssh", "trap", "watch", "make", "just", "awk"];

const MOVING: [&str; 5] = ["cp", "mv", "ln", "install", "rsync"];

/// Files other programs run by themselves.
const RUN_BY_OTHERS: [&str; 5] = [
    "package.json",
    "build.rs",
    "conftest.py",
    "setup.py",
    "sitecustomize.py",
];

pub fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// What a file written by the line holds; none where it could be run without being named.
fn written_kind(target: &Word) -> Option<Kind> {
    let path = target.text.to_ascii_lowercase();
    if matches!(path.as_str(), "/dev/null" | "/dev/stderr" | "/dev/stdout") {
        return Some(Kind::Data);
    }
    let name = file_name(&path);
    let hidden = path
        .split(['/', '\\'])
        .any(|part| part.starts_with('.') && !matches!(part, "." | ".." | ".github"));
    if hidden || name.contains(['$', '*', '?', '(']) || RUN_BY_OTHERS.contains(&name) {
        return None;
    }
    code::kind_of_file(name).filter(|k| !matches!(k, Kind::Shell(_) | Kind::Other))
}

struct Text<'a> {
    line: &'a Line,
    /// What the text is once it is written somewhere.
    kinds: Vec<Kind>,
    /// The names of the files it ends in.
    files: Vec<String>,
    /// It ends in a file, a variable or the output, where the rest of the line could get at it.
    kept: bool,
}

impl Text<'_> {
    /// Notes a file the text ends in; false where that could be run without being named.
    fn lands(&mut self, target: &Word) -> bool {
        self.kept = true;
        self.files
            .push(file_name(&target.text).to_ascii_lowercase());
        let kind = written_kind(target);
        self.kinds.extend(kind);
        kind.is_some()
    }

    /// Follows the output of a command; false where something could run it.
    fn passes(&mut self, at: usize) -> bool {
        let line = self.line;
        let command = &line.commands[at];
        for (operator, target) in &command.redirects {
            if !operator.contains('>') || operator.starts_with('2') {
                continue;
            }
            if operator.ends_with('&') && target.text.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            if !self.lands(target) {
                return false;
            }
        }
        let words = command.lower();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        match words.first().map(|w| program(w)) {
            None | Some("read" | "export") => self.kept = true,
            Some("git") => {
                self.kept |= command.pipes;
                let mut args = command.words[1..].iter().map(|w| w.text.as_str());
                return loop {
                    match args.next() {
                        Some("commit") => break true,
                        Some("-C") => args.next(),
                        Some("-c") => match args.next() {
                            Some(set) if set.starts_with("user.") => Some(set),
                            _ => break false,
                        },
                        _ => break false,
                    };
                };
            }
            Some("gh") => {
                self.kept |= command.pipes;
                return matches!(words.get(1), Some(&("pr" | "issue")));
            }
            Some("tee") => {
                for target in command.words[1..]
                    .iter()
                    .filter(|w| !w.text.starts_with('-'))
                {
                    if !self.lands(target) {
                        return false;
                    }
                }
            }
            Some(p) if PASSING.contains(&p) => {}
            Some(_) => return false,
        }
        if command.pipes {
            let next = line.commands[at + 1..]
                .iter()
                .position(|c| c.frame == command.frame && !c.tail);
            return match next {
                Some(next) if line.commands[at + 1 + next].piped => self.passes(at + 1 + next),
                _ => false,
            };
        }
        if command.frame == 0 {
            self.kept = true;
            return true;
        }
        match line
            .commands
            .iter()
            .position(|c| c.inner.contains(&command.frame))
        {
            Some(outer) => self.passes(outer),
            None => false,
        }
    }
}

/// Whether a command could run a file or text that the line itself has put somewhere.
fn could_run(command: &Command, written: &[String]) -> bool {
    let words = command.lower();
    let Some(first) = words.first() else {
        return false;
    };
    let named = |w: &String| written.iter().any(|n| n == file_name(w));
    first.starts_with('$')
        || RUNNING_FIRST.contains(&program(first))
        || MOVING.contains(&program(first)) && words.iter().any(named)
        || words.iter().any(|w| {
            RUNNING.contains(&program(w))
                || w.starts_with("-exec")
                || w.starts_with("-ok")
                || w.contains("alias.")
                || w.contains("hookspath")
        })
        || first.contains(['/', '\\']) && named(first)
        || match code::run_by(command) {
            Some((_, Source::Files(files))) => files.iter().any(|f| f.text.contains(['$', '*'])),
            Some((_, Source::Stdin)) => {
                command.piped
                    || command
                        .redirects
                        .iter()
                        .any(|(o, _)| matches!(o.as_str(), "<" | "<<<"))
            }
            Some((_, Source::Text(text))) => text.live,
            Some((_, Source::Hidden)) => true,
            None => false,
        }
}

pub struct Split {
    /// The line without the text nothing runs.
    pub line: String,
    /// The text that counts as run, with its kind.
    pub run: Vec<(Kind, String)>,
}

/// Takes the text nothing runs out of a bash line. Where the line leaves a doubt it stays whole.
pub fn split(line: &str) -> Split {
    let whole = |run| Split {
        line: line.to_string(),
        run,
    };
    if !line.contains("<<") {
        return whole(Vec::new());
    }
    let parsed = read(line, true, true);
    if parsed.doubt || parsed.heredocs.is_empty() {
        return whole(Vec::new());
    }
    let chars: Vec<char> = line.chars().collect();
    let written: Vec<String> = parsed
        .commands
        .iter()
        .flat_map(|c| {
            c.redirects
                .iter()
                .filter(|(o, _)| o.contains('>'))
                .map(|(_, w)| w)
                .chain(
                    c.words
                        .iter()
                        .filter(|_| c.words.first().is_some_and(|w| w.text == "tee")),
                )
        })
        .map(|w| file_name(&w.text).to_ascii_lowercase())
        .collect();
    let grouped = |c: &Command| {
        let ends = match c.words.as_slice() {
            [] => true,
            [only, ..] => matches!(only.text.as_str(), "done" | "fi" | "esac"),
        };
        ends && (c.pipes || c.redirects.iter().any(|(o, _)| o.contains('>')))
    };
    let loose = parsed
        .commands
        .iter()
        .any(|c| grouped(c) || could_run(c, &written));
    let programs = parsed
        .commands
        .iter()
        .filter_map(code::run_by)
        .any(|(kind, _)| !matches!(kind, Kind::Shell(_)));
    // A file of the line that one of its interpreters runs is of that interpreter's kind.
    let run_as: Vec<(String, Kind)> = parsed
        .commands
        .iter()
        .filter_map(code::run_by)
        .filter_map(|(kind, source)| match source {
            Source::Files(files) => Some((kind, files)),
            _ => None,
        })
        .flat_map(|(kind, files)| {
            files
                .into_iter()
                .map(move |f| (file_name(&f.text).to_ascii_lowercase(), kind))
        })
        .collect();
    let mut kept = Vec::new();
    let mut run = Vec::new();
    for (at, command) in parsed.commands.iter().enumerate() {
        for id in &command.heredocs {
            let heredoc = &parsed.heredocs[*id];
            let body: String = chars[heredoc.body.clone()].iter().collect();
            let mut text = Text {
                line: &parsed,
                kinds: Vec::new(),
                files: Vec::new(),
                kept: false,
            };
            // An interpreter's own text is no shell text, whatever the rest of the line does.
            let program = match code::run_by(command) {
                Some((kind, Source::Stdin)) if !matches!(kind, Kind::Shell(_)) => Some(kind),
                _ => None,
            };
            let data = match code::run_by(command) {
                Some((kind, Source::Stdin)) => {
                    text.kinds.push(kind);
                    text.kept = true;
                    !matches!(kind, Kind::Shell(_))
                }
                Some(_) => false,
                None => text.passes(at),
            };
            let files = std::mem::take(&mut text.files);
            let ran = run_as.iter().filter(|(name, _)| files.contains(name));
            text.kinds.extend(ran.map(|(_, kind)| *kind));
            let expands = !heredoc.quoted && expands(&body);
            let runs: Vec<Kind> = text
                .kinds
                .iter()
                .copied()
                .filter(|k| code::runs_commands(*k, &body))
                .collect();
            if data && !expands && !(loose && text.kept) {
                run.extend(runs.into_iter().map(|k| (k, body.clone())));
                kept.push(heredoc.body.clone());
                continue;
            }
            run.extend(runs.into_iter().map(|k| (k, body.clone())));
            if program.is_some() && !expands {
                if loose {
                    run.push((Kind::Other, body));
                }
                kept.push(heredoc.body.clone());
                continue;
            }
            if programs {
                run.push((Kind::Other, body.clone()));
            }
            let to: Vec<&Word> = command
                .redirects
                .iter()
                .filter(|(o, _)| o.contains('>'))
                .map(|(_, w)| w)
                .collect();
            let windows = matches!(command.words.as_slice(), [only] if only.text == "cat")
                && matches!(to.as_slice(), [only] if only.text.ends_with(".ps1"))
                && !command.pipes
                && !parsed.commands.iter().any(|c| {
                    let by_powershell = matches!(
                        code::run_by(c),
                        Some((Kind::Shell(false), Source::Files(_)))
                    );
                    grouped(c) || !by_powershell && could_run(c, &written)
                });
            if windows && !expands {
                kept.push(heredoc.body.clone());
            }
            run.push((Kind::Shell(!(windows && !expands)), body));
        }
    }
    let left = chars
        .iter()
        .enumerate()
        .filter(|(i, _)| !kept.iter().any(|r| r.contains(i)))
        .map(|(_, c)| c)
        .collect();
    Split { line: left, run }
}

/// Whether bash runs something to fill in the text of an unquoted heredoc.
fn expands(body: &str) -> bool {
    body.contains('`')
        || body.contains("$(")
        || body.contains("$[")
        || body.match_indices("${").any(|(at, _)| {
            let rest = &body[at + 2..];
            let after = rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
            !after.starts_with('}') || after.len() == rest.len()
        })
}
