//! What Claude Code shows about itself: its title says whether it works, also where no hook tells.
//! The hooks stay the first source, as they name a question or a full limit; the title corrects
//! them once both have stood still for a moment.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::time::UNIX_EPOCH;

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
/// Seconds neither screen nor transcript of a working Claude change before it counts as resting:
/// whatever it does, it draws the seconds it takes.
const STILL: f64 = 600.0;
/// Seconds between two looks at whether the screen of a working Claude changed.
const LOOK: f64 = 5.0;

/// The screen of a working Claude as it was last looked at.
#[derive(Default, Debug)]
pub(super) struct Still {
    screen: u64,
    since: f64,
    looked: f64,
}

impl Still {
    /// How long the screen has shown `screen`.
    fn for_seconds(&mut self, screen: &str, now: f64) -> f64 {
        let mut hash = DefaultHasher::new();
        screen.hash(&mut hash);
        let screen = hash.finish();
        if screen != self.screen || now - self.looked > 2.0 * LOOK {
            self.screen = screen;
            self.since = now;
        }
        self.looked = now;
        now - self.since
    }
}

/// Whether nothing was written to the transcript or one of its subagents' for `STILL` seconds.
fn nothing_written(transcript: &str, now: f64) -> bool {
    let old = |path: &Path| {
        let modified = path.metadata().and_then(|m| m.modified());
        modified.map_or(true, |at| {
            at.duration_since(UNIX_EPOCH)
                .is_ok_and(|at| now - at.as_secs_f64() >= STILL)
        })
    };
    let subagents = Path::new(transcript).with_extension("").join("subagents");
    let mut files = std::fs::read_dir(subagents).into_iter().flatten().flatten();
    old(Path::new(transcript)) && files.all(|f| old(&f.path()))
}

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
                None => return self.settle(tab, pane, now),
            }
        };
        pane.status = status.into();
        pane.asks = None;
        pane.hushed = false;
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

    /// The last resort for a Claude that stays `working` although nothing happens in it, whatever
    /// was missed. It is told to nobody, as nothing has just ended.
    fn settle(&mut self, tab: &str, pane: &mut PaneState, now: f64) {
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        if pane.status != "working" || now - term.still.looked < LOOK {
            return;
        }
        let shown = term.screen.text_above_box();
        let asks = crate::chat::question(&term.screen.screen_text()).is_some();
        let rests = term.still.for_seconds(&shown, now) >= STILL;
        let quiet = |path: &str| nothing_written(path, now);
        if !rests || asks || !pane.transcript.as_deref().is_none_or(quiet) {
            return;
        }
        pane.status = "idle".into();
        pane.since = Some(now);
        pane.at = now;
        let _ = self.bus.save_pane(pane);
        term.status = pane.status.clone();
        term.status_at = pane.at;
        self.type_later(tab, now);
        self.hush(tab);
        self.state_dirty = true;
    }

    /// Forgets the work the title showed: one that stands on a frame of its spinner would have the
    /// agent work again. A spinner that still turns says so with its next frame.
    pub(super) fn hush(&mut self, tab: &str) {
        if let Some(term) = self.terms.get_mut(tab) {
            term.sign = Sign::None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::codex_flow::{Stage, TAB};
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
    fn a_screen_rests_only_while_it_is_looked_at_and_unchanged() {
        let mut still = Still::default();
        assert_eq!(still.for_seconds("a", 100.0), 0.0);
        assert_eq!(still.for_seconds("a", 105.0), 5.0);
        assert_eq!(still.for_seconds("b", 110.0), 0.0);
        assert_eq!(still.for_seconds("b", 115.0), 5.0);
        assert_eq!(still.for_seconds("b", 999.0), 0.0, "nobody looked between");
    }

    #[test]
    fn a_claude_that_hangs_on_working_comes_to_rest() {
        let mut s = Stage::new(&[".claude"]);
        let transcript = s.root.join("chat.jsonl");
        let helper = s.root.join("chat/subagents/agent-1.jsonl");
        std::fs::create_dir_all(helper.parent().unwrap()).unwrap();
        std::fs::write(&transcript, "{}\n").unwrap();
        s.put(None, "working");
        let pane = PaneState {
            transcript: Some(transcript.to_string_lossy().into_owned()),
            ..s.pane()
        };
        s.core.bus.save_pane(&pane).unwrap();
        let start = crate::bus::now();
        let looks = |s: &mut Stage, from: u32, to: u32| {
            for at in (from..to).step_by(LOOK as usize) {
                s.core.watch_agents(start + f64::from(at));
            }
        };
        s.core.output(TAB, b"Working (1s)");
        looks(&mut s, 0, 300);
        assert_eq!(s.pane().status, "working");
        s.core.output(TAB, b"\rWorking (5m)");
        looks(&mut s, 300, 800);
        assert_eq!(s.pane().status, "working", "its screen changed");
        std::fs::write(&helper, "{}\n").unwrap();
        let file = std::fs::File::options().write(true).open(&helper).unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(900);
        file.set_modified(later).unwrap();
        looks(&mut s, 800, 1200);
        assert_eq!(s.pane().status, "working", "a subagent writes");
        std::fs::remove_file(&helper).unwrap();
        let term = s.core.terms.get_mut(TAB).unwrap();
        term.later.push("/effort high".into());
        looks(&mut s, 1200, 1900);
        assert!(s.term().later.is_empty(), "typed once it rests");
        assert_eq!(s.pane().status, "idle");
        assert!(!s.term().waiting, "nobody is told");
    }

    #[test]
    fn a_summary_of_a_resting_session_leaves_it_resting_without_a_notice() {
        let mut s = Stage::new(&[".claude"]);
        s.put(None, "idle");
        s.core.watch_agents(crate::bus::now());
        s.core.output(TAB, "\x1b]0;\u{25d0} Claude\x07".as_bytes());
        let later = crate::bus::now() + BEGAN + 1.0;
        s.core.watch_agents(later);
        assert_eq!(s.pane().status, "working", "the title shows the summary");
        let term = s.core.terms.get_mut(TAB).unwrap();
        term.later.push("/effort high".into());
        let done = PaneState {
            status: "idle".into(),
            hushed: true,
            at: later + 1.0,
            ..s.pane()
        };
        s.core.bus.save_pane(&done).unwrap();
        s.core.watch_agents(later + 1.0);
        assert!(!s.term().waiting, "nobody is told");
        assert!(!s.term().works());
        assert!(s.term().later.is_empty());
        assert!(s.term().typed.iter().any(|(_, c)| c == "/effort high"));
        s.core.watch_agents(later + 100.0);
        assert_eq!(s.pane().status, "idle", "the old frame counts no more");
        s.core.output(TAB, "\x1b]0;\u{25d1} Claude\x07".as_bytes());
        s.core.watch_agents(later + 200.0);
        assert_eq!(s.pane().status, "working");
        assert!(!s.pane().hushed, "the end of this work is told");
    }

    #[test]
    fn a_question_that_covers_the_input_is_not_taken_for_rest_or_work() {
        assert_eq!(corrected("working", Sign::Rests, 60.0, false), None);
        assert_eq!(corrected("asking", Sign::Works, 60.0, false), None);
        assert_eq!(corrected("asking", Sign::Rests, 60.0, true), None);
    }
}
