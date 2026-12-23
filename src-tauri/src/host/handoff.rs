//! The screens a host leaves for the next one.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::{state_file, Core};
use crate::bus;
use crate::screen::{Screen, Signal};

const FILE: &str = "screens.json";
const TAIL: usize = 4096;

#[derive(Serialize, Deserialize)]
pub(super) struct Saved {
    cols: u16,
    rows: u16,
    snapshot: String,
    tail: Vec<u8>,
    #[serde(default)]
    pub(super) reports: super::reports::Reports,
    #[serde(default)]
    pub(super) shell_at: Option<f64>,
}

/// Keeps the end of the output a screen has seen.
pub(super) fn remember(tail: &mut Vec<u8>, data: &[u8]) {
    tail.extend_from_slice(&data[data.len().saturating_sub(TAIL)..]);
    tail.drain(..tail.len().saturating_sub(TAIL));
}

/// The output that came after `tail`, if the replay still holds that end.
pub(super) fn after<'a>(tail: &[u8], replay: &'a [u8]) -> Option<&'a [u8]> {
    let at = match tail.len() {
        0 => 0,
        len => replay.windows(len).rposition(|w| w == tail)? + len,
    };
    Some(&replay[at..])
}

/// Whether the output ends with a question to the terminal, such as for the cursor's place. A
/// Windows console asks one at its start and takes no new size before it has the answer.
pub(super) fn ends_with_question(replay: &[u8]) -> bool {
    [&b"\x1b[6n"[..], b"\x1b[c", b"\x1b[0c"]
        .iter()
        .any(|q| replay.ends_with(q))
}

/// Reads what the last host left, once.
pub(super) fn take() -> HashMap<String, Saved> {
    let path = state_file(FILE);
    let saved = bus::read_json(&path).unwrap_or_default();
    let _ = std::fs::remove_file(path);
    saved
}

impl Saved {
    /// The saved screen with the output that came after it, if the replay still holds its end.
    pub(super) fn restore(&self, replay: &[u8]) -> Option<(Screen, Vec<Signal>)> {
        let new = after(&self.tail, replay)?;
        let mut screen = Screen::local(self.cols, self.rows);
        let mut signals = screen.feed(self.snapshot.as_bytes());
        let came = screen.feed(new);
        if self.shell_at.is_some() && !came.iter().any(|s| matches!(s, Signal::Cwd(_))) {
            signals.retain(|s| !matches!(s, Signal::Title(_)));
        }
        signals.extend(came);
        Some((screen, signals))
    }
}

impl Core {
    pub(super) fn leave_screens(&self) {
        let screens: HashMap<&String, Saved> = self
            .terms
            .iter()
            .filter(|(_, term)| term.pty.is_some())
            .map(|(id, term)| {
                let (cols, rows) = term.screen.size();
                let saved = Saved {
                    cols,
                    rows,
                    snapshot: String::from_utf8_lossy(&term.screen.snapshot()).into_owned(),
                    tail: term.tail.clone(),
                    reports: term.reports.clone(),
                    shell_at: term.shell_at,
                };
                (id, saved)
            })
            .collect();
        let _ = bus::write_json(&state_file(FILE), &screens);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_output_after_the_saved_screen_is_added() {
        let mut old = Screen::new(20, 4);
        old.feed(b"one\r\n");
        let mut saved = Saved {
            cols: 20,
            rows: 4,
            snapshot: String::from_utf8_lossy(&old.snapshot()).into_owned(),
            tail: Vec::new(),
            reports: Default::default(),
            shell_at: None,
        };
        remember(&mut saved.tail, b"one\r\n");
        let (screen, _) = saved.restore(b"one\r\ntwo").unwrap();
        assert_eq!(screen.text(10), "one\ntwo");
        assert!(saved.restore(b"other output").is_none());
        saved.tail.clear();
        let (screen, _) = saved.restore(b"two").unwrap();
        assert_eq!(screen.text(10), "one\ntwo");
    }

    #[test]
    fn a_title_from_before_the_shell_came_back_is_not_read_again() {
        let mut old = Screen::new(20, 4);
        old.feed("\x1b]0;◐ Claude Code\x07".as_bytes());
        let mut saved = Saved {
            cols: 20,
            rows: 4,
            snapshot: String::from_utf8_lossy(&old.snapshot()).into_owned(),
            tail: Vec::new(),
            reports: Default::default(),
            shell_at: None,
        };
        let titles = |saved: &Saved, replay: &str| {
            let (_, signals) = saved.restore(replay.as_bytes()).unwrap();
            let titles = signals.iter().filter(|s| matches!(s, Signal::Title(_)));
            titles.count()
        };
        assert_eq!(titles(&saved, ""), 1);
        saved.shell_at = Some(1.0);
        assert_eq!(titles(&saved, ""), 0);
        assert_eq!(titles(&saved, "\x1b]0;✳ Claude Code\x07"), 1);
        assert_eq!(titles(&saved, "\x1b]9;9;\"C:\\work\"\x1b\\"), 1);
    }
}
