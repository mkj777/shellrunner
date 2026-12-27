//! What Claude Code shows about itself: its title says whether it works, also where no hook tells.
//! The hooks stay the first source, as they name a question or a full limit; the title corrects
//! them once both have stood still for a moment.

use super::Core;
use crate::bus::PaneState;

/// Seconds the title shows work before a resting agent counts as working.
const BEGAN: f64 = 1.5;
/// Seconds the title shows rest before a working agent counts as done.
const ENDED: f64 = 3.0;
/// Seconds after a key within which the user stopped the turn and needs no notice of its end.
const BY_HAND: f64 = 10.0;
/// Seconds the shell is back at its prompt before the agent in it counts as ended.
const LEFT: f64 = 2.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Sign {
    #[default]
    None,
    Works,
    Rests,
}

impl Sign {
    pub(super) fn of(title: &str) -> Sign {
        match title.chars().next() {
            Some('\u{2800}'..='\u{28ff}' | '◐' | '◓' | '◑' | '◒') => Sign::Works,
            Some('✳') => Sign::Rests,
            _ => Sign::None,
        }
    }
}

/// The status the title gives an agent that has another one. `still` is how long neither title nor
/// status changed; `boxed` says whether the input box shows, which a question covers.
fn corrected(status: &str, sign: Sign, still: f64, boxed: bool) -> Option<&'static str> {
    match (sign, status) {
        (Sign::Works, "idle" | "starting") if still >= BEGAN => Some("working"),
        (Sign::Works, "asking") if still >= BEGAN && boxed => Some("working"),
        (Sign::Rests, "working") if still >= ENDED && boxed => Some("idle"),
        _ => None,
    }
}

impl Core {
    /// Corrects the status of the Claude in `tab` where its hooks missed something.
    pub(super) fn follow_title(&mut self, tab: &str, pane: &mut PaneState, now: f64) {
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        if pane.kind.is_some() || term.switching() {
            return;
        }
        let left = term
            .shell_at
            .is_some_and(|at| at > pane.at && now - at >= LEFT);
        let runs = !matches!(pane.status.as_str(), "" | "ended" | "asleep" | "starting");
        let status = if left && runs && term.handover.is_none() {
            "ended"
        } else {
            let still = now - term.sign_at.max(pane.at);
            let boxed = term.screen.input_empty().is_some();
            match corrected(&pane.status, term.sign, still, boxed) {
                Some(status) => status,
                None => return,
            }
        };
        pane.status = status.into();
        pane.asks = None;
        pane.since = Some(now);
        pane.at = now;
        let _ = self.bus.save_pane(pane);
        // Only an end that came by itself is told on, as its hook would have done.
        if status == "working" || status == "idle" && !term.input.is_quiet(now, BY_HAND) {
            term.status = status.into();
            term.status_at = now;
        }
        self.state_dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_in_the_title_says_whether_claude_works() {
        for title in ["◐ Claude Code", "◑ Fix the menu", "⠂ Claude Code"] {
            assert_eq!(Sign::of(title), Sign::Works, "{title}");
        }
        assert_eq!(Sign::of("✳ Claude Code"), Sign::Rests);
        for title in ["Claude Code", "claude", ""] {
            assert_eq!(Sign::of(title), Sign::None, "{title}");
        }
    }

    #[test]
    fn a_title_that_stands_corrects_the_status() {
        let after = |status, sign, still| corrected(status, sign, still, true);
        assert_eq!(after("working", Sign::Rests, ENDED), Some("idle"));
        assert_eq!(after("idle", Sign::Works, BEGAN), Some("working"));
        assert_eq!(after("asking", Sign::Works, BEGAN), Some("working"));
        assert_eq!(after("working", Sign::Rests, ENDED - 0.1), None);
        assert_eq!(after("idle", Sign::Works, BEGAN - 0.1), None);
        for status in ["working", "idle", "asking", "limit", "ended"] {
            assert_eq!(after(status, Sign::None, 60.0), None, "{status}");
        }
        for sign in [Sign::Works, Sign::Rests] {
            assert_eq!(after("limit", sign, 60.0), None);
            assert_eq!(after("ended", sign, 60.0), None);
        }
    }

    #[test]
    fn a_question_that_covers_the_input_is_not_taken_for_rest_or_work() {
        assert_eq!(corrected("working", Sign::Rests, 60.0, false), None);
        assert_eq!(corrected("asking", Sign::Works, 60.0, false), None);
        assert_eq!(corrected("asking", Sign::Rests, 60.0, true), None);
    }
}
