//! Which commands the text of a Python, JavaScript or other program starts.

use super::code::Kind;

/// What a program starts: a shell line, or something its text does not tell.
#[derive(Debug, PartialEq)]
pub enum Start {
    Line(String),
    Untold,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Name(String),
    /// A string; `None` stands for a part the program fills in.
    Text(Vec<Option<String>>),
    Sign(char),
    End,
}

/// Names that start a program, in both languages.
const ANYWHERE: [&str; 24] = [
    "Popen",
    "check_output",
    "check_call",
    "getoutput",
    "getstatusoutput",
    "create_subprocess_exec",
    "create_subprocess_shell",
    "subprocess_exec",
    "subprocess_shell",
    "popen",
    "popen2",
    "startfile",
    "posix_spawn",
    "posix_spawnp",
    "execSync",
    "execFile",
    "execFileSync",
    "spawnSync",
    "system",
    "fork_exec",
    "execv",
    "execvp",
    "execl",
    "execlp",
];

/// Python's ways to reach a program or code by another way than its name.
const HIDING: [&str; 12] = [
    "__import__",
    "__builtins__",
    "__subclasses__",
    "__globals__",
    "__getattribute__",
    "importlib",
    "runpy",
    "ctypes",
    "pty",
    "pexpect",
    "winpty",
    "ptyprocess",
];

/// The same in JavaScript, and packages that start programs.
const HIDING_JS: [&str; 10] = [
    "execa",
    "zx",
    "shelljs",
    "cross-spawn",
    "tinyexec",
    "nano-spawn",
    "node-pty",
    "_linkedBinding",
    "getBuiltinModule",
    "dlopen",
];

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

fn names(code: &str) -> impl Iterator<Item = &str> {
    code.split(|c: char| !is_name(c)).filter(|w| !w.is_empty())
}

fn starts_by_name(name: &str) -> bool {
    ANYWHERE.contains(&name) || HIDING.contains(&name) || HIDING_JS.contains(&name)
}

fn tokens(text: &str, python: bool) -> Option<Vec<Token>> {
    let chars: Vec<char> = text.chars().collect();
    let mut found: Vec<Token> = Vec::new();
    let mut depth = 0usize;
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        let next = chars.get(at + 1).copied();
        if c == '\n' {
            if depth == 0 {
                found.push(Token::End);
            }
            at += 1;
        } else if c.is_whitespace() {
            at += 1;
        } else if python && c == '#' || !python && c == '/' && next == Some('/') {
            while chars.get(at).is_some_and(|c| *c != '\n') {
                at += 1;
            }
        } else if !python && c == '/' && next == Some('*') {
            at += 2;
            while at < chars.len() && !chars[at..].starts_with(&['*', '/']) {
                at += 1;
            }
            at += 2;
        } else if is_name(c) {
            let start = at;
            while chars.get(at).is_some_and(|c| is_name(*c)) {
                at += 1;
            }
            let name: String = chars[start..at].iter().collect();
            let prefix = name.to_ascii_lowercase();
            let quoted = matches!(chars.get(at), Some('\'' | '"'));
            if python && quoted && prefix.len() <= 2 && prefix.chars().all(|c| "frbu".contains(c)) {
                let (fills, raw) = (prefix.contains('f'), prefix.contains('r'));
                let (parts, end) = string(&chars, at, true, fills, raw)?;
                found.push(Token::Text(parts));
                at = end;
            } else {
                found.push(Token::Name(name));
            }
        } else if matches!(c, '\'' | '"') || !python && c == '`' {
            let (parts, end) = string(&chars, at, python, c == '`', false)?;
            found.push(Token::Text(parts));
            at = end;
        } else if !python && c == '/' && regex_here(found.last()) {
            at = regex(&chars, at)?;
            found.push(Token::Sign('/'));
        } else {
            match c {
                '(' | '[' | '{' => depth += usize::from(python || c != '{'),
                ')' | ']' | '}' => depth = depth.saturating_sub(usize::from(python || c != '}')),
                _ => {}
            }
            found.push(if c == ';' { Token::End } else { Token::Sign(c) });
            at += 1;
        }
    }
    Some(found)
}

fn regex_here(before: Option<&Token>) -> bool {
    match before {
        None | Some(Token::End) => true,
        Some(Token::Sign(c)) => !matches!(c, ')' | ']' | '}'),
        Some(Token::Name(n)) => matches!(n.as_str(), "return" | "typeof" | "case" | "in" | "of"),
        Some(Token::Text(_)) => false,
    }
}

fn regex(chars: &[char], mut at: usize) -> Option<usize> {
    let mut class = false;
    loop {
        at += 1;
        match chars.get(at)? {
            '\\' => at += 1,
            '[' => class = true,
            ']' => class = false,
            '/' if !class => return Some(at + 1),
            '\n' => return None,
            _ => {}
        }
    }
}

/// The string that starts at `at`, and the place behind it; none if it does not end.
fn string(
    chars: &[char],
    mut at: usize,
    python: bool,
    fills: bool,
    raw: bool,
) -> Option<(Vec<Option<String>>, usize)> {
    let quote = chars[at];
    let triple = python && chars[at..].starts_with(&[quote; 3]);
    at += if triple { 3 } else { 1 };
    let mut parts = Vec::new();
    let mut text = String::new();
    loop {
        let c = *chars.get(at)?;
        if c == '\\' {
            let next = *chars.get(at + 1)?;
            match next {
                _ if raw => text.extend([c, next]),
                'n' => text.push('\n'),
                't' => text.push('\t'),
                'x' | 'u' | 'U' | 'N' | '0'..='7' => parts.push(None),
                '\n' => {}
                _ => text.push(next),
            }
            at += 2;
        } else if c == quote && (!triple || chars[at..].starts_with(&[quote; 3])) {
            parts.push(Some(text));
            return Some((parts, at + if triple { 3 } else { 1 }));
        } else if c == '\n' && !triple && quote != '`' {
            return None;
        } else if fills && python && chars[at..].starts_with(&['{', '{']) {
            text.push('{');
            at += 2;
        } else if fills && (python && c == '{' || !python && chars[at..].starts_with(&['$', '{'])) {
            parts.push(Some(std::mem::take(&mut text)));
            let start = at;
            at += usize::from(!python);
            let mut open = 0usize;
            loop {
                match chars.get(at)? {
                    '{' => open += 1,
                    '}' => open -= 1,
                    _ => {}
                }
                at += 1;
                if open == 0 {
                    break;
                }
            }
            let code: String = chars[start..at].iter().collect();
            if names(&code).any(starts_by_name) {
                return None;
            }
            parts.push(None);
        } else {
            text.push(c);
            at += 1;
        }
    }
}

/// What the text starts, as shell lines to be judged like any other.
pub fn starts(kind: Kind, text: &str) -> Vec<Start> {
    let python = match kind {
        Kind::Python => true,
        Kind::Js => false,
        Kind::Other => return other(text),
        Kind::Shell(_) | Kind::Data | Kind::Mixed => return Vec::new(),
    };
    let Some(tokens) = tokens(text, python) else {
        let named = |n: &str| starts_by_name(n) || matches!(n, "subprocess" | "child_process");
        let starts = names(text).any(named);
        return starts.then_some(Start::Untold).into_iter().collect();
    };
    let tokens = &tokens;
    Program { tokens, python }.starts()
}

/// Languages whose text is not taken apart: a word that starts programs is enough.
fn other(text: &str) -> Vec<Start> {
    const STARTS: [&str; 16] = [
        "system",
        "exec",
        "qx",
        "popen",
        "popen2",
        "popen3",
        "capture2",
        "capture3",
        "spawn",
        "passthru",
        "shell_exec",
        "proc_open",
        "pcntl_exec",
        "execute",
        "eval",
        "syscall",
    ];
    let starts = names(text).any(|n| STARTS.contains(&n))
        || text.contains('`')
        || text.contains("do shell script")
        || text.contains("%x");
    starts.then_some(Start::Untold).into_iter().collect()
}

/// The names the module that starts programs goes by, and those taken out of it.
#[derive(Default)]
struct Known<'a> {
    module: Vec<&'a str>,
    taken: Vec<&'a str>,
    used: bool,
}

fn starts_programs(module: &str) -> bool {
    matches!(module, "child_process" | "node:child_process")
}

struct Program<'a> {
    tokens: &'a [Token],
    python: bool,
}

impl<'a> Program<'a> {
    fn name(&self, at: usize) -> Option<&'a str> {
        match self.tokens.get(at) {
            Some(Token::Name(n)) => Some(n),
            _ => None,
        }
    }

    fn sign(&self, at: usize, sign: char) -> bool {
        self.tokens.get(at) == Some(&Token::Sign(sign))
    }

    fn literal(&self, at: usize) -> Option<&'a str> {
        match self.tokens.get(at) {
            Some(Token::Text(parts)) => match parts.as_slice() {
                [Some(only)] => Some(only),
                _ => None,
            },
            _ => None,
        }
    }

    /// The statements that bring in names, up to the end or the `=`.
    fn declared(&self) -> Vec<(usize, usize)> {
        let mut found: Vec<(usize, usize)> = Vec::new();
        for at in 0..self.tokens.len() {
            if found.last().is_some_and(|(_, to)| at < *to) {
                continue;
            }
            let first = at == 0
                || self.tokens[at - 1] == Token::End
                || self.python && self.sign(at - 1, ':');
            let until = |ends: &dyn Fn(usize) -> bool| {
                (at..self.tokens.len())
                    .find(|i| ends(*i))
                    .unwrap_or(self.tokens.len())
            };
            match self.name(at) {
                Some("import" | "from") if self.python && first => {
                    found.push((at, until(&|i| self.tokens[i] == Token::End)));
                }
                Some("import") if !self.python && first && !self.sign(at + 1, '(') => {
                    found.push((at, until(&|i| matches!(self.tokens[i], Token::Text(_))) + 1));
                }
                Some("const" | "let" | "var") if !self.python => {
                    found.push((at, until(&|i| self.sign(i, '='))));
                }
                _ => {}
            }
        }
        found
    }

    /// None where a name is given to them that is not followed.
    fn known(&self, declared: &[(usize, usize)]) -> Option<Known<'a>> {
        let mut known = Known::default();
        if self.python {
            for (from, to) in declared {
                let words = || (*from..*to).filter_map(|i| self.name(i));
                if self.name(*from) == Some("from") {
                    if matches!(self.name(from + 1), Some("subprocess" | "os"))
                        && !self.sign(from + 2, '.')
                    {
                        if words().any(|w| w == "as") || (*from..*to).any(|i| self.sign(i, '*')) {
                            return None;
                        }
                        let taken = words().skip_while(|w| *w != "import").skip(1);
                        known.taken.extend(taken);
                    }
                    continue;
                }
                for at in *from..*to {
                    let renamed = self.name(at + 1) == Some("as");
                    match self.name(at) {
                        Some("subprocess") => {
                            let name = self.name(if renamed { at + 2 } else { at });
                            known.module.extend(name);
                        }
                        Some("os") if renamed => return None,
                        _ => {}
                    }
                }
            }
            return Some(known);
        }
        for at in 0..self.tokens.len() {
            if !self.literal(at).is_some_and(starts_programs) {
                continue;
            }
            known.used = true;
            let called = at > 0 && self.sign(at - 1, '(');
            let at_once = called && self.sign(at + 1, ')') && self.sign(at + 2, '.');
            let from = declared
                .iter()
                .rfind(|(from, to)| *from < at && (at < *to || called && at - to <= 4));
            let (from, _) = match from {
                Some(range) if !at_once => range,
                // As in `require("...").name(`, which is seen at the name.
                None if at_once => continue,
                _ => return None,
            };
            let mut braces = false;
            for i in *from..at {
                braces |= self.sign(i, '{');
                match self.name(i) {
                    Some("import" | "const" | "let" | "var" | "from" | "require" | "await") => {}
                    Some("as") if braces => return None,
                    Some(_) if braces && self.sign(i + 1, ':') => return None,
                    Some("as") | None => {}
                    Some(n) if braces => known.taken.push(n),
                    Some(n) => known.module.push(n),
                }
            }
        }
        Some(known)
    }

    /// Whether the name at `at` gets at programs or code in a way that is not followed.
    fn hides(&self, at: usize, name: &str) -> bool {
        let member = at > 0 && self.sign(at - 1, '.');
        let owner = at.checked_sub(2).and_then(|i| self.name(i));
        let calls = self.sign(at + 1, '(');
        if self.python {
            return HIDING.contains(&name)
                || !member && calls && matches!(name, "eval" | "exec")
                || name == "modules" && owner == Some("sys");
        }
        let told = self.literal(at + 2).is_some() && (self.ends(at + 3));
        HIDING_JS.contains(&name)
            || !member && calls && matches!(name, "eval" | "Function")
            || name == "Bun" && self.sign(at + 1, '.')
            || name == "Deno" && self.name(at + 2) == Some("Command")
            || name == "binding" && owner == Some("process")
            || !member && calls && matches!(name, "require" | "import") && !told
    }

    fn ends(&self, at: usize) -> bool {
        self.sign(at, ',') || self.sign(at, ')')
    }

    fn starts(&self) -> Vec<Start> {
        let declared = self.declared();
        let Some(known) = self.known(&declared) else {
            return vec![Start::Untold];
        };
        let imports_os = declared
            .iter()
            .any(|(from, to)| (*from..*to).any(|i| self.name(i) == Some("os")));
        let mut found = Vec::new();
        for at in 0..self.tokens.len() {
            if !self.python && self.literal(at).is_some_and(|w| HIDING_JS.contains(&w)) {
                return vec![Start::Untold];
            }
            let Some(name) = self.name(at) else { continue };
            if at > 0 && matches!(self.name(at - 1), Some("def" | "function" | "class")) {
                continue;
            }
            if self.hides(at, name) {
                found.push(Start::Untold);
                continue;
            }
            if declared.iter().any(|(from, to)| (*from..*to).contains(&at)) {
                continue;
            }
            let member = at > 0 && self.sign(at - 1, '.');
            let owner = at.checked_sub(2).and_then(|i| self.name(i));
            let keyword = self.sign(at + 1, '=') && !self.sign(at + 2, '=');
            // The module itself may go by its name only to reach something in it.
            let itself = known.module.contains(&name) || self.python && imports_os && name == "os";
            if !member && itself {
                if !self.sign(at + 1, '.') && !keyword {
                    found.push(Start::Untold);
                }
                continue;
            }
            let of_module = member
                && (owner.is_some_and(|o| known.module.contains(&o))
                    || known.used
                        && at >= 5
                        && self.sign(at - 2, ')')
                        && self.literal(at - 3).is_some_and(starts_programs));
            let of_os = self.python
                && (owner == Some("os") || known.taken.contains(&name))
                && (name.starts_with("exec") || name.starts_with("spawn"));
            let starts = of_os
                || ANYWHERE.contains(&name)
                || (of_module || !member && known.taken.contains(&name)) && self.runs(name);
            if !starts {
                continue;
            }
            if self.sign(at + 1, '(') {
                found.push(self.call(at, name));
            } else if !keyword {
                found.push(Start::Untold);
            }
        }
        found
    }

    /// Whether a name of the module starts a program and is no constant, error or the like.
    fn runs(&self, name: &str) -> bool {
        if self.python {
            return matches!(name, "run" | "call");
        }
        name != "ChildProcess"
    }

    /// The words of a list, and the place behind it.
    fn list(&self, mut at: usize) -> (Vec<Option<String>>, usize) {
        let mut words = Vec::new();
        let mut depth = 0usize;
        let mut begun = false;
        let mut plain: Option<String> = None;
        while let Some(token) = self.tokens.get(at) {
            match token {
                Token::Sign(']') if depth == 0 => {
                    if begun {
                        words.push(plain);
                    }
                    return (words, at + 1);
                }
                Token::Sign(',') if depth == 0 => {
                    words.push(plain.take());
                    begun = false;
                }
                Token::Text(_) if !begun => {
                    begun = true;
                    plain = self.literal(at).map(String::from);
                }
                Token::End => {}
                other => {
                    (begun, plain) = (true, None);
                    match other {
                        Token::Sign('(' | '[' | '{') => depth += 1,
                        Token::Sign(')' | ']' | '}') => depth = depth.saturating_sub(1),
                        _ => {}
                    }
                }
            }
            at += 1;
        }
        (vec![None], at)
    }

    /// `sys.executable` or `process.execPath`.
    fn interpreter(&self, at: usize) -> Option<&'static str> {
        match (self.name(at), self.name(at + 2)) {
            (Some("sys"), Some("executable")) => Some("python"),
            (Some("process"), Some("execPath")) => Some("node"),
            _ => None,
        }
    }

    fn call(&self, at: usize, name: &str) -> Start {
        let first = at + 2;
        if self.python && self.sign(first, '[') {
            let (mut words, after) = self.list(first + 1);
            if let (Some(own), Some(word)) = (self.interpreter(first + 1), words.first_mut()) {
                *word = Some(own.into());
            }
            return if self.ends(after) {
                line(&words)
            } else {
                Start::Untold
            };
        }
        if let Some(own) = self.interpreter(first).filter(|_| !self.python) {
            return line(&self.words(own, first + 4));
        }
        let parts = match self.tokens.get(first) {
            Some(Token::Text(parts)) if self.ends(first + 1) => parts,
            _ => return Start::Untold,
        };
        let separate = if self.python {
            name.contains("exec") || name.contains("spawn")
        } else {
            !matches!(name, "exec" | "execSync")
        };
        if !separate {
            let text = parts.iter().map(|p| p.as_deref().unwrap_or("${FILLED}"));
            return Start::Line(text.collect());
        }
        match self.literal(first).filter(|_| !self.python) {
            Some(program) => {
                let mut words = self.words(program, first + 2);
                if name == "fork" {
                    words.insert(0, Some("node".into()));
                }
                line(&words)
            }
            None => Start::Untold,
        }
    }

    /// A program and the list of arguments at `at`.
    fn words(&self, program: &str, at: usize) -> Vec<Option<String>> {
        let mut words = vec![Some(program.to_string())];
        if self.sign(at, '[') {
            let (more, after) = self.list(at + 1);
            words.extend(more);
            // Something may still be done to the list, as `.concat(`.
            if !self.ends(after) {
                words.push(None);
            }
        } else if !self.sign(at, '{') && !self.sign(at, ')') && self.tokens.get(at).is_some() {
            words.push(None);
        }
        words
    }
}

/// The words as a shell line; a word that is not known becomes a variable.
fn line(words: &[Option<String>]) -> Start {
    if !matches!(words.first(), Some(Some(_))) {
        return Start::Untold;
    }
    let quoted = words.iter().map(|w| match w {
        Some(w) => format!("'{}'", w.replace('\'', "'\\''")),
        None => "\"$FILLED\"".into(),
    });
    Start::Line(quoted.collect::<Vec<_>>().join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(kind: Kind, text: &str) -> Vec<String> {
        starts(kind, text)
            .into_iter()
            .map(|s| match s {
                Start::Line(l) => l,
                Start::Untold => "?".into(),
            })
            .collect()
    }

    #[test]
    fn the_commands_of_a_program_are_found_in_its_text() {
        let python: [(&str, &[&str]); 14] = [
            (
                "import subprocess\nsubprocess.run(['git', 'log', x], cwd=d)",
                &["'git' 'log' \"$FILLED\""],
            ),
            (
                "import subprocess as s\ns.run('git status', shell=True)",
                &["git status"],
            ),
            (
                "from subprocess import run, PIPE\nrun(['ls'], stdout=PIPE)",
                &["'ls'"],
            ),
            (
                "import os\nos.system(f'git -C {d} status')",
                &["git -C ${FILLED} status"],
            ),
            ("import subprocess\nsubprocess.run(words)", &["?"]),
            ("import subprocess\nf = subprocess.run", &["?"]),
            ("import subprocess\nsubprocess.run([a, 'b'])", &["?"]),
            (
                "import subprocess, sys\nsubprocess.run([sys.executable, 'a.py'])",
                &["'python' 'a.py'"],
            ),
            ("import os\nx = getattr(os, n)", &["?"]),
            ("import subprocess\nx = [subprocess]", &["?"]),
            ("exec(open('a').read())", &["?"]),
            ("from subprocess import run as r\nr(['ls'])", &["?"]),
            (
                "import os, re\nre.compile('x'); print(os.path.join('a', 'b'), os.environ)",
                &[],
            ),
            ("print('subprocess.run(x)') # os.system(x)", &[]),
        ];
        let js: [(&str, &[&str]); 9] = [
            (
                "const { execSync } = require('child_process'); execSync('git status')",
                &["git status"],
            ),
            (
                "import { spawnSync } from 'node:child_process';\nspawnSync('git', ['log', x], { cwd })",
                &["'git' 'log' \"$FILLED\""],
            ),
            (
                "require('child_process').exec(`git log ${n}`)",
                &["git log ${FILLED}"],
            ),
            (
                "const cp = require('child_process'); cp.spawn(cmd, args)",
                &["?"],
            ),
            (
                "const { exec: e } = require('child_process'); e('x')",
                &["?"],
            ),
            ("const m = /a'b/.exec(text); console.log(m)", &[]),
            ("eval(text)", &["?"]),
            ("const x = require(name)", &["?"]),
            (
                "import fs from 'fs'; fs.writeFileSync('a', 'execSync(x)')",
                &[],
            ),
        ];
        for (text, wanted) in python {
            assert_eq!(lines(Kind::Python, text), wanted, "{text}");
        }
        for (text, wanted) in js {
            assert_eq!(lines(Kind::Js, text), wanted, "{text}");
        }
        assert_eq!(lines(Kind::Other, "print 1 + 1"), Vec::<String>::new());
        assert_eq!(lines(Kind::Other, "system(x)"), ["?"]);
    }
}
