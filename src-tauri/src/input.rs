use std::collections::VecDeque;

/// Seconds without a keystroke before shellrunner types into a terminal.
pub const QUIET: f64 = 15.0;
const ENTER_AFTER: f64 = 0.3;
const NEXT_AFTER: f64 = 1.5;

#[derive(Clone, Debug, PartialEq)]
pub struct Queued {
    pub line: String,
    pub at: f64,
    pub drop_if_typed: bool,
}

/// What the user typed into one terminal and what waits to be typed for them.
#[derive(Default)]
pub struct Input {
    last: f64,
    draft: bool,
    queue: VecDeque<Queued>,
    enter_at: Option<f64>,
    free_at: f64,
}

impl Input {
    pub fn typed(&mut self, data: &str, now: f64) {
        self.last = now;
        let new_line = data.ends_with("\x1b\r");
        self.draft = new_line || !data.ends_with(['\r', '\x03']);
    }

    pub fn has_draft(&self) -> bool {
        self.draft
    }

    /// Whether the input is empty and untouched since `since`.
    pub fn can_wake(&self, since: f64) -> bool {
        !self.draft && self.last < since
    }

    pub fn queue(&mut self, line: &str, drop_if_typed: bool, now: f64) {
        let line = line
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        self.queue.push_back(Queued {
            line,
            at: now,
            drop_if_typed,
        });
    }

    /// The next line, once the input is free for it.
    pub fn ready(&mut self, now: f64) -> Option<Queued> {
        while self
            .queue
            .front()
            .is_some_and(|q| q.drop_if_typed && self.last > q.at)
        {
            self.queue.pop_front();
        }
        let free = !self.draft && now >= self.last + QUIET && now >= self.free_at;
        if !free || self.enter_at.is_some() {
            return None;
        }
        self.queue.front().cloned()
    }

    /// Removes the next line; `Some` is to be typed, followed by Enter.
    pub fn take(&mut self, valid: bool, now: f64) -> Option<String> {
        let next = self.queue.pop_front()?;
        if !valid {
            return None;
        }
        self.enter_at = Some(now + ENTER_AFTER);
        Some(next.line)
    }

    pub fn enter_due(&mut self, now: f64) -> bool {
        if self.enter_at.is_none_or(|at| now < at) {
            return false;
        }
        self.enter_at = None;
        self.free_at = now + NEXT_AFTER;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_typed_into_a_draft() {
        let mut i = Input::default();
        i.typed("hal", 100.0);
        i.queue("wake up", false, 101.0);
        assert!(i.has_draft());
        assert_eq!(i.ready(1000.0), None);
        i.typed("\r", 1000.0);
        assert_eq!(i.ready(1000.0 + QUIET - 1.0), None);
        assert!(i.ready(1000.0 + QUIET).is_some());
    }

    #[test]
    fn a_wake_line_is_dropped_when_the_user_types_first() {
        let mut i = Input::default();
        i.queue("wake", true, 10.0);
        i.typed("\x03", 11.0);
        assert_eq!(i.ready(100.0), None);
        assert!(!i.has_draft());
    }

    #[test]
    fn enter_follows_the_line_separately() {
        let mut i = Input::default();
        i.queue("a\nb", false, 0.0);
        assert!(i.ready(100.0).is_some());
        assert_eq!(i.take(true, 100.0).as_deref(), Some("a b"));
        assert!(!i.enter_due(100.1));
        assert!(i.enter_due(100.4));
        assert!(!i.enter_due(100.5));
    }

    #[test]
    fn a_new_line_with_shift_enter_sends_nothing() {
        let mut i = Input::default();
        i.typed("first line", 1.0);
        i.typed("\x1b\r", 2.0);
        assert!(i.has_draft());
        assert_eq!(i.ready(1000.0), None);
    }

    #[test]
    fn waking_needs_an_untouched_input() {
        let mut i = Input::default();
        assert!(i.can_wake(5.0));
        i.typed("x\r", 6.0);
        assert!(!i.can_wake(5.0));
        assert!(i.can_wake(7.0));
    }
}
