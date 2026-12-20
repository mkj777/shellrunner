//! Which program text a command runs, and whether that text reaches beyond this computer.

use super::words::{Command, Word};
use super::{program, GH};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// `true` for bash and its like, `false` for PowerShell and cmd.
    Shell(bool),
    Python,
    Js,
    /// A language whose text is not looked into: it counts as one that runs commands.
    Other,
    /// Text of which nobody can tell what runs it: only the commands it spells out count.
    Mixed,
    /// Text nothing runs.
    Data,
}

#[derive(Debug, PartialEq)]
pub enum Source {
    Files(Vec<Word>),
    Text(Word),
    Stdin,
    /// Encoded, so that nobody can read it.
    Hidden,
}

/// Programs that run what follows them.
const RUNNERS: [&str; 21] = [
    "xargs",
    "busybox",
    "parallel",
    "timeout",
    "nice",
    "ionice",
    "setsid",
    "caffeinate",
    "sudo",
    "env",
    "stdbuf",
    "nohup",
    "uv",
    "poetry",
    "pipenv",
    "npx",
    "bunx",
    "pnpm",
    "run",
    "exec",
    "dlx",
];

/// Where the system keeps its programs.
const SYSTEM: [&str; 5] = ["/usr/", "/bin/", "/sbin/", "/opt/homebrew/", "/mingw64/"];

pub fn of_the_system(path: &str) -> bool {
    SYSTEM.iter().any(|s| path.starts_with(s)) && !path.contains("..")
}

/// Whether a path starts in a folder of the system and may lead out of it again.
pub fn leaves_the_system(path: &str) -> bool {
    SYSTEM.iter().any(|s| path.starts_with(s)) && path.contains("..")
}

/// A path names a file of its own, except in the folders of the system.
pub fn runner(word: &str) -> bool {
    RUNNERS.contains(&program(word)) && (!word.contains(['/', '\\']) || of_the_system(word))
}

pub fn interpreter(word: &str) -> Option<Kind> {
    let name = word.to_ascii_lowercase();
    let name = program(&name);
    Some(match name {
        "bash" | "sh" | "zsh" | "dash" | "ksh" | "fish" | "source" | "." | "eval" => {
            Kind::Shell(true)
        }
        "pwsh" | "powershell" | "cmd" => Kind::Shell(false),
        "node" | "nodejs" | "bun" | "deno" | "tsx" | "ts-node" => Kind::Js,
        "perl" | "ruby" | "php" | "lua" | "osascript" => Kind::Other,
        _ => {
            let version = name
                .strip_prefix("python")
                .or_else(|| name.strip_prefix("pypy"));
            if name != "py" && !version?.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                return None;
            }
            Kind::Python
        }
    })
}

/// The kind of program a file name stands for; none if its ending says nothing.
pub fn kind_of_file(name: &str) -> Option<Kind> {
    let (_, ending) = name.rsplit_once('.')?;
    Some(match ending.to_ascii_lowercase().as_str() {
        "sh" | "bash" | "zsh" | "command" => Kind::Shell(true),
        "ps1" | "psm1" | "bat" | "cmd" => Kind::Shell(false),
        "py" | "pyw" => Kind::Python,
        "js" | "mjs" | "cjs" | "ts" | "mts" | "cts" | "jsx" | "tsx" => Kind::Js,
        "rb" | "pl" | "php" | "lua" => Kind::Other,
        "md" | "txt" | "json" | "jsonl" | "yml" | "yaml" | "toml" | "rs" | "css" | "scss"
        | "html" | "svg" | "xml" | "sql" | "csv" | "tsv" | "swift" | "kt" | "java" | "go" | "c"
        | "h" | "cpp" | "hpp" | "cs" | "graphql" | "patch" | "diff" | "log" | "plist" => Kind::Data,
        _ => return None,
    })
}

/// The kind of program the first line of a file names.
pub fn kind_of_text(text: &str) -> Option<Kind> {
    let line = text.strip_prefix("#!")?.lines().next()?;
    let named = line.split_whitespace().find_map(interpreter);
    Some(named.unwrap_or(Kind::Other))
}

/// Where the program of a command could stand: its first word, or behind a runner the first one
/// that can be no value of an option.
pub fn starts(command: &Command) -> Vec<usize> {
    let words = &command.words;
    let mut found = Vec::new();
    let Some(first) = words.first() else {
        return found;
    };
    let lower = first.text.to_ascii_lowercase();
    if !runner(&lower) && !lower.starts_with('-') {
        found.push(0);
        let runs = |w: &Word| matches!(w.text.as_str(), "-exec" | "-execdir" | "-ok" | "-okdir");
        found.extend(words.iter().position(runs).map(|at| at + 1));
        found.retain(|at| *at < words.len());
        return found;
    }
    let mut value = false;
    for (at, word) in words.iter().enumerate() {
        let text = word.text.to_ascii_lowercase();
        if text.starts_with('-') {
            value = true;
            continue;
        }
        let other = runner(&text)
            || text.starts_with(|c: char| c.is_ascii_digit())
            || text.contains('=') && !text.contains(['/', '\\']);
        if !other {
            found.push(at);
            if !value && !text.starts_with('$') {
                break;
            }
        }
        value = false;
    }
    found
}

pub fn interpreter_at(command: &Command) -> Option<usize> {
    let named = |at: &usize| interpreter(&command.words[*at].text).is_some();
    starts(command).into_iter().find(named)
}

/// What an interpreter at the start of a command runs; none if the command starts no interpreter.
pub fn run_by(command: &Command) -> Option<(Kind, Source)> {
    let words = &command.words;
    let start = interpreter_at(command)?;
    let kind = interpreter(&words[start].text)?;
    let name = words[start].text.to_ascii_lowercase();
    let args = &words[start + 1..];
    let source = match (kind, program(&name)) {
        (_, "source" | ".") => args.first().cloned().map(|w| Source::Files(vec![w])),
        (_, "eval") => Some(Source::Text(Word {
            text: args
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            live: args.iter().any(|w| w.live),
            splits: false,
        })),
        (Kind::Shell(true), _) => posix_source(args),
        (Kind::Shell(false), "cmd") => args
            .iter()
            .position(|w| matches!(w.text.to_ascii_lowercase().as_str(), "/c" | "/k"))
            .and_then(|at| args.get(at + 1))
            .map(|w| match kind_of_file(&w.text) {
                Some(Kind::Shell(_)) => Source::Files(vec![w.clone()]),
                _ => Source::Text(w.clone()),
            }),
        (Kind::Shell(false), _) => powershell_source(args),
        (Kind::Python, _) => python_source(args),
        _ => script_source(args),
    };
    Some((kind, source.unwrap_or(Source::Stdin)))
}

fn posix_source(args: &[Word]) -> Option<Source> {
    let mut args = args.iter();
    let mut text = false;
    while let Some(w) = args.next() {
        let flag = w.text.as_str();
        if flag == "-" || flag == "--" {
            continue;
        }
        if matches!(flag, "--rcfile" | "--init-file") {
            args.next();
        } else if flag.starts_with('-') && !flag.starts_with("--") || flag.starts_with('+') {
            text |= flag.starts_with('-') && flag.contains('c');
            if flag.contains(['o', 'O']) {
                args.next();
            }
            if flag.contains('s') && !text {
                return Some(Source::Stdin);
            }
        } else if !flag.starts_with("--") {
            return Some(if text {
                Source::Text(w.clone())
            } else {
                Source::Files(vec![w.clone()])
            });
        }
    }
    None
}

fn powershell_source(args: &[Word]) -> Option<Source> {
    let mut args = args.iter();
    while let Some(w) = args.next() {
        let lower = w.text.to_ascii_lowercase();
        let Some(flag) = lower.strip_prefix('-') else {
            return Some(match kind_of_file(&w.text) {
                Some(Kind::Shell(_)) => Source::Files(vec![w.clone()]),
                _ => Source::Text(w.clone()),
            });
        };
        let is = |name: &str, least: usize| flag.len() >= least && name.starts_with(flag);
        if is("file", 1) {
            return args.next().cloned().map(|w| Source::Files(vec![w]));
        } else if is("command", 1) {
            return args.next().cloned().map(Source::Text);
        } else if flag == "ec" || is("encodedcommand", 1) {
            return Some(Source::Hidden);
        } else if flag == "ep"
            || flag == "wd"
            || is("executionpolicy", 2)
            || is("windowstyle", 1)
            || is("workingdirectory", 2)
            || is("inputformat", 2)
            || is("outputformat", 1)
            || is("configurationname", 3)
            || is("settingsfile", 2)
            || is("version", 1)
        {
            args.next();
        }
    }
    None
}

fn python_source(args: &[Word]) -> Option<Source> {
    let mut args = args.iter();
    while let Some(w) = args.next() {
        let flag = w.text.as_str();
        if flag == "-" {
            return Some(Source::Stdin);
        } else if flag.starts_with("--") {
            continue;
        } else if let Some(letters) = flag.strip_prefix('-') {
            match letters.find(['c', 'm', 'W', 'X']) {
                Some(at) if letters[at..].starts_with('c') => {
                    let attached = &letters[at + 1..];
                    return if attached.is_empty() {
                        args.next().cloned().map(Source::Text)
                    } else {
                        Some(Source::Text(Word {
                            text: attached.into(),
                            live: w.live,
                            splits: w.splits,
                        }))
                    };
                }
                Some(at) if letters[at..].starts_with('m') => return Some(Source::Files(vec![])),
                Some(at) if at + 1 == letters.len() => {
                    args.next();
                }
                _ => {}
            }
        } else {
            return Some(Source::Files(vec![w.clone()]));
        }
    }
    None
}

fn script_source(args: &[Word]) -> Option<Source> {
    let test = args.iter().any(|w| w.text == "--test");
    let mut files = Vec::new();
    let mut args = args.iter();
    while let Some(w) = args.next() {
        let flag = w.text.as_str();
        if flag == "-" {
            return Some(Source::Stdin);
        }
        if matches!(
            flag,
            "-e" | "--eval" | "-p" | "--print" | "-pe" | "-E" | "-ne" | "-ple" | "eval"
        ) {
            return args.next().cloned().map(Source::Text);
        }
        if let Some((_, text)) = flag
            .split_once('=')
            .filter(|(f, _)| matches!(*f, "--eval" | "--print"))
        {
            return Some(Source::Text(Word {
                text: text.into(),
                live: w.live,
                splits: w.splits,
            }));
        }
        if matches!(
            flag,
            "-r" | "--require" | "--import" | "--loader" | "-C" | "--conditions" | "--env-file"
        ) {
            files.extend(args.next().cloned());
        } else if !flag.starts_with('-') && flag != "run" {
            files.push(w.clone());
            if !test {
                break;
            }
        }
    }
    (!files.is_empty() || test).then_some(Source::Files(files))
}

/// Whether a program of this kind could start another program or code that is not in its text.
pub fn runs_commands(kind: Kind, text: &str) -> bool {
    match kind {
        Kind::Data => false,
        Kind::Python => !python_only_works_on_files(text),
        Kind::Js => !js_only_works_on_files(text),
        Kind::Shell(_) | Kind::Other | Kind::Mixed => true,
    }
}

fn identifiers(code: &str) -> impl Iterator<Item = &str> {
    code.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '$')
        .filter(|w| !w.is_empty())
}

/// Python without its comments and the text of its strings; none where a string cannot be told
/// from code for sure.
fn python_code(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut code = String::new();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        if c == '#' {
            while at < chars.len() && chars[at] != '\n' {
                at += 1;
            }
            continue;
        }
        if !matches!(c, '\'' | '"') {
            code.push(c);
            at += 1;
            continue;
        }
        let letters = code.len()
            - code
                .trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_')
                .len();
        let prefix = code[code.len() - letters..].to_ascii_lowercase();
        let formatted = prefix.len() <= 2 && prefix.contains(['f', 't']);
        let triple = chars[at..].starts_with(&[c, c, c]);
        at += if triple { 3 } else { 1 };
        let mut field = false;
        loop {
            let next = *chars.get(at)?;
            if field {
                match next {
                    '}' => field = false,
                    '\'' | '"' | '{' | '\\' | '\n' => return None,
                    _ => {}
                }
                code.push(if field { next } else { ' ' });
                at += 1;
            } else if next == '\\' {
                at += 2;
            } else if next == '\n' && !triple {
                return None;
            } else if next == c && !triple {
                at += 1;
                break;
            } else if next == c && chars[at..].starts_with(&[c, c, c]) {
                at += 3;
                break;
            } else if formatted && next == '{' {
                at += 1;
                if chars.get(at) == Some(&'{') {
                    at += 1;
                } else {
                    field = true;
                    code.push(' ');
                }
            } else {
                at += 1;
            }
        }
        code.push(' ');
    }
    (code.is_ascii() && !code.contains('\\')).then_some(code)
}

fn python_only_works_on_files(text: &str) -> bool {
    const MODULES: [&str; 29] = [
        "re",
        "json",
        "sys",
        "io",
        "pathlib",
        "textwrap",
        "string",
        "math",
        "datetime",
        "time",
        "collections",
        "itertools",
        "functools",
        "typing",
        "dataclasses",
        "difflib",
        "hashlib",
        "base64",
        "csv",
        "glob",
        "shutil",
        "unicodedata",
        "tomllib",
        "copy",
        "enum",
        "random",
        "struct",
        "statistics",
        "uuid",
    ];
    const REACHES: [&str; 25] = [
        "os",
        "nt",
        "posix",
        "subprocess",
        "exec",
        "eval",
        "compile",
        "getattr",
        "globals",
        "locals",
        "vars",
        "builtins",
        "importlib",
        "ctypes",
        "modules",
        "system",
        "popen",
        "startfile",
        "pty",
        "runpy",
        "breakpoint",
        "loader",
        "attrgetter",
        "methodcaller",
        "spawn",
    ];
    let Some(code) = python_code(text) else {
        return false;
    };
    let reaches = identifiers(&code).any(|w| {
        w.starts_with("__") && !matches!(w, "__name__" | "__file__")
            || REACHES.contains(&w.trim_matches('_'))
    });
    !reaches
        && code
            .split(['\n', ';'])
            .filter(|line| identifiers(line).any(|w| w == "import"))
            .all(|line| {
                let words: Vec<&str> = line
                    .split(|c: char| c.is_whitespace() || c == ',' || c == ':')
                    .filter(|w| !w.is_empty())
                    .collect();
                let known = |w: &str| MODULES.contains(&w.split('.').next().unwrap_or(""));
                let Some(import) = words.iter().position(|w| *w == "import") else {
                    return false;
                };
                match words[..import].iter().position(|w| *w == "from") {
                    Some(from) => words.get(from + 1).is_some_and(|w| known(w)),
                    None => {
                        let names = line.rsplit("import").next().unwrap_or("");
                        names
                            .split(',')
                            .all(|n| n.split_whitespace().next().is_some_and(known))
                    }
                }
            })
}

fn js_only_works_on_files(text: &str) -> bool {
    const MODULES: [&str; 11] = [
        "fs",
        "fs/promises",
        "path",
        "url",
        "util",
        "os",
        "assert",
        "crypto",
        "buffer",
        "stream",
        "readline",
    ];
    const REACHES: [&str; 20] = [
        "child_process",
        "eval",
        "Function",
        "constructor",
        "binding",
        "_linkedBinding",
        "global",
        "globalThis",
        "Worker",
        "worker_threads",
        "cluster",
        "vm",
        "createRequire",
        "dlopen",
        "getBuiltinModule",
        "_load",
        "mainModule",
        "Bun",
        "Deno",
        "__proto__",
    ];
    if text.contains("\\u") || text.contains("\\x") {
        return false;
    }
    if identifiers(text).any(|w| REACHES.contains(&w)) {
        return false;
    }
    // The quoted name at the start of a text, and what follows it.
    let named = |text: &str| -> Option<bool> {
        let quote = text.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
        let (name, _) = text[1..].split_once(quote)?;
        Some(MODULES.contains(&name.strip_prefix("node:").unwrap_or(name)))
    };
    let after = |word: &'static str| {
        text.match_indices(word).filter_map(move |(at, _)| {
            let part = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
            let rest = &text[at + word.len()..];
            (!text[..at].ends_with(part) && !rest.starts_with(part)).then(|| rest.trim_start())
        })
    };
    let requires = after("require").all(|rest| {
        rest.strip_prefix('(').is_some_and(|r| {
            let r = r.trim_start();
            named(r) == Some(true)
                && r[1..]
                    .split_once(['\'', '"'])
                    .is_some_and(|(_, end)| end.trim_start().starts_with(')'))
        })
    });
    let from = after("from").all(|rest| named(rest) != Some(false));
    let imports = after("import").all(|rest| {
        if rest.starts_with(".meta") {
            return true;
        }
        let name = rest.find(['\'', '"']).map(|at| &rest[at..]);
        !rest.starts_with('(') && name.and_then(named) == Some(true)
    });
    requires && from && imports
}

/// The first git or gh command in the text of a program that may run one, however its words are
/// quoted or put in a list.
pub fn names_command(text: &str) -> Option<String> {
    let text: String = text
        .chars()
        .map(|c| match c {
            ';' | '|' | '&' => ';',
            '\'' | '"' | '`' | ',' | '(' | ')' | '[' | ']' | '{' | '}' | '\\' | '$' | '+' => ' ',
            c => c.to_ascii_lowercase(),
        })
        .collect();
    text.split(';').find_map(|part| {
        let words: Vec<&str> = part.split_whitespace().collect();
        (0..words.len()).find_map(|at| {
            let args = &words[at + 1..words.len().min(at + 30)];
            match program(words[at]) {
                "git" => (args.contains(&"push") && !args.contains(&"stash"))
                    .then(|| "git push inside a program".to_string()),
                "gh" => gh_inside(args),
                _ => None,
            }
        })
    })
}

fn gh_inside(args: &[&str]) -> Option<String> {
    let group = args.iter().take(6);
    for (name, actions) in GH {
        let at = group.clone().position(|w| *w == name);
        if let Some(action) = at
            .and_then(|at| args.get(at + 1))
            .filter(|a| actions.contains(a))
        {
            return Some(format!("gh {name} {action}"));
        }
    }
    let writes = |w: &&str| {
        w.starts_with("-x")
            || w.starts_with("-f")
            || ["--method", "--field", "--raw-field", "--input"]
                .iter()
                .any(|f| w.starts_with(f))
            || matches!(*w, "post" | "put" | "patch" | "delete" | "mutation")
    };
    (args.iter().take(4).any(|w| *w == "api") && args.iter().any(writes)).then(|| "gh api".into())
}

/// Programs that build a file nobody wrote as text.
const BUILDING: [&str; 13] = [
    "cargo", "go", "gcc", "g++", "cc", "c++", "clang", "clang++", "rustc", "swiftc", "swift",
    "dotnet", "zig",
];

/// Programs that write no file unless their output is sent there.
const LEAVING: [&str; 20] = [
    "chmod",
    "ls",
    "cat",
    "test",
    "[",
    "[[",
    "head",
    "tail",
    "wc",
    "stat",
    "grep",
    "rm",
    "mkdir",
    "shellcheck",
    "echo",
    "printf",
    "cd",
    "export",
    "set",
    "true",
];

/// What git commands leave the files of the folder as they are.
const GIT_LEAVING: [&str; 14] = [
    "add",
    "status",
    "diff",
    "log",
    "commit",
    "rm",
    "blame",
    "ls-files",
    "rev-parse",
    "branch",
    "fetch",
    "push",
    "remote",
    "config",
];

/// Programs that can write any file without naming it.
const CHANGING: [&str; 7] = ["tar", "unzip", "7z", "bsdtar", "cpio", "patch", "rsync"];

/// Programs whose work is to put a file somewhere.
const MOVING: [&str; 9] = [
    "cp", "mv", "ln", "install", "tee", "curl", "wget", "dd", "sed",
];

fn name_of(command: &Command) -> String {
    let first = command.words.first().map(|w| w.text.to_ascii_lowercase());
    program(&first.unwrap_or_default()).to_string()
}

fn git_leaves(command: &Command) -> bool {
    let mut words = command.words.iter().skip(1).map(|w| w.text.as_str());
    let mut sub = words.next();
    while matches!(sub, Some("-C" | "-c")) {
        sub = words.nth(1);
    }
    sub.is_none_or(|s| GIT_LEAVING.contains(&s))
}

/// Making a Python environment writes only what comes with it.
pub fn makes_environment(command: &Command) -> bool {
    let name = name_of(command);
    (interpreter(&name).is_some() || name == "uv" || name == "virtualenv")
        && command
            .words
            .iter()
            .any(|w| matches!(w.text.as_str(), "venv" | "virtualenv"))
}

/// Whether a command could write the file at `path`, whose content is then not what is read now.
/// For a shell script any program counts that is not known to leave it alone; for other programs
/// only one that names the file to put it there.
pub fn could_write(command: &Command, path: &str, shell: bool) -> bool {
    let name = name_of(command);
    let name = name.as_str();
    if name.is_empty() || LEAVING.contains(&name) || BUILDING.contains(&name) {
        return false;
    }
    let path = path.to_ascii_lowercase();
    let parts: Vec<&str> = path
        .split(['/', '\\'])
        .filter(|p| !matches!(*p, "" | "." | ".."))
        .collect();
    let file = parts.last().copied().unwrap_or("");
    let runs: Vec<Word> = match run_by(command) {
        Some((_, Source::Files(files))) => files,
        Some(_) if shell => return true,
        Some(_) => return false,
        None => starts(command)
            .into_iter()
            .map(|at| command.words[at].clone())
            .collect(),
    };
    let names = command.words.iter().skip(1).any(|w| {
        let text = w.text.to_ascii_lowercase();
        let last = text
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next();
        !runs.contains(w)
            && (!file.is_empty() && text.contains(file) || last.is_some_and(|l| parts.contains(&l)))
    });
    if name == "git" {
        return !git_leaves(command) && (shell || names);
    }
    // Changing a line of a program is the same as an edit, which nobody asks about either.
    if MOVING.contains(&name) && names && (shell || name != "sed") {
        return true;
    }
    let flags = || command.words.iter().filter(|w| w.text.starts_with('-'));
    let folders = matches!(name, "cp" | "mv" | "ln" | "install")
        && (flags().any(|w| w.text.to_ascii_lowercase().contains(['r', 'a', 't']))
            || command.words.iter().any(|w| w.live));
    let hands_on = name == "xargs"
        && command
            .words
            .iter()
            .any(|w| MOVING.contains(&program(&w.text)) || interpreter(&w.text).is_some());
    shell
        && !makes_environment(command)
        && (names || folders || hands_on || CHANGING.contains(&name))
}

/// Whether a line so far only builds: a compiler in it, and nothing that could write text.
pub fn only_builds(line: &[Command]) -> bool {
    line.iter().any(|c| BUILDING.contains(&name_of(c).as_str()))
        && line.iter().all(|c| {
            let name = name_of(c);
            name.is_empty()
                || BUILDING.contains(&name.as_str())
                || LEAVING.contains(&name.as_str())
                || name == "git" && git_leaves(c)
        })
        && line.iter().all(|c| {
            c.redirects.iter().all(|(o, w)| {
                !o.contains('>') || o.ends_with('&') || w.text == "/dev/null" || o.starts_with('2')
            })
        })
}
