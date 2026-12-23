use std::collections::VecDeque;

/// Seconds after a keystroke until the screen shows what it did.
pub const SETTLE: f64 = 1.0;
const ENTER_AFTER: f64 = 0.3;
/// Codex takes an Enter that follows typed text sooner for a new line in it.
pub const CODEX_ENTER_AFTER: f64 = 1.2;
/// Seconds after which an Enter that left the line in the input is given again, and how often.
const AGAIN_AFTER: f64 = 1.5;
const AGAIN: u8 = 3;
const NEXT_AFTER: f64 = 1.5;
/// How long a line that is not a wake line waits after a key: its program may
/// be asking something, which the screen does not give away.
const TYPING_QUIET: f64 = 15.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Queued {
    pub line: String,
    pub at: f64,
    /// A line that only wakes an agent; its hooks bring the messages.
    pub wake: bool,
}

/// Whether keys can have put text into an input. Keys that only move, delete or switch cannot.
/// Up and down can: they bring back earlier prompts.
fn writes(data: &str) -> bool {
    match data.strip_prefix('\x1b') {
        Some(rest) => {
            let arrow = rest.len() == 2 && (rest.starts_with('[') || rest.starts_with('O'));
            if arrow {
                return rest.ends_with(['A', 'B']);
            }
            rest.starts_with("[200~")
        }
        None => data.chars().any(|c| !c.is_control()),
    }
}

/// What the user typed into one terminal and what waits to be typed for them.
#[derive(Default)]
pub struct Input {
    last: f64,
    draft: bool,
    queue: VecDeque<Queued>,
    enter_at: Option<f64>,
    /// The pending Enter belongs to a line typed into an input box that has to show.
    enter_boxed: bool,
    /// The line goes to an agent without hooks, such as Codex.
    careful: bool,
    /// When to look whether the line was sent, and how many looks are left.
    look_at: Option<(f64, u8)>,
    free_at: f64,
}

/// Whether a line may only go into an input box the screen shows empty: Claude's wake
/// line and anything for an agent without hooks, so that it never lands in a menu, a question or a draft.
pub fn needs_box(wake: bool, kind: Option<&str>) -> bool {
    wake || crate::bus::no_hooks(kind)
}

impl Input {
    pub fn typed(&mut self, data: &str, now: f64) {
        self.last = now;
        self.look_at = None;
        if self.enter_at.take().is_some() {
            self.draft = true;
        }
        if data.ends_with("\x1b\r") {
            self.draft = true;
        } else if data.ends_with(['\r', '\x03']) {
            self.draft = false;
        } else if writes(data) {
            self.draft = true;
        }
    }

    /// Whether the user pressed no key in the last `secs` seconds.
    pub fn is_quiet(&self, now: f64, secs: f64) -> bool {
        now - self.last >= secs
    }

    pub fn has_draft(&self) -> bool {
        self.draft
    }

    /// Whether text stands in the input. `empty` is what the screen shows of it, if it shows one:
    /// keys that took text back leave no trace in the keys, and a stopped turn may bring text back.
    pub fn holds_text(&self, now: f64, empty: Option<bool>) -> bool {
        match empty {
            Some(empty) if now >= self.last + SETTLE => !empty,
            _ => self.draft,
        }
    }

    pub fn queue(&mut self, line: &str, wake: bool, now: f64) {
        let line: String = line
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        if wake && self.queue.iter().any(|q| q.wake) {
            return;
        }
        self.queue.push_back(Queued {
            line,
            at: now,
            wake,
        });
    }

    pub fn waiting(&self) -> Option<&Queued> {
        self.queue.front()
    }

    /// Takes out the messages that were still to be typed.
    pub fn undelivered(&mut self) -> Vec<String> {
        let (wake, lines) = std::mem::take(&mut self.queue)
            .into_iter()
            .partition(|q| q.wake);
        self.queue = wake;
        Vec::from(lines)
            .into_iter()
            .map(|q: Queued| q.line)
            .collect()
    }

    pub fn discard(&mut self) {
        self.queue.pop_front();
    }

    /// The next line, once the input is free for it. `empty` is what the screen
    /// shows of the input, if it shows one; else the keys typed decide.
    pub fn ready(&mut self, now: f64, empty: Option<bool>) -> Option<Queued> {
        let free = empty.unwrap_or(!self.draft);
        let quiet = match self.queue.front() {
            Some(next) if !next.wake => TYPING_QUIET,
            _ => SETTLE,
        };
        let settled = now >= self.last + quiet && now >= self.free_at;
        if !free || !settled || self.enter_at.is_some() {
            return None;
        }
        self.queue.front().cloned()
    }

    /// Removes the next line; `Some` is to be typed, followed by Enter.
    pub fn take(&mut self, now: f64, boxed: bool, careful: bool) -> Option<String> {
        let next = self.queue.pop_front()?;
        let wait = if careful {
            CODEX_ENTER_AFTER
        } else {
            ENTER_AFTER
        };
        self.enter_at = Some(now + wait);
        self.careful = careful;
        self.enter_boxed = boxed;
        Some(next.line)
    }

    /// Whether Enter is due; `shown` says whether the screen shows an input box.
    pub fn enter_due(&mut self, now: f64, shown: bool) -> bool {
        if self.enter_at.is_none_or(|at| now < at) || self.enter_boxed && !shown {
            return false;
        }
        self.enter_at = None;
        self.free_at = now + NEXT_AFTER;
        self.draft = false;
        self.look_at = self.careful.then_some((now + AGAIN_AFTER, AGAIN));
        true
    }

    /// Whether the agent needs Enter again, as the line still stands in its input box.
    pub fn enter_again(&mut self, now: f64, empty: Option<bool>) -> bool {
        let Some((_, left)) = self.look_at.filter(|(at, _)| now >= *at) else {
            return false;
        };
        let again = empty == Some(false);
        self.look_at = (again && left > 1).then_some((now + AGAIN_AFTER, left - 1));
        if again {
            self.free_at = now + NEXT_AFTER;
        }
        again
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queued() -> Input {
        let mut i = Input::default();
        i.queue("wake", true, 0.0);
        i
    }

    #[test]
    fn a_line_waits_until_the_screen_has_caught_up_with_the_keys() {
        let mut i = queued();
        i.typed("x", 100.0);
        assert_eq!(i.ready(100.0 + SETTLE / 2.0, Some(true)), None);
        assert!(i.ready(100.0 + SETTLE, Some(true)).is_some());
    }

    #[test]
    fn a_line_for_codex_waits_longer_after_a_key_as_it_may_ask_something() {
        let mut i = Input::default();
        i.queue("message", false, 0.0);
        assert!(i.ready(100.0, None).is_some());
        i.typed("\x1b[B\r", 100.0);
        assert_eq!(i.ready(100.0 + TYPING_QUIET - 1.0, None), None);
        assert!(i.ready(100.0 + TYPING_QUIET, None).is_some());
    }

    #[test]
    fn the_screen_decides_whether_the_input_is_empty() {
        let mut i = queued();
        assert_eq!(i.ready(10.0, Some(false)), None);
        i.typed("half a sentence", 10.0);
        assert!(i.ready(20.0, Some(true)).is_some());
    }

    #[test]
    fn text_that_was_taken_back_is_no_text_once_the_screen_shows_it() {
        let mut i = Input::default();
        i.typed("n", 100.0);
        i.typed("\x7f", 100.0);
        assert!(i.holds_text(100.0 + SETTLE / 2.0, Some(true)));
        assert!(!i.holds_text(100.0 + SETTLE, Some(true)));
        assert!(i.holds_text(100.0 + SETTLE, None));
        i.typed("\r", 200.0);
        assert!(i.holds_text(200.0 + SETTLE, Some(false)));
        assert!(!i.holds_text(200.0 + SETTLE, None));
    }

    #[test]
    fn without_an_input_on_the_screen_the_keys_decide() {
        let mut i = queued();
        i.typed("hal", 100.0);
        assert_eq!(i.ready(1000.0, None), None);
        i.typed("\r", 1000.0);
        assert!(i.ready(1000.0 + SETTLE, None).is_some());
    }

    #[test]
    fn keys_that_only_move_delete_or_switch_leave_no_text() {
        for key in [
            "\x1b", "\x1b[Z", "\t", "\x7f", "\x08", "\x1b[C", "\x1b[D", "\x1bOC", "\x1b[H",
            "\x1b[F", "\x1b[3~", "\x1b[5~", "\x1b[6~", "\x1bOP", "\x1b[15~", "\x0c",
        ] {
            let mut i = Input::default();
            i.typed(key, 1.0);
            assert!(!i.has_draft(), "{key:?}");
        }
    }

    #[test]
    fn typing_pasting_and_the_history_keys_leave_text() {
        for key in [
            "a",
            "ä",
            " ",
            "two words",
            "\x1b[200~pasted\x1b[201~",
            "\x1b[A",
            "\x1b[B",
            "\x1bOA",
        ] {
            let mut i = Input::default();
            i.typed(key, 1.0);
            assert!(i.has_draft(), "{key:?}");
        }
    }

    #[test]
    fn a_key_between_the_line_and_its_enter_cancels_the_enter() {
        let mut i = queued();
        assert!(i.ready(10.0, Some(true)).is_some());
        assert!(i.take(10.0, true, false).is_some());
        i.typed("q", 10.1);
        assert!(!i.enter_due(11.0, true));
        assert!(i.has_draft());
    }

    #[test]
    fn enter_follows_the_line_separately() {
        let mut i = Input::default();
        i.queue("a\nb", false, 0.0);
        assert!(i.ready(100.0, None).is_some());
        assert_eq!(i.take(100.0, false, false).as_deref(), Some("a b"));
        assert!(!i.enter_due(100.1, true));
        assert!(i.enter_due(100.4, true));
        assert!(!i.enter_due(100.5, true));
    }

    #[test]
    fn codex_gets_enter_later_and_again_while_the_line_stands() {
        let sent = || {
            let mut i = Input::default();
            i.queue("message", false, 0.0);
            assert!(i.take(100.0, true, true).is_some());
            assert!(!i.enter_due(101.0, true));
            assert!(i.enter_due(101.2, true));
            i
        };
        let mut i = sent();
        assert!(!i.enter_again(102.0, Some(false)));
        assert!(i.enter_again(103.0, Some(false)));
        assert!(!i.enter_again(105.0, Some(true)));
        assert!(!i.enter_again(107.0, Some(false)));
        let mut i = sent();
        i.typed("new text", 102.0);
        assert!(!i.enter_again(103.0, Some(false)));
        let mut i = sent();
        let times = (0..20).filter(|n| i.enter_again(103.0 + 2.0 * f64::from(*n), Some(false)));
        assert_eq!(times.count(), 3);
    }

    #[test]
    fn a_new_line_with_shift_enter_sends_nothing() {
        let mut i = Input::default();
        i.typed("first line", 1.0);
        i.typed("\x1b\r", 2.0);
        assert!(i.has_draft());
        assert_eq!(i.ready(1000.0, None), None);
    }

    #[test]
    fn several_messages_wake_once() {
        let mut i = queued();
        i.queue("again", true, 1.0);
        assert!(i.take(10.0, true, false).is_some());
        assert_eq!(i.waiting(), None);
    }

    #[test]
    fn codex_and_wake_lines_go_only_into_an_input_box() {
        assert!(needs_box(false, Some("codex")));
        assert!(needs_box(false, Some("antigravity")));
        assert!(needs_box(true, None));
        assert!(!needs_box(false, Some("opencode")));
    }

    #[test]
    fn enter_waits_while_a_question_covers_the_input() {
        let mut i = Input::default();
        i.queue("[shellrunner] Message", false, 0.0);
        assert!(i.take(100.0, true, false).is_some());
        assert!(!i.enter_due(101.0, false));
        assert!(i.enter_due(102.0, true));
    }
}
