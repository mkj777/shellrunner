//! What the user sent in a terminal, rebuilt from the keys shellrunner passed on to it.

/// Seconds a sent line proves the user's words.
pub const FRESH: f64 = 600.0;

/// The line being typed and the last one the user sent.
#[derive(Default)]
pub struct Said {
    line: Vec<char>,
    at: usize,
    /// A key changed the line in a way that cannot be followed, like the history or a completion.
    lost: bool,
    paste: bool,
    last: Option<(String, f64)>,
}

/// Compares lines as words, as terminals and transcripts differ in line ends and spaces.
fn same(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

impl Said {
    /// Follows keys the user typed; an Enter sends the line.
    pub fn keys(&mut self, data: &str, now: f64) {
        let mut chars = data.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\x1b' => {
                    let mut seq = String::new();
                    match chars.next() {
                        Some('[') => {
                            while let Some(&n) = chars.peek() {
                                chars.next();
                                seq.push(n);
                                if ('@'..='~').contains(&n) {
                                    break;
                                }
                            }
                        }
                        Some('O') => seq.extend(chars.next()),
                        Some('\r') if !self.paste => {
                            self.insert('\n');
                            continue;
                        }
                        None if self.line.is_empty() => continue,
                        _ => {
                            self.lost = true;
                            continue;
                        }
                    }
                    self.escape(&seq);
                }
                _ if self.paste => self.insert(if c == '\r' { '\n' } else { c }),
                '\r' => self.send(now),
                '\n' => self.insert('\n'),
                '\x7f' | '\x08' => {
                    if self.at > 0 {
                        self.at -= 1;
                        self.line.remove(self.at);
                    }
                }
                '\x01' => self.at = 0,
                '\x05' => self.at = self.line.len(),
                '\x15' => {
                    self.line.drain(..self.at);
                    self.at = 0;
                }
                '\x0b' => self.line.truncate(self.at),
                '\x03' => self.clear(),
                c if c.is_control() => self.lost = true,
                c => self.insert(c),
            }
        }
    }

    fn escape(&mut self, seq: &str) {
        match seq {
            "200~" => self.paste = true,
            "201~" => self.paste = false,
            "D" => self.at = self.at.saturating_sub(1),
            "C" => self.at = (self.at + 1).min(self.line.len()),
            "H" | "1~" => self.at = 0,
            "F" | "4~" => self.at = self.line.len(),
            "3~" => {
                if self.at < self.line.len() {
                    self.line.remove(self.at);
                }
            }
            "I" | "O" => {}
            _ => self.lost = true,
        }
    }

    fn insert(&mut self, c: char) {
        self.line.insert(self.at, c);
        self.at += 1;
    }

    fn clear(&mut self) {
        self.line.clear();
        self.at = 0;
        self.lost = false;
        self.paste = false;
    }

    /// An Enter on an empty line sends nothing, so the last line stays.
    fn send(&mut self, now: f64) {
        let text: String = self.line.iter().collect();
        if self.lost {
            self.last = None;
        } else if !text.trim().is_empty() {
            self.last = Some((text, now));
        }
        self.clear();
    }

    /// shellrunner typed or posted something of its own: what the user sent before proves nothing
    /// any more, and if it went into the line, the line can no longer be followed.
    pub fn delivered(&mut self, into_line: bool) {
        self.last = None;
        self.lost |= into_line;
    }

    /// shellrunner pressed Enter itself: whatever stood in the line was sent, the next one starts empty.
    pub fn entered(&mut self) {
        self.clear();
    }

    /// Whether `text` is the line the user sent last, sent at most `FRESH` seconds ago.
    pub fn sent(&self, text: &str, now: f64) -> bool {
        self.last
            .as_ref()
            .is_some_and(|(line, at)| now - at <= FRESH && same(line, text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(keys: &[&str]) -> Said {
        let mut s = Said::default();
        for k in keys {
            s.keys(k, 10.0);
        }
        s
    }

    #[test]
    fn a_typed_line_counts_once_it_is_sent() {
        let s = typed(&["approve A1"]);
        assert!(!s.sent("approve A1", 10.0));
        let s = typed(&["appr", "ove A1", "\r"]);
        assert!(s.sent("approve A1", 10.0));
        assert!(s.sent("  approve   A1 ", 10.0));
        assert!(!s.sent("approve A2", 10.0));
        assert!(!s.sent("approve A1", 10.0 + FRESH + 1.0));
    }

    #[test]
    fn editing_keys_are_followed() {
        let s = typed(&["approve A2", "\x7f", "1\r"]);
        assert!(s.sent("approve A1", 10.0));
        let s = typed(&[
            "pprove A1",
            "\x1b[H",
            "a",
            "\x1b[F",
            "\x1b[D\x1b[D\x1b[3~",
            "\r",
        ]);
        assert!(s.sent("approve 1", 10.0), "home, end, left and delete");
        let s = typed(&["wrong", "\x15", "approve A1", "\x01\x0b", "yes\r"]);
        assert!(s.sent("yes", 10.0));
        let s = typed(&["first", "\x1b\r", "second\r"]);
        assert!(s.sent("first\nsecond", 10.0));
        let s = typed(&["\x1b[200~pasted\r\nlines\x1b[201~", "\r"]);
        assert!(s.sent("pasted lines", 10.0));
        let s = typed(&["\x1b[I", "yes", "\x1b[O", "\r"]);
        assert!(s.sent("yes", 10.0), "focus reports");
    }

    #[test]
    fn a_line_that_cannot_be_followed_proves_nothing() {
        for key in ["\x1b[A", "\t", "\x1b[1;5D", "\x1bb", "\x16", "\x12"] {
            let s = typed(&["yes", key, "\r"]);
            assert!(!s.sent("yes", 10.0), "{key:?}");
        }
        let s = typed(&["\x1b[A", "\r", "yes\r"]);
        assert!(s.sent("yes", 10.0), "the next line is followed again");
        let s = typed(&["something", "\x03", "yes\r"]);
        assert!(s.sent("yes", 10.0), "Ctrl+C empties the line");
    }

    #[test]
    fn an_empty_enter_keeps_the_last_line() {
        let s = typed(&["approve A1\r", "\r"]);
        assert!(s.sent("approve A1", 10.0));
        let s = typed(&["\x1b", "approve A1\r"]);
        assert!(s.sent("approve A1", 10.0), "Escape on an empty line");
    }

    #[test]
    fn what_shellrunner_delivers_ends_the_proof() {
        let mut s = typed(&["approve A1\r"]);
        s.delivered(false);
        assert!(!s.sent("approve A1", 10.0));
        s.keys("yes\r", 11.0);
        assert!(s.sent("yes", 11.0));
        s.keys("draft", 12.0);
        s.delivered(true);
        s.keys("\r", 12.0);
        s.keys("yes\r", 13.0);
        assert!(s.sent("yes", 13.0));
        s.keys("draft", 14.0);
        s.delivered(true);
        s.keys(" more\r", 14.0);
        assert!(!s.sent("draft more", 14.0));
    }

    #[test]
    fn after_a_line_shellrunner_typed_and_sent_the_next_line_counts() {
        let mut s = Said::default();
        s.delivered(true);
        s.entered();
        s.keys("approve A1\r", 20.0);
        assert!(s.sent("approve A1", 20.0));
    }
}
