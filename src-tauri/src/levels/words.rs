//! Takes a shell line apart into its simple commands.

use std::ops::Range;
use std::path::PathBuf;

/// Words in front of a command that do not change which program runs.
const SKIPPED: [&str; 18] = [
    "sudo", "env", "command", "builtin", "nohup", "time", "&", "if", "then", "elif", "else",
    "while", "until", "do", "!", "exec", "coproc", "stdbuf",
];

/// Commands after which a line may mean something else than its words say.
const REDEFINES: [&str; 8] = [
    "case", "function", "alias", "unalias", "hash", "enable", "shopt", "setopt",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word {
    pub text: String,
    /// The shell puts something in place of a part of it.
    pub live: bool,
    /// That part is not quoted, so it may become several words.
    pub splits: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Command {
    /// Without leading variable assignments.
    pub words: Vec<Word>,
    /// Operator and target, as `>` and `out.txt`.
    pub redirects: Vec<(String, Word)>,
    /// Indices into `Line::heredocs`.
    pub heredocs: Vec<usize>,
    /// The frames of the parentheses and substitutions inside it.
    pub inner: Vec<usize>,
    pub piped: bool,
    pub pipes: bool,
    /// It ended at a brace, so the shell may read on where this does not.
    pub cut: bool,
    /// Only the words after a substitution, which start a command if that gives nothing.
    pub tail: bool,
    /// The parentheses or substitution it stands in; 0 is the line itself.
    pub frame: usize,
    /// The folder it runs in, once that is known.
    pub dir: Option<PathBuf>,
}

#[derive(Debug)]
pub struct Heredoc {
    /// In characters.
    pub body: Range<usize>,
    pub quoted: bool,
}

#[derive(Debug, Default)]
pub struct Line {
    /// An inner command comes before the one around it.
    pub commands: Vec<Command>,
    pub heredocs: Vec<Heredoc>,
    /// The frame around each frame.
    pub parents: Vec<usize>,
    /// Something in it could end a quote or a heredoc elsewhere than found here.
    pub doubt: bool,
    /// A part of it may still run while what stands behind it does.
    pub later: bool,
}

#[derive(Default)]
struct Frame {
    id: usize,
    closer: char,
    quote_after: Option<char>,
    substitutes: bool,
    command: Command,
    word: Word,
    begun: bool,
    redirect: Option<String>,
    tail: Option<(usize, usize)>,
    ended: Vec<usize>,
}

struct Pending {
    delimiter: String,
    dash: bool,
    quoted: bool,
    frame: usize,
    id: usize,
}

struct Reader {
    chars: Vec<char>,
    at: usize,
    quote: Option<char>,
    frames: Vec<Frame>,
    pending: Vec<Pending>,
    line: Line,
    posix: bool,
    heredocs: bool,
}

const ANSI: char = 'a';

/// `posix` reads as bash does, otherwise as PowerShell. With `heredocs` their text is set apart
/// and is no command; without, it is read like the rest of the line.
pub fn read(line: &str, posix: bool, heredocs: bool) -> Line {
    let mut r = Reader {
        chars: line.chars().collect(),
        at: 0,
        quote: None,
        frames: vec![Frame::default()],
        pending: Vec::new(),
        line: Line {
            parents: vec![0],
            ..Line::default()
        },
        posix,
        heredocs,
    };
    while r.at < r.chars.len() {
        r.step();
    }
    r.line.doubt |= r.quote.is_some() || r.frames.len() > 1 || !r.pending.is_empty();
    while r.frames.len() > 1 {
        r.close();
    }
    r.end_command();
    r.line
}

impl Reader {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).copied()
    }

    fn top(&mut self) -> &mut Frame {
        self.frames.last_mut().expect("the line itself is a frame")
    }

    fn push(&mut self, c: char) {
        let top = self.top();
        top.begun = true;
        top.word.text.push(c);
    }

    fn find(&self, from: usize, what: &str) -> Option<usize> {
        let what: Vec<char> = what.chars().collect();
        (from..self.chars.len()).find(|i| self.chars[*i..].starts_with(&what))
    }

    fn step(&mut self) {
        let c = self.chars[self.at];
        self.at += 1;
        match self.quote {
            Some('\'') => match c {
                '\'' => self.quote = None,
                _ => self.quoted(c),
            },
            Some(ANSI) => match c {
                '\'' => self.quote = None,
                '\\' => {
                    let next = self.peek(0);
                    self.at += 1;
                    self.quoted(match next {
                        Some('n') => '\n',
                        Some('t') => '\t',
                        other => other.unwrap_or('\\'),
                    });
                }
                _ => self.quoted(c),
            },
            Some(_) => match c {
                '"' => self.quote = None,
                '\\' if self.posix => match self.peek(0) {
                    Some('\n') => self.at += 1,
                    Some(next @ ('$' | '`' | '"' | '\\')) => {
                        self.at += 1;
                        self.push(next);
                    }
                    _ => self.push(c),
                },
                '`' => self.backtick(),
                '$' => self.dollar(true),
                _ => self.quoted(c),
            },
            None => self.plain(c),
        }
    }

    fn quoted(&mut self, c: char) {
        if c == '\n' && !self.pending.is_empty() {
            self.line.doubt = true;
        }
        self.push(c);
    }

    fn plain(&mut self, c: char) {
        let last = self.at.checked_sub(2).map(|i| self.chars[i]);
        match c {
            '\\' if self.posix => match self.peek(0) {
                Some('\n') => {
                    self.line.doubt |= !self.pending.is_empty();
                    self.at += 1;
                }
                Some(next) => {
                    self.at += 1;
                    self.push(next);
                }
                None => {}
            },
            '\'' | '"' => {
                self.quote = Some(c);
                self.top().begun = true;
            }
            '@' if !self.posix && self.here_string() => {}
            '`' => self.backtick(),
            '$' => self.dollar(false),
            '#' if !self.top().begun
                && last.is_none_or(|l| l.is_whitespace() || ";&|()".contains(l)) =>
            {
                self.at = self.find(self.at, "\n").unwrap_or(self.chars.len());
            }
            ' ' | '\t' => self.end_word(),
            '\n' => {
                self.end_command();
                self.read_heredocs();
            }
            '\r' => {
                self.line.doubt |= self.heredocs;
                self.end_command();
            }
            ';' => self.end_command(),
            '&' if self.posix && self.peek(0) == Some('>') => {
                self.at += 1;
                self.operator("&>");
            }
            '&' => {
                let both = self.peek(0) == Some('&');
                self.line.later |= !both;
                self.at += usize::from(both);
                self.end_command();
            }
            '|' if self.peek(0) == Some('|') => {
                self.at += 1;
                self.end_command();
            }
            '|' => {
                self.at += usize::from(self.peek(0) == Some('&'));
                self.end_word();
                let words = &self.top().command.words;
                let group = words
                    .first()
                    .is_none_or(|w| matches!(w.text.as_str(), "done" | "fi" | "esac"));
                self.line.later |= group;
                self.top().command.pipes = true;
                self.end_command();
                self.top().command.piped = true;
            }
            '<' | '>' => self.redirect(c),
            '(' => {
                let top = self.top();
                let substitutes = top.begun || !top.command.words.is_empty();
                self.line.doubt |= matches!(self.peek(0), Some('(' | ')' | '\\'));
                self.open(')', None, substitutes);
            }
            ')' => {
                if self.frames.len() > 1 && self.top().closer == ')' {
                    self.close();
                } else {
                    self.line.doubt = true;
                    self.end_command();
                }
            }
            '{' | '}' if !self.top().begun => {
                self.top().command.cut = true;
                self.end_command();
            }
            _ => {
                let top = self.top();
                top.word.live |= "*?[".contains(c) || (c == '@' && !top.begun);
                self.line.doubt |= c == '[' && self.frames.last().is_some_and(|t| t.begun);
                self.push(c);
            }
        }
    }

    /// PowerShell's `@'` to `'@`, and `@"` to `"@` where nothing runs inside.
    fn here_string(&mut self) -> bool {
        let Some(quote @ ('\'' | '"')) = self.peek(0) else {
            return false;
        };
        let start = match (self.peek(1), self.peek(2)) {
            (Some('\n'), _) => self.at + 2,
            (Some('\r'), Some('\n')) => self.at + 3,
            _ => return false,
        };
        let Some(end) = self.find(start - 1, &format!("\n{quote}@")) else {
            return false;
        };
        let text: String = self.chars[start.min(end)..end].iter().collect();
        if quote == '"' && text.contains("$(") {
            return false;
        }
        let top = self.top();
        top.begun = true;
        top.word.live |= quote == '"' && text.contains('$');
        top.word.text.push_str(&text);
        self.at = end + 3;
        true
    }

    fn backtick(&mut self) {
        self.line.doubt = true;
        if !self.posix {
            match self.peek(0) {
                Some('\n') => {}
                Some(next) => self.push(next),
                None => {}
            }
            self.at += 1;
        } else if self.frames.len() > 1 && self.top().closer == '`' {
            self.close();
        } else {
            let quote = self.quote.take();
            self.open('`', quote, true);
        }
    }

    fn dollar(&mut self, quoted: bool) {
        match self.peek(0) {
            Some('\'') if !quoted && self.posix => {
                self.line.doubt = true;
                self.at += 1;
                self.quote = Some(ANSI);
                self.top().begun = true;
            }
            Some('(') => {
                self.line.doubt |= matches!(self.peek(1), Some('(' | '\\'));
                self.at += 1;
                let quote = self.quote.take();
                self.open(')', quote, true);
            }
            Some('{') => {
                let name = self.chars[self.at + 1..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == '_')
                    .count();
                self.line.doubt |= name == 0 || self.peek(name + 1) != Some('}');
                let top = self.top();
                top.word.live = true;
                top.word.splits |= !quoted;
                self.push('$');
            }
            next => {
                self.line.doubt |=
                    matches!(next, Some('[' | '\\')) || (!quoted && next == Some('"'));
                let live = next.is_some_and(|c| c.is_alphanumeric() || "_@*#?!-$[".contains(c));
                let top = self.top();
                top.word.live |= live;
                top.word.splits |= live && !quoted;
                self.push('$');
            }
        }
    }

    fn redirect(&mut self, c: char) {
        if c == '<' && !self.posix && self.peek(0) == Some('#') {
            self.at = self
                .find(self.at, "#>")
                .map_or(self.chars.len(), |end| end + 2);
            return;
        }
        let operators: &[&str] = if c == '<' {
            &["<<<", "<<-", "<<", "<&", "<>", "<"]
        } else {
            &[">>", ">&", ">|", ">"]
        };
        let rest: String = self.chars[self.at - 1..].iter().take(3).collect();
        let operator = operators
            .iter()
            .find(|o| rest.starts_with(**o))
            .copied()
            .unwrap_or("<");
        self.at += operator.len() - 1;
        self.operator(operator);
    }

    fn operator(&mut self, operator: &str) {
        let top = self.top();
        let number = !top.word.text.is_empty()
            && top.word.text.bytes().all(|b| b.is_ascii_digit())
            && top.redirect.is_none();
        let descriptor = number.then(|| std::mem::take(&mut top.word.text));
        if number {
            top.begun = false;
            top.word = Word::default();
        }
        let named = top.word.text.ends_with('}');
        self.end_word();
        if self.heredocs && matches!(operator, "<<" | "<<-") {
            self.line.doubt |= named;
            self.heredoc(operator == "<<-");
            return;
        }
        if self.peek(0) == Some('(') && matches!(operator, "<" | ">") {
            self.line.doubt = true;
            self.top().begun = true;
            return;
        }
        self.top().redirect = Some(match descriptor.as_deref() {
            Some(d) if d != "1" && operator.starts_with('>') => format!("{d}{operator}"),
            _ => operator.to_string(),
        });
    }

    fn heredoc(&mut self, dash: bool) {
        while matches!(self.peek(0), Some(' ' | '\t')) {
            self.at += 1;
        }
        let quote = self.peek(0).filter(|c| matches!(c, '\'' | '"'));
        self.at += usize::from(quote.is_some());
        let delimiter: String = self.chars[self.at.min(self.chars.len())..]
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric() || "_-.".contains(**c))
            .collect();
        self.at += delimiter.len();
        let closed = quote.is_none() || self.peek(0) == quote;
        self.at += usize::from(quote.is_some());
        let ends = self
            .peek(0)
            .is_none_or(|c| c.is_whitespace() || ";|&)<>".contains(c));
        if delimiter.is_empty() || !closed || !ends {
            self.line.doubt = true;
            return;
        }
        let id = self.line.heredocs.len();
        self.line.heredocs.push(Heredoc {
            body: 0..0,
            quoted: quote.is_some(),
        });
        let frame = self.top();
        frame.command.heredocs.push(id);
        let word = Word {
            text: delimiter.clone(),
            ..Word::default()
        };
        frame.command.redirects.push(("<<".into(), word));
        let frame = frame.id;
        self.pending.push(Pending {
            delimiter,
            dash,
            quoted: quote.is_some(),
            frame,
            id,
        });
    }

    fn read_heredocs(&mut self) {
        let frame = self.top().id;
        for p in std::mem::take(&mut self.pending) {
            self.line.doubt |= p.frame != frame;
            let start = self.at;
            loop {
                if self.at >= self.chars.len() {
                    self.line.doubt = true;
                    break;
                }
                let begin = self.at;
                let end = self.find(begin, "\n").unwrap_or(self.chars.len());
                let text: String = self.chars[begin..end].iter().collect();
                self.at = (end + 1).min(self.chars.len());
                let text = if p.dash {
                    text.trim_start_matches('\t')
                } else {
                    &text
                };
                if text == p.delimiter {
                    self.line.heredocs[p.id].body = start..begin;
                    break;
                }
                self.line.doubt |=
                    text.starts_with(&p.delimiter) || (!p.quoted && text.ends_with('\\'));
            }
        }
    }

    fn open(&mut self, closer: char, quote_after: Option<char>, substitutes: bool) {
        let id = self.line.parents.len();
        let top = self.top();
        let parent = top.id;
        top.command.inner.push(id);
        let piped = !substitutes && top.command.piped;
        if substitutes {
            top.begun = true;
            top.word.live = true;
            top.word.splits |= quote_after.is_none();
            top.word.text.push_str("$()");
        }
        self.line.parents.push(parent);
        self.frames.push(Frame {
            id,
            closer,
            quote_after,
            substitutes,
            command: Command {
                frame: id,
                piped,
                ..Command::default()
            },
            ..Frame::default()
        });
    }

    fn close(&mut self) {
        self.end_command();
        let Some(inner) = self.frames.pop() else {
            return;
        };
        self.line.doubt |= self.pending.iter().any(|p| p.frame == inner.id);
        self.quote = inner.quote_after;
        let own_branch = matches!(inner.ended.as_slice(), [only] if {
            let words: Vec<&str> = self.line.commands[*only].words.iter().map(|w| w.text.as_str()).collect();
            matches!(words.as_slice(), ["git", "branch", "--show-current"] | ["git", "rev-parse", "--abbrev-ref", "HEAD"])
        });
        let top = self.top();
        if inner.substitutes {
            if own_branch && top.word.text.ends_with("$()") {
                let kept = top.word.text.len() - 3;
                top.word.text.truncate(kept);
                top.word.text.push_str("HEAD");
            }
            top.tail = Some((top.command.words.len(), top.word.text.len()));
        }
    }

    fn end_word(&mut self) {
        let top = self.top();
        if !std::mem::take(&mut top.begun) {
            return;
        }
        let word = std::mem::take(&mut top.word);
        match top.redirect.take() {
            Some(operator) => top.command.redirects.push((operator, word)),
            None => top.command.words.push(word),
        }
    }

    fn end_command(&mut self) {
        self.end_word();
        let top = self.top();
        let frame = top.id;
        top.redirect = None;
        let tail = top.tail.take();
        let c = &top.command;
        if c.words.is_empty() && c.redirects.is_empty() && c.inner.is_empty() {
            return;
        }
        let fresh = Command {
            frame,
            ..Command::default()
        };
        let mut command = std::mem::replace(&mut top.command, fresh);
        let after: Vec<Word> = tail
            .and_then(|(from, offset)| {
                let mut words = command.words.get(from..)?.to_vec();
                let first = words.first_mut()?;
                first.text = first.text.get(offset..).unwrap_or("").to_string();
                Some(words)
            })
            .unwrap_or_default();
        let waits = |w: &Word| matches!(w.text.as_str(), "coproc" | "trap" | "done");
        self.line.later |= command.words.iter().any(waits);
        command.without_assignments();
        let first = command.words.first().map(|w| w.text.as_str());
        self.line.doubt |= first.is_some_and(|f| REDEFINES.contains(&f));
        let id = self.line.commands.len();
        self.line.commands.push(command);
        self.top().ended.push(id);
        if !after.is_empty() {
            let mut rest = Command {
                words: after,
                tail: true,
                frame,
                ..Command::default()
            };
            rest.without_assignments();
            self.line.commands.push(rest);
        }
    }
}

/// Whether a word is `NAME=value`.
fn assigns(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        let name = name.strip_suffix('+').unwrap_or(name);
        let name = name.split('[').next().unwrap_or(name);
        !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    })
}

impl Command {
    fn without_assignments(&mut self) {
        let skip = self
            .words
            .iter()
            .take_while(|w| {
                w.text.is_empty()
                    || assigns(&w.text)
                    || SKIPPED.contains(&w.text.to_ascii_lowercase().as_str())
            })
            .count();
        self.words.drain(..skip);
        // `$out=gh ...` in PowerShell, and `${EMPTY}gh ...` in bash.
        if let Some(first) = self.words.first_mut().filter(|w| w.text.starts_with('$')) {
            let name = first.text[1..].split('=').next().unwrap_or("").len() + 1;
            let plain = first.text[1..name]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':'));
            if plain && first.text.len() > name {
                first.text.drain(..=name);
            } else if let Some(end) = first.text.rfind('}').filter(|e| e + 1 < first.text.len()) {
                first.text.drain(..=end);
            }
        }
        if self.words.first().is_some_and(|w| w.text.is_empty()) {
            self.words.remove(0);
        }
    }

    pub fn lower(&self) -> Vec<String> {
        self.words
            .iter()
            .map(|w| w.text.to_ascii_lowercase())
            .collect()
    }
}
