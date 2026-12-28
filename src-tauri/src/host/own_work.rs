//! The pull requests of agents that work without a task or a worktree of their own, such as in a
//! workspace the user opened. They are only shown: nothing closes or sleeps because of them.

use serde_json::Value;
use std::collections::{HashMap, HashSet};

use super::checks::Seen;
use super::github::{self, Branch};
use super::Core;
use crate::bus;
use crate::model::PullRequest;
use crate::worked::{Head, Session};

/// Seconds a pull request is still shown after it was merged or closed.
const SHOWN_AFTER: f64 = 86_400.0;

/// An agent whose session says what it works on.
pub(super) struct Own {
    pub tab: String,
    pub soon: bool,
    session: Session,
    folder: String,
    /// The branch checked out where it is.
    here: Option<Branch>,
}

/// What an agent works on, the latest first, each with when it did.
pub(super) struct Found {
    tab: String,
    session: Session,
    /// `None` if GitHub gave no answer.
    shown: Option<Vec<(PullRequest, f64)>>,
    checks: Vec<(Branch, super::checks::Report)>,
}

impl Own {
    /// Reads on in its session and says what to ask GitHub about.
    pub(super) fn look(&mut self) -> Vec<Branch> {
        self.session.read_on();
        let project = crate::worked::project_of(&self.folder);
        self.here = project.zip(crate::worked::branch_of(&self.folder).map(Head::Branch));
        self.asked()
    }

    fn asked(&self) -> Vec<Branch> {
        let work = self.session.work.iter();
        work.map(|w| (w.project.clone(), w.head.clone()))
            .chain(self.here.clone())
            .filter(|(project, _)| github::repository(project).is_some())
            .collect()
    }

    pub(super) fn found(mut self, lists: Option<&HashMap<Branch, Vec<Value>>>) -> Found {
        let shown = lists.and_then(|lists| self.answer(lists, bus::now()));
        let work = self.session.work.iter();
        let checks = work
            .filter_map(|w| {
                let of = (w.project.clone(), w.head.clone());
                let report = github::report(lists?.get(&of)?)?;
                Some((of, report))
            })
            .collect();
        Found {
            tab: self.tab,
            session: self.session,
            shown,
            checks,
        }
    }

    /// `None` if nothing was found and GitHub left out some of what was asked.
    fn answer(
        &mut self,
        lists: &HashMap<Branch, Vec<Value>>,
        now: f64,
    ) -> Option<Vec<(PullRequest, f64)>> {
        let found = self.choose(lists, now);
        let all = || self.asked().iter().all(|of| lists.contains_key(of));
        (!found.is_empty() || all()).then_some(found)
    }

    fn choose(&mut self, lists: &HashMap<Branch, Vec<Value>>, now: f64) -> Vec<(PullRequest, f64)> {
        let recent = |pr: &Value| {
            let closed = pr["closedAt"].as_str().and_then(crate::limits::unix_time);
            pr["state"] == "OPEN" || closed.is_none_or(|at| now - at < SHOWN_AFTER)
        };
        let stand = |of: &Branch| {
            let list = lists.get(of)?.iter().filter(|pr| recent(pr));
            github::stand_of(&list.cloned().collect::<Vec<_>>()).shown()
        };
        self.session.work.retain(|w| {
            let list = lists.get(&(w.project.clone(), w.head.clone()));
            list.is_none_or(|l| l.is_empty() || l.iter().any(recent))
        });
        let work = self.session.work.iter().rev();
        let mut found: Vec<(PullRequest, f64)> = work
            .filter_map(|w| Some((stand(&(w.project.clone(), w.head.clone()))?, w.at)))
            .collect();
        if let Some(pr) = self.here.as_ref().and_then(stand) {
            let before = pr.over.is_none() && found.first().is_some_and(|(f, _)| f.over.is_some());
            let at = if before { 0 } else { found.len() };
            found.insert(at, (pr, 0.0));
        }
        found
    }
}

impl Core {
    /// Whether the agent in `tab` got its branch from shellrunner and goes with its pull request.
    pub(super) fn goes_with_its_pull_request(&self, tab: &str) -> bool {
        let own_tree = |t: &crate::model::Tab| t.own_tree.is_some();
        self.layout.tabs.get(tab).is_some_and(own_tree)
            || self
                .task_tab(tab)
                .is_some_and(|t| t.worktree.is_some() && (!t.closed || t.waits_for_merge()))
    }

    /// The agents that are asked about for what they do themselves.
    pub(super) fn own_work(&mut self) -> Vec<Own> {
        for t in self.layout.tabs.values_mut().filter(|t| t.agent.is_none()) {
            t.session = Session::default();
        }
        let tabs = self.layout.tabs.iter();
        tabs.filter(|(tab, _)| !self.goes_with_its_pull_request(tab))
            .filter_map(|(tab, t)| {
                let agent = t.agent.as_ref()?;
                let mut session = t.session.clone();
                session.follow(&agent.kind, agent.transcript.as_deref().unwrap_or(""));
                Some(Own {
                    tab: tab.clone(),
                    soon: self.may_change_soon(tab),
                    session,
                    folder: agent.cwd.clone().unwrap_or_else(|| t.cwd.clone()),
                    here: None,
                })
            })
            .collect()
    }

    /// Keeps what was found for the rows. What a subagent takes care of stands only at that one,
    /// so those further down come first.
    pub(super) fn note_own_work(&mut self, mut found: Vec<Found>) -> Vec<Seen> {
        let mut seen = Vec::new();
        let places: HashMap<String, usize> = self
            .layout
            .workspaces
            .iter()
            .enumerate()
            .flat_map(|(i, w)| self.layout.tabs_of(&w.id).into_iter().map(move |t| (t, i)))
            .collect();
        found.sort_by_key(|f| std::cmp::Reverse(places.get(&f.tab).copied()));
        for Found {
            tab,
            session,
            shown,
            checks,
        } in found
        {
            let shown = shown.map(|all| {
                let below = self.shown_below(&tab);
                let own = all.into_iter().filter(|(pr, at)| {
                    !below.contains(&pr.url) && !self.was_handed_out(&tab, &pr.url, *at)
                });
                let own: Vec<(PullRequest, f64)> = own.collect();
                for (asked, report) in &checks {
                    let at = own
                        .iter()
                        .find(|(pr, at)| pr.url == report.url && *at > 0.0);
                    if let Some((_, at)) = at {
                        seen.push(Seen {
                            tab: tab.clone(),
                            project: asked.0.clone(),
                            asked: asked.clone(),
                            report: report.clone(),
                            rank: *at,
                        });
                    }
                }
                own.into_iter().next().map(|(pr, _)| pr)
            });
            let Some(t) = self.layout.tabs.get_mut(&tab) else {
                continue;
            };
            if t.agent.is_none() {
                continue;
            }
            let mut changed = t.session.work != session.work;
            t.session = session;
            if let Some(shown) = shown.filter(|shown| *shown != t.pull_request) {
                t.pull_request = shown;
                changed = true;
            }
            if changed {
                self.changed();
            }
        }
        seen
    }

    /// The pull requests of all agents that stand under the workspace of `tab`.
    fn shown_below(&self, tab: &str) -> HashSet<String> {
        let Some((ws, _)) = self.layout.place_of(tab) else {
            return HashSet::new();
        };
        let family = self.layout.family(&ws).into_iter().filter(|w| *w != ws);
        let tabs = family.flat_map(|w| self.layout.tabs_of(&w));
        tabs.filter_map(|t| Some(self.layout.tabs.get(&t)?.pull_request.as_ref()?.url.clone()))
            .collect()
    }

    /// Whether an agent that `tab` started, and that may be closed by now, had the pull request at
    /// `url` after `tab` itself last worked on it.
    fn was_handed_out(&self, tab: &str, url: &str, at: f64) -> bool {
        self.tasks.list.iter().any(|t| {
            let had = t.pull_request.as_ref().is_some_and(|pr| pr["url"] == url);
            had && t.from == tab && t.agent.as_deref() != Some(tab) && t.changed >= at
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worked::Work;
    use serde_json::json;

    const NOW: f64 = 1_800_000_000.0;

    fn of(head: Head) -> Branch {
        ("o/app".into(), head)
    }

    fn pr(n: u64, state: &str, hours_ago: f64) -> Value {
        let closed =
            (state != "OPEN").then(|| crate::codex::iso((NOW - hours_ago * 3600.0) as i64));
        json!({"number": n, "url": format!("u{n}"), "state": state, "isDraft": false, "closedAt": closed})
    }

    /// The numbers an agent shows that worked on `work` in this order and is on the branch `here`.
    fn numbers(work: &[u64], here: Option<Value>, answers: &[Value]) -> (Vec<u64>, usize) {
        let mut session = Session::default();
        session.work = work
            .iter()
            .map(|n| Work {
                project: "o/app".into(),
                head: Head::Number(*n),
                at: 1.0,
            })
            .collect();
        let branch = of(Head::Branch("here".into()));
        let mut lists: HashMap<Branch, Vec<Value>> = answers
            .iter()
            .map(|a| {
                (
                    of(Head::Number(a["number"].as_u64().unwrap())),
                    vec![a.clone()],
                )
            })
            .collect();
        lists.insert(branch.clone(), here.into_iter().collect());
        let mut own = Own {
            tab: "t".into(),
            soon: false,
            session,
            folder: String::new(),
            here: Some(branch),
        };
        let found = own.choose(&lists, NOW);
        (
            found.iter().map(|(pr, _)| pr.number).collect(),
            own.session.work.len(),
        )
    }

    #[test]
    fn the_last_pull_request_an_agent_worked_on_comes_first() {
        let (open, merged) = (pr(5, "OPEN", 0.0), pr(6, "MERGED", 1.0));
        assert_eq!(
            numbers(&[5, 6], None, &[open.clone(), merged.clone()]).0,
            [6, 5]
        );
        assert_eq!(numbers(&[6, 5], None, &[open, merged]).0, [5, 6]);
    }

    #[test]
    fn a_pull_request_that_is_over_is_shown_for_a_day() {
        assert_eq!(numbers(&[6], None, &[pr(6, "MERGED", 23.0)]), (vec![6], 1));
        assert_eq!(numbers(&[6], None, &[pr(6, "MERGED", 25.0)]), (vec![], 0));
        assert_eq!(numbers(&[6], None, &[pr(6, "CLOSED", 25.0)]), (vec![], 0));
    }

    #[test]
    fn the_checked_out_branch_counts_after_what_the_agent_did_unless_that_is_over() {
        let here = || Some(pr(9, "OPEN", 0.0));
        assert_eq!(numbers(&[], here(), &[]).0, [9]);
        assert_eq!(numbers(&[5], here(), &[pr(5, "OPEN", 0.0)]).0, [5, 9]);
        assert_eq!(numbers(&[5], here(), &[pr(5, "MERGED", 1.0)]).0, [9, 5]);
    }

    #[test]
    fn a_branch_without_an_answer_is_not_one_without_a_pull_request() {
        let mut own = Own {
            tab: "t".into(),
            soon: false,
            session: Session::default(),
            folder: String::new(),
            here: Some(of(Head::Branch("here".into()))),
        };
        assert_eq!(own.answer(&HashMap::new(), NOW), None);
        let none = HashMap::from([(of(Head::Branch("here".into())), Vec::new())]);
        assert_eq!(own.answer(&none, NOW), Some(Vec::new()));
    }
}
