use std::collections::VecDeque;
use std::num::NonZeroU16;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
use vt100::capture::{BasicFormattedCaptureState, RowContents};

const HISTORY: usize = 5000;
/// The most rows the history holds, however long its lines are.
const HISTORY_ROWS: usize = HISTORY * 10;

/// What a program asked the terminal for besides drawing.
#[derive(Debug, Clone, PartialEq)]
pub enum Signal {
    Title(String),
    Bell,
    Cwd(String),
    Notify {
        title: Option<String>,
        body: Option<String>,
    },
    Report(Report),
}

/// What a program says about itself with OSC 7501, the terminal program status protocol.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub app: String,
    /// `idle`, `working`, `blocked`, `done`, `error` or `clear`.
    pub state: String,
    /// What `blocked` waits for: `permission`, `question` or `auth`.
    pub kind: Option<String>,
    /// Names a part of the program, such as a dialog; none for the program itself.
    pub id: Option<String>,
}

impl Report {
    fn parse(fields: &str) -> Option<Report> {
        let mut report = Report::default();
        for (key, value) in fields.split(':').filter_map(|f| f.split_once('=')) {
            match key {
                "app" => report.app = value.into(),
                "state" => report.state = value.into(),
                "kind" => report.kind = Some(value.into()),
                "id" => report.id = Some(value.into()),
                _ => {}
            }
        }
        (!report.state.is_empty()).then_some(report)
    }
}

#[derive(Default)]
struct Events {
    history: VecDeque<(String, bool)>,
    signals: Vec<Signal>,
    replies: Vec<u8>,
    /// How many rows have left the screen at its top.
    scrolled: usize,
    /// How many lines the history holds, a wrapped one counted once.
    lines: usize,
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

impl vt100::Callbacks for Events {
    fn audible_bell(&mut self, _: &mut vt100::Screen) {
        self.signals.push(Signal::Bell);
    }

    fn set_window_title(&mut self, _: &mut vt100::Screen, title: &[u8]) {
        self.signals.push(Signal::Title(text(title)));
    }

    fn unhandled_osc(&mut self, _: &mut vt100::Screen, params: &[&[u8]]) {
        let join = |from: usize| text(&params.get(from..).unwrap_or_default().join(&b';'));
        match params.first().copied() {
            Some(b"7") => {
                if let Some(path) = file_url_path(&join(1)) {
                    self.signals.push(Signal::Cwd(path));
                }
            }
            Some(b"9") => match params.get(1).copied() {
                Some(b"9") => self
                    .signals
                    .push(Signal::Cwd(join(2).trim_matches('"').to_string())),
                Some(b"4") | None => {}
                _ => self.signals.push(Signal::Notify {
                    title: None,
                    body: Some(join(1)),
                }),
            },
            Some(b"777") if params.get(1).copied() == Some(b"notify") => {
                let body = join(3);
                self.signals.push(Signal::Notify {
                    title: params.get(2).map(|t| text(t)),
                    body: (!body.is_empty()).then_some(body),
                });
            }
            Some(b"7501") => self
                .signals
                .extend(Report::parse(&join(1)).map(Signal::Report)),
            _ => {}
        }
    }

    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        i1: Option<u8>,
        _i2: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        let first = params.first().and_then(|p| p.first()).copied().unwrap_or(0);
        match (i1, c, first) {
            (None, 'n', 6) => {
                let (row, col) = screen.cursor_position();
                self.replies
                    .extend(format!("\x1b[{};{}R", row + 1, col + 1).bytes());
            }
            (None, 'n', 5) => self.replies.extend(b"\x1b[0n"),
            (None, 'c', 0) => self.replies.extend(b"\x1b[?62;22c"),
            (Some(b'>'), 'c', 0) => self.replies.extend(b"\x1b[>0;0;0c"),
            _ => {}
        }
    }

    fn on_scroll(&mut self, row: RowContents<'_>, alternate_screen: bool) {
        if alternate_screen {
            return;
        }
        let mut state = BasicFormattedCaptureState::new();
        let mut line = String::new();
        let _ = row.write_formatted_basic(&mut line, &mut state);
        let mut again = String::new();
        let _ = row.write_formatted_basic(&mut again, &mut state);
        let wrapped = !again.starts_with('\n');
        if line.contains('\x1b') {
            line.push_str("\x1b[0m");
        }
        self.scrolled += 1;
        self.history.push_back((line, wrapped));
        // Counted in lines, so that narrowing, which makes more rows of them, forgets none.
        self.lines += usize::from(!wrapped);
        while self.lines > HISTORY || self.history.len() > HISTORY_ROWS {
            match self.history.pop_front() {
                Some((_, wrapped)) => self.lines -= usize::from(!wrapped),
                None => break,
            }
        }
    }
}

fn file_url_path(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    let path = &rest[rest.find('/')?..];
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| path.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

/// Whether `line` goes on in `next`, which starts with a wide character that
/// did not fit behind it.
fn wide_wrapped(line: &str, next: Option<&str>, cols: u16) -> bool {
    let plain = |l: &str| -> String { vt100::capture::basic_formatted_to_plain(l).collect() };
    // Chinese, Japanese and Korean only: an emoji often starts a line of its own.
    let wide =
        |c: char| c.width() == Some(2) && ('\u{1100}'..='\u{ffef}').contains(&c) && c >= '\u{2e80}';
    let rule = |l: &str| l.ends_with(|c: char| ('\u{2500}'..='\u{257f}').contains(&c));
    next.is_some_and(|next| {
        let line = plain(line);
        plain(next).chars().next().is_some_and(wide)
            && !rule(&line)
            && line.width() + 1 == cols as usize
    })
}

/// A sequence longer than this is not held back any further.
const PENDING: usize = 64 * 1024;

/// How much of `bytes` ends between two sequences and between two characters.
fn complete(bytes: &[u8]) -> usize {
    let mut i = 0;
    while i < bytes.len() {
        let length = match bytes[i] {
            0x1b => sequence(&bytes[i..]),
            0xc2..=0xf4 => {
                let want = match bytes[i] {
                    0xc2..=0xdf => 2,
                    0xe0..=0xef => 3,
                    _ => 4,
                };
                let have = bytes[i + 1..]
                    .iter()
                    .take(want - 1)
                    .take_while(|b| (0x80..0xc0).contains(*b))
                    .count()
                    + 1;
                (have == want || i + have < bytes.len()).then_some(have)
            }
            _ => Some(1),
        };
        match length {
            Some(length) => i += length,
            None if bytes.len() - i <= PENDING => return i,
            None => break,
        }
    }
    bytes.len()
}

/// The length of the escape sequence at the start of `bytes`, if it is all there.
fn sequence(bytes: &[u8]) -> Option<usize> {
    let kind = *bytes.get(1)?;
    match kind {
        b'[' => bytes[2..]
            .iter()
            .position(|b| matches!(b, 0x40..=0x7e | 0x18 | 0x1a | 0x1b))
            .map(|at| at + 2 + usize::from(bytes[at + 2] != 0x1b)),
        b']' | b'P' | b'X' | b'^' | b'_' => {
            let mut i = 2;
            loop {
                match *bytes.get(i)? {
                    0x07 if kind == b']' => return Some(i + 1),
                    0x18 | 0x1a => return Some(i + 1),
                    0x1b => return bytes.get(i + 1).map(|b| i + 2 * usize::from(*b == b'\\')),
                    _ => i += 1,
                }
            }
        }
        0x20..=0x2f => bytes[2..]
            .iter()
            .position(|b| !matches!(b, 0x20..=0x2f))
            .map(|at| at + 3),
        0x1b => Some(1),
        _ => Some(2),
    }
}

fn size(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n.max(2)).unwrap_or(NonZeroU16::MIN)
}

const ENTER_ALTERNATE: [&[u8]; 3] = [b"\x1b[?1049h", b"\x1b[?1047h", b"\x1b[?47h"];

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// The host's copy of what a terminal shows, to redraw it for a new window.
pub struct Screen {
    parser: vt100::Parser<Events>,
    primary: Option<String>,
    title: String,
    /// Whether a higher terminal keeps its first row, as ConPTY does, instead of
    /// taking rows back from the history.
    keeps_top: bool,
    /// The start of a sequence or character whose rest has not arrived yet.
    pending: Vec<u8>,
}

impl Screen {
    pub fn new(cols: u16, rows: u16) -> Screen {
        Screen {
            parser: vt100::Parser::new_with_callbacks(size(rows), size(cols), 0, Events::default()),
            primary: None,
            title: String::new(),
            pending: Vec::new(),
            keeps_top: false,
        }
    }

    /// The screen of a terminal this computer runs.
    pub fn local(cols: u16, rows: u16) -> Screen {
        let mut screen = Screen::new(cols, rows);
        screen.keeps_top = cfg!(windows);
        screen
    }

    pub fn size(&self) -> (u16, u16) {
        let (rows, cols) = self.parser.screen().size();
        (cols.get(), rows.get())
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        if (cols.max(2), rows.max(2)) == self.size() {
            return;
        }
        if self.alternate() {
            self.parser.set_size(size(rows), size(cols));
        } else {
            self.reflow(cols.max(2), rows.max(2));
        }
    }

    /// Changes the size the way terminals with reflow do, which vt100 does not:
    /// every row goes into the history, and all of it is written again at the
    /// new size, so lines wrap anew and nothing is cut off.
    fn reflow(&mut self, cols: u16, rows: u16) {
        let (old_cols, old_rows) = self.size();
        let (cursor_row, cursor_col) = self.parser.screen().cursor_position();
        let pen = self.parser.screen().attributes_formatted();
        let push = format!(
            "\x1b[m\x1b[r\x1b[{old_rows};1H{}",
            "\n".repeat(old_rows.into())
        );
        self.parser.process(push.as_bytes());

        // Logical lines, with where the cursor and the old screen start in them.
        let history = std::mem::take(&mut self.parser.callbacks_mut().history);
        self.parser.callbacks_mut().lines = 0;
        let top = history.len().saturating_sub(old_rows.into());
        let cursor_at = top + cursor_row as usize;
        let mut lines: Vec<String> = Vec::new();
        let (mut first_shown, mut cursor, mut joined) = (0, (0, 0), 0);
        let mut open = false;
        for (i, (line, wrapped)) in history.iter().cloned().enumerate() {
            if open {
                joined += 1;
                lines.last_mut().expect("an open line").push_str(&line);
            } else {
                joined = 0;
                lines.push(line.clone());
            }
            if i == top {
                first_shown = lines.len() - 1;
            }
            if i == cursor_at {
                cursor = (
                    lines.len() - 1,
                    joined * old_cols as usize + cursor_col as usize,
                );
            }
            // vt100 does not mark a row that a wide character left one column early.
            let next = history.get(i + 1).map(|(line, _)| line.as_str());
            open = wrapped || wide_wrapped(&line, next, old_cols);
        }
        let used = lines
            .iter()
            .rposition(|l| !l.is_empty())
            .map_or(0, |i| i + 1)
            .max(cursor.0 + 1);
        let blanks = lines.len() - used;

        self.parser.process(b"\x1b[H");
        self.parser.set_size(size(rows), size(cols));
        self.parser.process(b"\x1b[H\x1b[J");
        let (mut shown_from, mut cursor_to) = (0, (0, 0));
        // Where the cursor was saved when it has to end up behind the last column.
        let mut saved = None;
        for (i, line) in lines[..used].iter().enumerate() {
            if i > 0 {
                self.parser.process(b"\r\n");
            }
            let start = self.row_written();
            self.parser.process(line.as_bytes());
            if i == first_shown {
                shown_from = start;
            }
            if i == cursor.0 {
                let wraps = self.row_written() - start;
                let end = self.parser.screen().cursor_position().1 as usize;
                if end == cols as usize && cursor.1 == wraps * cols as usize + end {
                    self.parser.process(b"\x1b7");
                    saved = Some(self.parser.callbacks().scrolled);
                }
                let row = start + (cursor.1 / cols as usize).min(wraps);
                let col = if cursor.1 / cols as usize > wraps {
                    cols as usize - 1
                } else {
                    cursor.1 % cols as usize
                };
                cursor_to = (row, col);
            }
        }
        // Empty rows below stay as far as they still fit under the old screen.
        let height = (self.row_written() + 1).saturating_sub(shown_from);
        let keep = blanks.min((rows as usize).saturating_sub(height));
        self.parser.process("\r\n".repeat(keep).as_bytes());
        let pulled = shown_from.saturating_sub(self.parser.callbacks().scrolled);
        if self.keeps_top && pulled > 0 {
            let below = rows as usize - 1 - self.parser.screen().cursor_position().0 as usize;
            self.parser
                .process("\r\n".repeat(below + pulled).as_bytes());
        }
        let row = cursor_to.0.saturating_sub(self.parser.callbacks().scrolled);
        let at = match saved {
            Some(then) => match self.parser.callbacks().scrolled - then {
                0 => "\x1b8".to_string(),
                up => format!("\x1b8\x1b[{up}A"),
            },
            None => format!("\x1b[{};{}H", row + 1, cursor_to.1 + 1),
        };
        self.parser.process(at.as_bytes());
        self.parser.process(pen.as_bytes());
    }

    /// The row of the cursor, counted over everything written.
    fn row_written(&self) -> usize {
        self.parser.callbacks().scrolled + self.parser.screen().cursor_position().0 as usize
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Signal> {
        let mut whole = std::mem::take(&mut self.pending);
        whole.extend_from_slice(bytes);
        let end = complete(&whole);
        self.pending = whole.split_off(end);
        let bytes = whole.as_slice();
        if find(bytes, b"\x1b[3J").is_some() {
            self.parser.callbacks_mut().history.clear();
            self.parser.callbacks_mut().lines = 0;
        }
        let mut rest = bytes;
        while let Some(at) = ENTER_ALTERNATE
            .iter()
            .filter_map(|seq| find(rest, seq))
            .min()
        {
            self.parser.process(&rest[..at]);
            if !self.parser.screen().alternate_screen() {
                self.primary = Some(self.parser.screen().contents_formatted());
            }
            let end = (at + 1 + find(&rest[at + 1..], b"h").unwrap_or(0) + 1).min(rest.len());
            self.parser.process(&rest[at..end]);
            rest = &rest[end..];
        }
        self.parser.process(rest);
        let signals = std::mem::take(&mut self.parser.callbacks_mut().signals);
        for s in &signals {
            if let Signal::Title(t) = s {
                self.title = t.clone();
            }
        }
        signals
    }

    /// Answers to questions the program asked the terminal.
    pub fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.parser.callbacks_mut().replies)
    }

    pub fn alternate(&self) -> bool {
        self.parser.screen().alternate_screen()
    }

    /// Escape sequences that bring an empty terminal to the same view.
    pub fn snapshot(&self) -> Vec<u8> {
        let screen = self.parser.screen();
        let mut out = String::from("\x1bc");
        let history = &self.parser.callbacks().history;
        for (line, wrapped) in history {
            out.push_str(line);
            if !wrapped {
                out.push_str("\r\n");
            }
        }
        if let Some((_, wrapped)) = history.back() {
            if *wrapped {
                out.push_str("\r\n");
            }
            for _ in 1..self.size().1 {
                out.push_str("\r\n");
            }
        }
        if screen.alternate_screen() {
            if let Some(primary) = &self.primary {
                out.push_str(primary);
            }
            out.push_str("\x1b[?1049h");
        }
        out.push_str(&screen.contents_formatted());
        out.push_str(&screen.input_mode_formatted());
        if !self.title.is_empty() {
            let title: String = self.title.chars().filter(|c| !c.is_control()).collect();
            out.push_str(&format!("\x1b]0;{title}\x07"));
        }
        let mut out = out.into_bytes();
        out.extend_from_slice(&self.pending);
        out
    }

    fn visible(&self) -> Vec<(String, bool)> {
        let screen = self.parser.screen();
        let (cols, _) = self.size();
        let (cursor_row, cursor_col) = screen.cursor_position();
        screen
            .rows(0, cols)
            .enumerate()
            .map(|(i, mut row)| {
                if i == cursor_row as usize {
                    let have = row.chars().count();
                    row.extend(std::iter::repeat_n(
                        ' ',
                        (cursor_col as usize).saturating_sub(have),
                    ));
                }
                (row, screen.row_wrapped(i as u16))
            })
            .collect()
    }

    /// Whether the agent's input box holds no typed text, or `None` if no box shows.
    /// Suggestions and placeholders are drawn faint or grey and do not count.
    pub fn input_empty(&self) -> Option<bool> {
        let screen = self.parser.screen();
        let (cols, _) = self.size();
        let rows: Vec<String> = screen.rows(0, cols).collect();
        let rule = |i: &usize| rows[*i].trim_start().starts_with("───");
        let bottom = (0..rows.len()).rev().find(rule)?;
        let top = (0..bottom).rev().find(rule)?;
        // A shorter rule belongs to what was said, not to the box.
        let filled = |c: &vt100::Cell| !c.contents().trim().is_empty();
        let ends = |row: usize| {
            let mut cols = (0..cols).rev();
            cols.find(|col| screen.cell(row as u16, *col).is_some_and(filled))
        };
        if ends(top) < ends(bottom) {
            return None;
        }
        let first = rows.get(top + 1).filter(|_| top + 1 < bottom)?;
        if !first.starts_with(['❯', '>', '›']) {
            return None;
        }
        let ghost = |c: &vt100::Cell| c.dim() || grey(c.fgcolor());
        let typed = (top + 1..bottom).any(|row| {
            let at = |col: u16| screen.cell(row as u16, col);
            (0..cols).any(|col| {
                let mark = row == top + 1 && col == 0;
                !mark
                    && at(col).is_some_and(|c| {
                        // The cursor stands on the first character of a suggestion.
                        let before_ghost = || {
                            let mut rest = (col + 1..cols).filter_map(at);
                            rest.find(|n| filled(n)).is_some_and(ghost)
                        };
                        filled(c) && !ghost(c) && !(c.inverse() && before_ghost())
                    })
            })
        });
        Some(!typed)
    }

    /// What stands above the agent's input box: there a working agent keeps drawing. Below it a
    /// status line may show a clock also while the agent rests.
    pub fn text_above_box(&self) -> String {
        let text = self.screen_text();
        let rows: Vec<&str> = text.lines().collect();
        let rule = |i: &usize| rows[*i].trim_start().starts_with("───");
        let mut rules = (0..rows.len()).rev().filter(rule);
        let top = rules.nth(1).unwrap_or(rows.len());
        rows[..top].join("\n")
    }

    /// The visible screen without colors.
    pub fn screen_text(&self) -> String {
        join(self.visible())
    }

    /// The visible screen row by row. Agents fill rows up to the edge, which then look as if they
    /// went on below.
    pub fn rows_text(&self) -> String {
        join(self.visible().into_iter().map(|(row, _)| (row, false)))
    }

    /// The last lines of history and screen without colors.
    pub fn text(&self, lines: usize) -> String {
        let history = self
            .parser
            .callbacks()
            .history
            .iter()
            .filter(|_| !self.alternate())
            .map(|(line, wrapped)| {
                let plain: String = vt100::capture::basic_formatted_to_plain(line).collect();
                (plain, *wrapped)
            });
        let all = join(history.chain(self.visible()));
        let rows: Vec<&str> = all.trim_end_matches('\n').split('\n').collect();
        rows[rows.len().saturating_sub(lines)..].join("\n")
    }
}

fn grey(color: vt100::Color) -> bool {
    match color {
        vt100::Color::Idx(i) => i == 8 || (239..=249).contains(&i),
        vt100::Color::Rgb(r, g, b) => {
            let (low, high) = (r.min(g).min(b), r.max(g).max(b));
            high - low <= 24 && (70..=180).contains(&high)
        }
        vt100::Color::Default => false,
    }
}

fn join(rows: impl IntoIterator<Item = (String, bool)>) -> String {
    let mut out = String::new();
    for (row, wrapped) in rows {
        out.push_str(&row);
        if !wrapped {
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replay(of: &Screen) -> Screen {
        let (cols, rows) = of.size();
        let mut s = Screen::new(cols, rows);
        s.feed(&of.snapshot());
        s
    }

    fn boxed(input: &str) -> Option<bool> {
        titled(&format!("{} title ─", "─".repeat(40)), input)
    }

    fn titled(top: &str, input: &str) -> Option<bool> {
        let mut s = Screen::new(60, 12);
        let rule = "─".repeat(40);
        s.feed(
            format!("● done\r\n\r\n{top}\r\n{input}\r\n{rule}\r\n  c1 5h 7d\r\n  auto mode on")
                .as_bytes(),
        );
        s.input_empty()
    }

    #[test]
    fn a_program_reports_its_state() {
        let mut s = Screen::new(60, 12);
        let report = |state: &str, kind: Option<&str>, id: Option<&str>| {
            Signal::Report(Report {
                app: "codex".into(),
                state: state.into(),
                kind: kind.map(Into::into),
                id: id.map(Into::into),
            })
        };
        assert_eq!(
            s.feed(b"\x1b]7501;state=working:app=codex\x1b\\"),
            [report("working", None, None)]
        );
        assert_eq!(
            s.feed(b"\x1b]7501;state=blocked:app=codex:kind=permission:id=startup/trust\x07"),
            [report("blocked", Some("permission"), Some("startup/trust"))]
        );
        assert_eq!(s.feed(b"\x1b]7501;state=do"), []);
        assert_eq!(s.feed(b"ne:app=codex\x1b\\"), [report("done", None, None)]);
        assert_eq!(s.feed(b"\x1b]7501;app=codex\x1b\\"), []);
    }

    #[test]
    fn an_input_with_nothing_typed_is_empty() {
        assert_eq!(boxed("❯ "), Some(true));
        assert_eq!(boxed("❯\u{a0}"), Some(true));
        assert_eq!(boxed("> "), Some(true));
        assert_eq!(boxed("❯ \x1b[7m \x1b[0m"), Some(true));
    }

    #[test]
    fn suggestions_and_placeholders_are_not_typed_text() {
        for ghost in [
            "❯ \x1b[2mTry \"fix the lint errors\"\x1b[0m",
            "❯ \x1b[7mT\x1b[27m\x1b[2mry this\x1b[0m",
            "❯ \x1b[38;5;244mrun the tests\x1b[0m",
            "❯ \x1b[38;2;153;153;153mrun the tests\x1b[0m",
            "❯ \x1b[90mrun the tests\x1b[0m",
            "❯ \x1b[7mI\x1b[2m\x1b[27m want the tests\x1b[22m",
            "❯ \x1b[7m👍\x1b[2m\x1b[27m merge\x1b[22m",
        ] {
            assert_eq!(boxed(ghost), Some(true), "{ghost:?}");
        }
    }

    #[test]
    fn typed_text_is_seen_also_when_coloured_or_on_a_later_line() {
        for typed in [
            "❯ ich hab noch andere agenten laufen",
            "❯ x",
            "❯ \x1b[38;2;87;105;247m/config\x1b[0m",
            "❯ \x1b[34m@file\x1b[0m",
            "❯ \x1b[38;2;255;255;255mwhite\x1b[0m",
            "❯ \r\n  second line",
            "❯ \x1b[7my\x1b[27m",
            "❯ \x1b[7mI\x1b[27m want the tests",
            "❯ /re\x1b[7mv\x1b[2m\x1b[27miew\x1b[22m",
        ] {
            assert_eq!(boxed(typed), Some(false), "{typed:?}");
        }
    }

    #[test]
    fn an_input_is_seen_below_a_name_with_wide_characters() {
        let top = format!("{} 🤖 中文 ─", "─".repeat(30));
        assert_eq!(titled(&top, "❯ "), Some(true));
        assert_eq!(titled(&top, "❯ x"), Some(false));
        assert_eq!(titled(&"─".repeat(39), "❯ x"), None);
    }

    #[test]
    fn the_input_of_codex_is_read_like_claudes() {
        let rule = "\x1b[38;2;128;128;128;49m────────────────────\r\n";
        let codex = |input: &str| {
            let mut s = Screen::new(40, 6);
            s.feed(
                format!("{rule}\x1b[1m\x1b[39;49m›\x1b[22m {input}\x1b[0m\r\n{rule}").as_bytes(),
            );
            s.input_empty()
        };
        assert_eq!(codex("\x1b[2mAsk Codex to do anything"), Some(true));
        assert_eq!(codex("approved"), Some(false));
    }

    #[test]
    fn a_codex_approval_shows_no_input() {
        let mut s = Screen::new(60, 8);
        s.feed("  Allow the shellrunner MCP server to run tool?\r\n› 1. Allow   Run the tool\r\n  4. Cancel\r\n  enter to submit | esc to cancel".as_bytes());
        assert_eq!(s.input_empty(), None);
    }

    #[test]
    fn without_an_input_box_nothing_is_claimed() {
        let mut s = Screen::new(60, 8);
        s.feed(b"PS C:\\> ");
        assert_eq!(s.input_empty(), None);
        s.feed("\r\n───────\r\n  1. Yes\r\n───────".as_bytes());
        assert_eq!(s.input_empty(), None);
    }

    #[test]
    fn history_survives_a_new_window() {
        let mut s = Screen::new(20, 4);
        for i in 0..30 {
            s.feed(format!("line {i}\r\n").as_bytes());
        }
        s.feed(b"\x1b[31mred\x1b[0m $ ");
        let copy = replay(&s);
        assert_eq!(copy.text(100), s.text(100));
        assert!(copy.text(100).starts_with("line 0\nline 1\n"));
        assert!(copy.screen_text().contains("red $ "));
    }

    #[test]
    fn wrapped_lines_stay_one_line() {
        let mut s = Screen::new(5, 2);
        s.feed(b"abcdefghij\r\nx\r\ny\r\nz\r\n");
        assert!(
            s.text(100).starts_with("abcdefghij\nx\n"),
            "{}",
            s.text(100)
        );
        assert_eq!(replay(&s).text(100), s.text(100));
    }

    #[test]
    fn a_full_screen_program_keeps_the_shell_behind_it() {
        let mut s = Screen::new(30, 5);
        s.feed(b"shell prompt> top\r\n\x1b[?1049h\x1b[2J\x1b[2;3HUI");
        let mut copy = replay(&s);
        assert!(copy.alternate());
        assert!(copy.screen_text().contains("  UI"));
        copy.feed(b"\x1b[?1049l");
        assert!(copy.screen_text().contains("shell prompt> top"));
    }

    #[test]
    fn programs_are_answered_and_signals_reported() {
        let mut s = Screen::new(30, 5);
        let signals = s.feed(
            b"ab\x1b[6n\x1b]9;9;\"C:\\p;q\"\x1b\\\x1b]0;title\x07\x07\x1b]777;notify;T;b\x07\x1b]7;file://host/tmp/a%20b\x07",
        );
        assert_eq!(s.take_replies(), b"\x1b[1;3R");
        assert_eq!(
            signals,
            [
                Signal::Cwd(r"C:\p;q".into()),
                Signal::Title("title".into()),
                Signal::Bell,
                Signal::Notify {
                    title: Some("T".into()),
                    body: Some("b".into())
                },
                Signal::Cwd("/tmp/a b".into()),
            ]
        );
    }

    #[test]
    fn clearing_the_scrollback_clears_the_history() {
        let mut s = Screen::new(20, 3);
        s.feed(b"1\r\n2\r\n3\r\n4\r\n5\r\n");
        s.feed(b"\x1b[3J\x1b[2J\x1b[H");
        assert_eq!(s.text(100), "");
    }

    fn cells(s: &Screen) -> Vec<String> {
        let screen = s.parser.screen();
        let (cols, rows) = s.size();
        (0..rows)
            .flat_map(|row| (0..cols).map(move |col| (row, col)))
            .map(|(row, col)| {
                let c = screen.cell(row, col).unwrap();
                format!(
                    "{row},{col} {:?} {:?} {:?} {}{}{}{}",
                    c.contents(),
                    c.fgcolor(),
                    c.bgcolor(),
                    c.bold() as u8,
                    c.dim() as u8,
                    c.italic() as u8,
                    c.inverse() as u8,
                )
            })
            .filter(|c| !c.ends_with("\"\" Default Default 0000"))
            .collect()
    }

    fn assert_alike(a: &Screen, b: &Screen, when: &str) {
        assert_eq!(a.screen_text(), b.screen_text(), "{when}");
        assert_eq!(cells(a), cells(b), "{when}");
        assert_eq!(
            a.parser.screen().cursor_position(),
            b.parser.screen().cursor_position(),
            "{when}"
        );
        assert_eq!(a.text(500), b.text(500), "{when}");
    }

    const OUTPUT: [(&str, &str); 7] = [
        ("colors", "plain\r\n\x1b[1;38;5;208morange\x1b[0m \x1b[48;2;10;20;30mon blue\x1b[0m\r\n\x1b[2;3;7mdim\x1b[0m."),
        ("glyphs", "❯ ── ● ⎿ ✻ é 中文 😀 done\r\nnext ❯ 中"),
        ("cursor", "one\r\ntwo\r\nthree\x1b[2A\x1b[5Cup\x1b[2B\x1b[10Gcol\x1b[1;2Hat\x1b[K\x1b[5;1Hlast"),
        ("strings", "\x1b]0;a title é\x07a\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\b\x1b]9;note\x1b\\c"),
        ("alternate", "before\r\n\x1b[?1049h\x1b[Hfull screen\x1b[?1049l after"),
        ("modes", "\x1b[?2004h\x1b[?25l\x1b(B\x1b=x\x1b>\x1b[?25hy"),
        ("frame", "a\r\nb\r\n\x1b[?2026h\x1b[2K\x1b[1A\x1b[2K\x1b[1A\x1b[2K\x1b[G\x1b[32mA\x1b[39m\r\nB\r\n\x1b[?2026l"),
    ];

    #[test]
    fn a_window_drawn_anew_anywhere_in_the_output_shows_the_same() {
        for (name, output) in OUTPUT {
            let bytes = output.as_bytes();
            for split in 0..=bytes.len() {
                let mut host = Screen::new(30, 8);
                host.feed(&bytes[..split]);
                let mut window = replay(&host);
                host.feed(&bytes[split..]);
                window.feed(&bytes[split..]);
                assert_alike(&host, &window, &format!("{name} drawn after {split} bytes"));
            }
        }
    }

    #[test]
    fn output_arriving_byte_by_byte_looks_the_same() {
        for (name, output) in OUTPUT {
            let mut whole = Screen::new(30, 8);
            whole.feed(output.as_bytes());
            let mut pieces = Screen::new(30, 8);
            for byte in output.as_bytes() {
                pieces.feed(&[*byte]);
            }
            assert_alike(&whole, &pieces, name);
        }
    }

    fn filled(cols: u16, rows: u16, lines: usize) -> Screen {
        let mut s = Screen::new(cols, rows);
        for n in 1..=lines {
            let long = "abcdefghij".repeat(n % 7);
            s.feed(format!("\x1b[3{}m{n:02}\x1b[0m {long} 中 end{n}\r\n", n % 7 + 1).as_bytes());
        }
        s.feed("────────\r\n❯ typed".as_bytes());
        s
    }

    #[test]
    fn narrower_and_back_loses_nothing() {
        for lines in [2, 5, 30] {
            for narrow in [2, 3, 7, 11, 20, 39, 79] {
                let before = filled(80, 10, lines);
                let mut after = filled(80, 10, lines);
                after.resize(narrow.max(4), 10);
                after.resize(80, 10);
                assert_alike(
                    &before,
                    &after,
                    &format!("{lines} lines through {narrow} columns"),
                );
            }
        }
    }

    #[test]
    fn many_changes_of_size_lose_nothing() {
        let before = filled(80, 10, 25);
        let mut after = filled(80, 10, 25);
        for (cols, rows) in [
            (33, 10),
            (33, 4),
            (120, 30),
            (9, 6),
            (200, 5),
            (45, 45),
            (80, 10),
        ] {
            after.resize(cols, rows);
        }
        assert_alike(&before, &after, "after seven sizes");
    }

    #[test]
    fn a_narrowed_line_wraps_and_the_cursor_stays_in_the_text() {
        let mut s = Screen::new(20, 6);
        s.feed(b"0123456789abcdef\r\nsecond\r\n> typed");
        s.resize(10, 6);
        assert_eq!(
            s.screen_text().trim_end(),
            "0123456789abcdef\nsecond\n> typed"
        );
        assert_eq!(s.parser.screen().cursor_position(), (3, 7));
        s.feed(b"!");
        s.resize(20, 6);
        assert_eq!(
            s.screen_text().trim_end(),
            "0123456789abcdef\nsecond\n> typed!"
        );
        assert_eq!(s.parser.screen().cursor_position(), (2, 8));
    }

    #[test]
    fn a_frame_below_the_cursor_survives_a_change_of_width() {
        let mut s = Screen::new(20, 6);
        s.feed(b"top\r\n> \r\n------------\r\nstatus\x1b[2A\x1b[3G");
        for cols in [8, 40, 20] {
            s.resize(cols, 6);
        }
        assert_eq!(s.screen_text().trim_end(), "top\n> \n------------\nstatus");
        assert_eq!(s.parser.screen().cursor_position(), (1, 2));
    }

    #[test]
    fn the_current_color_and_modes_survive_a_change_of_size() {
        let mut s = Screen::new(30, 6);
        s.feed(b"\x1b[?2004h\x1b[31mred");
        s.resize(12, 6);
        s.feed(b" still");
        assert!(s.parser.screen().bracketed_paste());
        assert_eq!(
            s.parser.screen().cell(0, 4).unwrap().fgcolor(),
            vt100::Color::Idx(1)
        );
    }

    #[test]
    fn a_change_of_size_in_the_middle_of_a_sequence_damages_nothing() {
        for (name, output) in OUTPUT {
            let bytes = output.as_bytes();
            let mut undisturbed = Screen::new(30, 8);
            undisturbed.feed(bytes);
            for split in 0..=bytes.len() {
                let mut s = Screen::new(30, 8);
                s.feed(&bytes[..split]);
                s.resize(70, 12);
                s.resize(30, 8);
                s.feed(&bytes[split..]);
                assert_eq!(
                    s.screen_text(),
                    undisturbed.screen_text(),
                    "{name} resized after {split} bytes"
                );
            }
        }
    }

    #[test]
    fn a_long_history_is_reflowed_quickly() {
        let mut s = filled(200, 40, HISTORY + 100);
        let started = std::time::Instant::now();
        s.resize(150, 40);
        assert!(started.elapsed().as_secs() < 2, "{:?}", started.elapsed());
    }

    #[test]
    fn a_wide_character_at_the_edge_stays_in_its_line() {
        for cols in 4..30 {
            let mut s = Screen::new(40, 6);
            s.feed("ab中文cd中e文f中gh中".as_bytes());
            s.resize(cols, 6);
            s.resize(40, 6);
            assert_eq!(s.screen_text().trim_end(), "ab中文cd中e文f中gh中", "{cols}");
        }
    }

    #[test]
    fn a_line_without_end_keeps_the_history_bounded() {
        let mut s = Screen::new(20, 4);
        s.feed(&vec![b'x'; 20 * (HISTORY_ROWS + 100)]);
        assert!(s.parser.callbacks().history.len() <= HISTORY_ROWS);
    }

    #[test]
    fn a_line_ending_one_cell_early_is_not_joined_to_a_rule_or_an_emoji() {
        for (first, second) in [("─", "🤖 status"), ("─", "中文"), ("x", "🤖 status")] {
            let mut s = Screen::new(20, 6);
            let short = first.repeat(19);
            s.feed(format!("{short}\r\n{second}").as_bytes());
            s.resize(30, 6);
            assert_eq!(s.screen_text().trim_end(), format!("{short}\n{second}"));
        }
    }

    #[test]
    fn an_endless_sequence_is_not_held_back_for_ever() {
        let mut s = Screen::new(30, 6);
        s.feed(b"\x1b]0;");
        s.feed(&vec![b'x'; PENDING + 1]);
        assert!(s.pending.is_empty());
    }

    #[test]
    fn rows_below_the_cursor_survive_a_lower_terminal() {
        let frame = "a\r\nb\r\nc\r\nd\r\n-----\r\n> \r\n-----\r\nstatus\x1b[2A\x1b[3G";
        for less in 1..=5 {
            let mut undisturbed = Screen::new(20, 8);
            undisturbed.feed(frame.as_bytes());
            let mut s = Screen::new(20, 8);
            s.feed(frame.as_bytes());
            s.resize(20, 8 - less);
            s.resize(20, 8);
            assert_alike(&undisturbed, &s, &format!("{less} rows lower"));
        }
    }

    #[test]
    fn a_full_history_survives_narrowing_and_widening() {
        let mut s = filled(80, 10, HISTORY - 20);
        let before = s.text(HISTORY);
        s.resize(20, 10);
        s.resize(80, 10);
        assert_eq!(s.text(HISTORY), before);
    }

    fn windows(cols: u16, rows: u16) -> Screen {
        let mut s = Screen::new(cols, rows);
        s.keeps_top = true;
        for n in 1..=12 {
            s.feed(format!("line {n:02}\r\n").as_bytes());
        }
        s.feed(b"> ");
        s
    }

    #[test]
    fn a_higher_windows_terminal_takes_nothing_back_from_the_history() {
        let mut s = windows(20, 5);
        let shown = s.screen_text();
        let cursor = s.parser.screen().cursor_position();
        s.resize(20, 9);
        assert_eq!(s.screen_text().trim_end(), shown.trim_end());
        assert_eq!(s.parser.screen().cursor_position(), cursor);
        // ConPTY then paints its own screen, which starts where it did.
        s.feed(b"\x1b[H\x1b[Jline 09\r\nline 10\r\nline 11\r\nline 12\r\n> ");
        let all = s.text(100);
        for n in 1..=12 {
            assert_eq!(all.matches(&format!("line {n:02}")).count(), 1, "{all}");
        }
    }

    #[test]
    fn a_windows_terminal_loses_no_line_through_changes_of_size() {
        let lines = |s: &Screen| -> Vec<String> {
            let all = s.text(100);
            all.lines()
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect()
        };
        let before = lines(&windows(20, 5));
        let mut s = windows(20, 5);
        for (cols, rows) in [(20, 3), (20, 12), (5, 5), (60, 30), (20, 5)] {
            s.resize(cols, rows);
        }
        assert_eq!(lines(&s), before);
    }
}
