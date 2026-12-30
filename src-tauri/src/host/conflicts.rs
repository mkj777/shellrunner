//! The order in which ready pull requests of a repository get their merge conflicts solved: of those
//! that change the same files only the first one's agent is told, the next one's after that merge.

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

use super::checks::{Agent, Entry, Seen};
use super::Core;
use crate::bus;

/// Seconds one may stand still at the front before the others no longer wait for it.
const HOLDS_FOR: f64 = 3600.0;

/// An open pull request of a repository, whoever works on it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Open {
    pub number: u64,
    pub url: String,
    pub draft: bool,
    /// It has the label `auto-merge`.
    pub auto_merge: bool,
    pub head: String,
    pub base: String,
    /// None while GitHub does not know.
    pub conflict: Option<bool>,
    /// What it changes, the first hundred.
    pub files: BTreeSet<String>,
}

/// Whether a pull request is due with its conflict.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Turn {
    Now,
    /// The one with this number is merged first.
    After(u64),
}

/// The pull request another one waits for.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub(super) struct Front {
    pub number: u64,
    pub url: String,
    /// What both change.
    pub files: Vec<String>,
}

/// What the computers of the group know about a pull request.
#[derive(Debug, Clone, Copy, Default)]
struct Known {
    /// Its agent was told of its conflict and has not solved it yet.
    solving: bool,
    /// Its agent was told at its newest commit: it is at work already.
    told: bool,
    /// Somebody solves a conflict of it.
    answered: bool,
    /// It is left to the user.
    given_up: bool,
}

/// Since when a pull request stands as it does.
#[derive(Debug, Clone)]
struct Still {
    head: String,
    conflict: bool,
    since: f64,
}

#[derive(Default)]
pub(super) struct Line {
    /// The repositories whose open pull requests are asked for, as one of them has a conflict.
    pub asked: BTreeSet<String>,
    waits: HashMap<String, Front>,
    /// By repository, so that one that is not asked about for a while keeps its times.
    still: HashMap<String, HashMap<String, Still>>,
}

#[cfg(test)]
impl Line {
    /// Lets the one at `url` stand as it does until it holds nobody.
    pub(super) fn settle(&mut self, url: &str) {
        for stands in self.still.values_mut().filter_map(|s| s.get_mut(url)) {
            stands.since -= HOLDS_FOR;
        }
    }
}

/// Who waits for whom among the open pull requests of a repository. One that has no conflict is
/// merged first, then come those being solved and then the others by their number, so that every
/// computer comes to the same order.
fn line_up(
    open: &[Open],
    known: impl Fn(&Open) -> Known,
    still: &mut HashMap<String, Still>,
    now: f64,
) -> HashMap<String, Front> {
    let ready = open.iter().filter(|o| !o.draft);
    let mut line: Vec<(&Open, Known)> = ready.map(|o| (o, known(o))).collect();
    line.sort_by_key(|(o, k)| match o.conflict {
        Some(true) => (if k.solving { 1 } else { 2 }, o.number),
        _ => (0, o.number),
    });
    let mut waits = HashMap::new();
    let mut ahead: Vec<&Open> = Vec::new();
    for (o, k) in line {
        let conflict = o.conflict == Some(true);
        let front = ahead.iter().filter(|_| conflict && !k.told).find_map(|a| {
            let files: Vec<String> = a.files.intersection(&o.files).cloned().collect();
            (a.base == o.base && !files.is_empty()).then(|| Front {
                number: a.number,
                url: a.url.clone(),
                files,
            })
        });
        let since = if front.is_some() {
            still.remove(&o.url);
            now
        } else {
            let stands = still.entry(o.url.clone()).or_insert_with(|| Still {
                head: o.head.clone(),
                conflict,
                since: now,
            });
            if stands.head != o.head || o.conflict.is_some_and(|c| c != stands.conflict) {
                *stands = Still {
                    head: o.head.clone(),
                    conflict,
                    since: now,
                };
            }
            stands.since
        };
        let goes_on = !k.given_up && (!conflict || k.answered) && now - since < HOLDS_FOR;
        if o.auto_merge && goes_on {
            ahead.push(o);
        }
        if let Some(front) = front {
            waits.insert(o.url.clone(), front);
        }
    }
    waits
}

impl Core {
    /// Puts the pull requests with a conflict in line and says of each in `seen` whether it is due.
    /// `open` has the repositories that were asked about.
    pub(super) fn line_up(&mut self, seen: &mut [Seen], open: &HashMap<String, Vec<Open>>) {
        if !self.settings.check_watch {
            self.set_waits(HashMap::new());
            self.line = Line::default();
            return;
        }
        let tabs: HashMap<&str, &str> = seen
            .iter()
            .map(|s| (s.report.url.as_str(), s.tab.as_str()))
            .collect();
        let mut still = std::mem::take(&mut self.line.still);
        let now = bus::now();
        let mut waits = HashMap::new();
        for (project, list) in open {
            let still = still.entry(project.clone()).or_default();
            still.retain(|url, _| list.iter().any(|o| o.url == *url));
            let known = |o: &Open| self.known_of(o, tabs.get(o.url.as_str()).copied());
            waits.extend(line_up(list, known, still, now));
        }
        for s in seen.iter_mut().filter(|s| open.contains_key(&s.project)) {
            s.report.turn = Some(match waits.get(&s.report.url) {
                Some(front) => Turn::After(front.number),
                None => Turn::Now,
            });
        }
        let conflicts = seen.iter().filter(|s| s.report.conflicts());
        self.line.asked = conflicts.map(|s| s.project.clone()).collect();
        self.line.still = still;
        self.set_waits(waits);
    }

    fn set_waits(&mut self, waits: HashMap<String, Front>) {
        if self.line.waits != waits {
            self.line.waits = waits;
            self.state_dirty = true;
        }
    }

    /// `tab` is where its agent is, if it has one here.
    fn known_of(&self, o: &Open, tab: Option<&str>) -> Known {
        let entry = self.checks.get(&o.url);
        let tab = entry.map(|e| e.tab.as_str()).or(tab);
        let left = entry.is_some_and(Entry::left_to_user);
        let here = !left && tab.is_some_and(|tab| self.fixer(tab, &o.url) != Agent::Gone);
        let peers = || self.peers.values().filter(|p| p.online());
        let says = |key: &str| peers().any(|p| p.conflicts(key).any(|url| url == o.url));
        let there = peers().any(|p| {
            p.answered().any(|url| url == o.url) && !p.conflicts("gaveUp").any(|url| url == o.url)
        });
        Known {
            solving: entry.is_some_and(Entry::solving) || says("solving"),
            told: entry.is_some_and(|e| e.told_all(&o.head)),
            answered: here || there,
            given_up: !here && !there && (left || says("gaveUp")),
        }
    }

    /// The pull request that is merged before the conflict of the one at `url` is solved.
    pub(super) fn waits_for(&self, url: &str) -> Option<&Front> {
        self.line.waits.get(url)
    }

    /// What the other computers of the group have to know to come to the same order.
    pub(super) fn conflicts_state(&self) -> Value {
        let urls = |of: fn(&Entry) -> bool| -> Vec<&String> {
            let entries = self.checks.iter().filter(|(_, e)| of(e));
            entries.map(|(url, _)| url).collect()
        };
        json!({"solving": urls(Entry::solving), "gaveUp": urls(Entry::left_to_user)})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(number: u64, files: &[&str]) -> Open {
        Open {
            number,
            url: format!("u{number}"),
            auto_merge: true,
            head: "a".into(),
            base: "main".into(),
            conflict: Some(true),
            files: files.iter().map(|f| f.to_string()).collect(),
            ..Open::default()
        }
    }

    fn answered(_: &Open) -> Known {
        Known {
            answered: true,
            ..Known::default()
        }
    }

    /// Who waits for whom, by number.
    fn order(open: &[Open], known: impl Fn(&Open) -> Known) -> Vec<(u64, u64)> {
        pairs(open, line_up(open, known, &mut HashMap::new(), 0.0))
    }

    fn pairs(open: &[Open], waits: HashMap<String, Front>) -> Vec<(u64, u64)> {
        let of = |o: &Open| Some((o.number, waits.get(&o.url)?.number));
        open.iter().filter_map(of).collect()
    }

    #[test]
    fn of_three_that_change_a_file_one_is_due_and_the_next_after_its_merge() {
        let mut open = vec![pr(3, &["a", "c"]), pr(1, &["a", "b"]), pr(2, &["a"])];
        assert_eq!(order(&open, answered), [(3, 1), (2, 1)]);
        let waits = line_up(&open, answered, &mut HashMap::new(), 0.0);
        assert_eq!(waits["u3"].files, ["a"]);
        open[1].conflict = Some(false);
        assert_eq!(order(&open, answered), [(3, 1), (2, 1)], "solved, no merge");
        open.remove(1);
        assert_eq!(order(&open, answered), [(3, 2)]);
    }

    #[test]
    fn without_a_common_file_or_target_nobody_waits() {
        assert_eq!(order(&[pr(1, &["a"]), pr(2, &["b"])], answered), []);
        let other = Open {
            base: "next".into(),
            ..pr(1, &["a"])
        };
        assert_eq!(order(&[other, pr(2, &["a"])], answered), []);
    }

    #[test]
    fn one_that_is_not_merged_by_itself_or_does_not_get_on_holds_nobody() {
        let second = pr(2, &["a"]);
        let no_label = Open {
            auto_merge: false,
            ..pr(1, &["a"])
        };
        let draft = Open {
            draft: true,
            ..pr(1, &["a"])
        };
        for first in [no_label, draft] {
            assert_eq!(order(&[first, second.clone()], answered), []);
        }
        let open = [pr(1, &["a"]), second];
        assert_eq!(order(&open, |_| Known::default()), [], "nobody solves it");
        let given_up = |o: &Open| Known {
            given_up: o.number == 1,
            ..answered(o)
        };
        assert_eq!(order(&open, given_up), []);
    }

    #[test]
    fn one_that_stands_still_for_an_hour_holds_nobody_until_it_moves() {
        let mut open = [pr(1, &["a"]), pr(2, &["a"]), pr(3, &["a"])];
        let mut still = HashMap::new();
        let mut at =
            |open: &[Open], now: f64| pairs(open, line_up(open, answered, &mut still, now));
        assert_eq!(at(&open, 0.0), [(2, 1), (3, 1)]);
        assert_eq!(at(&open, HOLDS_FOR - 1.0), [(2, 1), (3, 1)]);
        assert_eq!(at(&open, HOLDS_FOR), [(3, 2)], "the next one's hour begins");
        assert_eq!(at(&open, HOLDS_FOR * 2.0 - 2.0), [(3, 2)]);
        open[0].conflict = None;
        assert_eq!(at(&open, HOLDS_FOR + 1.0), [(3, 2)], "GitHub thinks");
        open[0].head = "b".into();
        assert_eq!(at(&open, HOLDS_FOR + 2.0), [(2, 1), (3, 1)]);
    }

    #[test]
    fn the_hour_of_one_that_waited_begins_when_it_is_first_seen_at_the_front() {
        let mut open = vec![pr(1, &["a"]), pr(2, &["a"])];
        let mut still = HashMap::new();
        let waits = line_up(&open, answered, &mut still, 0.0);
        assert_eq!(pairs(&open, waits), [(2, 1)]);
        open = vec![pr(2, &["a"]), pr(3, &["a"])];
        let waits = line_up(&open, answered, &mut still, HOLDS_FOR * 2.0);
        assert_eq!(pairs(&open, waits), [(3, 2)]);
    }

    #[test]
    fn one_being_solved_keeps_its_place_and_is_not_held_at_the_commit_it_was_told_of() {
        let open = [pr(1, &["a"]), pr(2, &["a"])];
        let solving = |told: bool| {
            move |o: &Open| Known {
                solving: o.number == 2,
                told: told && o.number == 2,
                ..answered(o)
            }
        };
        assert_eq!(order(&open, solving(true)), [(1, 2)]);
        let mut merges = open.clone();
        merges[0].conflict = None;
        assert_eq!(order(&merges, solving(false)), [(2, 1)]);
        assert_eq!(order(&merges, solving(true)), []);
    }
}
