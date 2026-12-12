use std::collections::VecDeque;
use std::num::NonZeroU16;
use vt100::capture::{BasicFormattedCaptureState, RowContents};

const HISTORY: usize = 5000;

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
}

#[derive(Default)]
struct Events {
    history: VecDeque<(String, bool)>,
    signals: Vec<Signal>,
    replies: Vec<u8>,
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
        self.history.push_back((line, wrapped));
        if self.history.len() > HISTORY {
            self.history.pop_front();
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
}

impl Screen {
    pub fn new(cols: u16, rows: u16) -> Screen {
        Screen {
            parser: vt100::Parser::new_with_callbacks(size(rows), size(cols), 0, Events::default()),
            primary: None,
            title: String::new(),
        }
    }

    pub fn size(&self) -> (u16, u16) {
        let (rows, cols) = self.parser.screen().size();
        (cols.get(), rows.get())
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        self.parser.set_size(size(rows), size(cols));
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Signal> {
        if find(bytes, b"\x1b[3J").is_some() {
            self.parser.callbacks_mut().history.clear();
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
        out.into_bytes()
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

    /// Whether Claude's input box holds no typed text, or `None` if no box shows.
    /// Suggestions and placeholders are drawn faint or grey and do not count.
    pub fn input_empty(&self) -> Option<bool> {
        let screen = self.parser.screen();
        let (cols, _) = self.size();
        let rows: Vec<String> = screen.rows(0, cols).collect();
        let rule = |i: &usize| rows[*i].trim_start().starts_with("───");
        let bottom = (0..rows.len()).rev().find(rule)?;
        let top = (0..bottom).rev().find(rule)?;
        let first = rows.get(top + 1).filter(|_| top + 1 < bottom)?;
        if !first.starts_with(['❯', '>']) {
            return None;
        }
        let typed = (top + 1..bottom).any(|row| {
            (0..cols).any(|col| {
                let mark = row == top + 1 && col == 0;
                !mark
                    && screen.cell(row as u16, col).is_some_and(|c| {
                        !c.contents().trim().is_empty()
                            && !c.dim()
                            && !c.inverse()
                            && !grey(c.fgcolor())
                    })
            })
        });
        Some(!typed)
    }

    /// The visible screen without colors.
    pub fn screen_text(&self) -> String {
        join(self.visible())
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
        let mut s = Screen::new(60, 12);
        let rule = "─".repeat(40);
        s.feed(
            format!(
                "● done\r\n\r\n{rule} title ─\r\n{input}\r\n{rule}\r\n  c1 5h 7d\r\n  auto mode on"
            )
            .as_bytes(),
        );
        s.input_empty()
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
        ] {
            assert_eq!(boxed(typed), Some(false), "{typed:?}");
        }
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
}
