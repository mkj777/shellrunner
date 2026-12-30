//! What waits for the user and what goes on to the merge by itself: said of every workspace, and
//! of the user's open pull requests on GitHub, which need no agent or task here.

use serde_json::{json, Value};
use std::collections::HashMap;

use super::checks::Agent;
use super::github::{self, Mine};
use super::pull_requests::{pause, retry};
use super::tasks::{Task, DONE, NEEDS_YOU};
use super::{Core, Msg};
use crate::bus;
use crate::model::{Checks, PullRequest};

/// How many questions about the agents' pull requests go by for one about all of the user's.
const SELDOM: f64 = 5.0;
/// Seconds an agent rests before its work counts as finished, and a pull request stands ready
/// before it counts as left to the user: its label and checks come a moment later.
const SETTLED: f64 = 60.0;
/// Seconds after the last commit of a draft without an agent here: one elsewhere may be at it.
const UNTOUCHED: f64 = 600.0;
const NO_AGENT: &str = "It needs more work, but no agent could start for it yet.";

#[derive(Default)]
pub(super) struct All {
    at: f64,
    asking: bool,
    failed: i32,
    list: HashMap<String, Mine>,
    /// Since when each is seen as ready for review.
    ready: HashMap<String, f64>,
    /// When GitHub last answered.
    answered: Option<f64>,
    error: Option<String>,
}

/// What the user has to do.
#[derive(Debug, Clone, PartialEq)]
struct Need {
    /// `call`, `question`, `fix`, `blocked`, `merge` or `look`.
    kind: &'static str,
    text: String,
    since: Option<f64>,
    url: Option<String>,
}

impl Need {
    fn new(kind: &'static str, text: impl Into<String>, since: Option<f64>) -> Need {
        Need {
            kind,
            text: text.into(),
            since: since.filter(|at| *at > 0.0),
            url: None,
        }
    }

    fn value(self) -> Value {
        json!({"kind": self.kind, "text": self.text, "since": self.since, "url": self.url})
    }
}

/// What a pull request that is ready for review needs from the user, if its checks are done.
fn of_ready(mine: &Mine, since: Option<f64>, now: f64) -> Option<Need> {
    if mine.draft {
        return None;
    }
    if let Some((why, at)) = mine.stopped.as_ref().filter(|_| !mine.auto_merge) {
        return Some(Need::new("blocked", why.clone(), Some(*at)));
    }
    // Also with `auto-merge`, which waits for ever if nobody solves it.
    if mine.conflict {
        return Some(Need::new("fix", "It has a merge conflict.", since));
    }
    since
        .filter(|at| !mine.auto_merge && now - at >= SETTLED)
        .map(|at| Need::new("merge", "", Some(at)))
}

/// What a pull request without an agent here needs from the user.
fn of_left(mine: &Mine, stuck: Option<&'static str>, ready: Option<f64>, now: f64) -> Option<Need> {
    if mine.running {
        return None;
    }
    if let Some(why) = stuck.filter(|_| mine.red || mine.conflict) {
        return Some(Need::new("fix", why, mine.pushed));
    }
    if mine.draft {
        let rests = mine.pushed.is_none_or(|at| now - at >= UNTOUCHED);
        return rests.then(|| Need::new("look", "", mine.pushed));
    }
    match of_ready(mine, ready, now) {
        Some(need) if need.kind != "merge" || !mine.red => Some(need),
        _ => ready
            .filter(|at| mine.red && now - at >= SETTLED)
            .map(|at| Need::new("fix", "A check failed.", Some(at))),
    }
}

impl Core {
    /// Asks for all open pull requests of the user, while a window or phone shows them.
    pub(super) fn watch_waiting(&mut self, now: f64) {
        let shown = self.clients.values().any(|c| c.greeted && c.feed.is_none());
        if self.all.asking || now < self.all.at || !shown {
            return;
        }
        self.all.asking = true;
        let tx = self.tx.clone();
        self.runtime.spawn_blocking(move || {
            let found = github::mine();
            let _ = tx.send(Msg::Run(Box::new(move |core| core.waiting_found(found))));
        });
    }

    fn waiting_found(
        &mut self,
        found: Result<(Vec<Mine>, Option<github::Quota>), github::Trouble>,
    ) {
        let every = crate::paths::pull_request_secs() * SELDOM;
        let now = bus::now();
        let all = &mut self.all;
        all.asking = false;
        match found {
            Ok((list, quota)) => {
                all.failed = 0;
                all.error = None;
                all.answered = Some(now);
                all.at = now + pause(quota, every, now);
                let before = std::mem::take(&mut all.ready);
                let ready = list.iter().filter(|m| !m.draft && !m.running);
                all.ready = ready
                    .map(|m| (m.url.clone(), before.get(&m.url).copied().unwrap_or(now)))
                    .collect();
                all.list = list.into_iter().map(|m| (m.url.clone(), m)).collect();
            }
            Err(trouble) => {
                all.failed = all.failed.saturating_add(1);
                all.at = now + retry(&trouble, all.failed, every);
                all.error = Some(trouble.said);
            }
        }
        self.state_dirty = true;
    }

    /// The user's open pull requests; the window leaves out those that stand at a workspace.
    pub(super) fn waiting_state(&self) -> Value {
        let now = bus::now();
        let mut list: Vec<&Mine> = self.all.list.values().collect();
        list.sort_by(|a, b| a.url.cmp(&b.url));
        let list: Vec<Value> = list
            .into_iter()
            .map(|m| {
                let ready = self.all.ready.get(&m.url).copied();
                let need = match self.detached_with(&m.url) {
                    Some((tab, pr)) => self.left_to_user(tab, pr, now),
                    None => self.left_alone(m, ready, now),
                };
                json!({"number": m.number, "url": m.url, "title": m.title, "project": m.project,
                    "draft": m.draft, "needs": need.map(Need::value)})
            })
            .collect();
        json!({"list": list, "at": self.all.answered, "error": self.all.error})
    }

    /// What a pull request without an agent here needs, unless a fresh one goes on with it.
    fn left_alone(&self, mine: &Mine, ready: Option<f64>, now: f64) -> Option<Need> {
        if let Some(stuck) = self.rework_at(&mine.url) {
            return stuck.then(|| Need::new("fix", NO_AGENT, mine.pushed));
        }
        let gave_up = self.gave_up_on(&mine.url);
        let comes = || {
            let url = &mine.url;
            let answering = self.answering(url).unwrap_or_default();
            let here = self.settings.check_watch
                && (self.fixer("", url) != Agent::Gone
                    || self.fixer(answering, url) != Agent::Gone);
            let mut peers = self.peers.values().filter(|p| p.online());
            here || peers.any(|p| {
                p.answered().any(|theirs| theirs == url)
                    && !p.conflicts("gaveUp").any(|theirs| theirs == url)
            })
        };
        of_left(mine, gave_up, ready, now)
            .filter(|need| need.kind != "fix" || gave_up.is_some() || !comes())
    }

    /// The detached terminal whose agent works on the pull request at `url`.
    fn detached_with(&self, url: &str) -> Option<(&String, &PullRequest)> {
        self.layout.detached.iter().find_map(|id| {
            let tab = self.layout.tabs.get(id)?;
            let pr = tab.pull_request.as_ref()?;
            (tab.agent.is_some() && pr.url == url).then_some((id, pr))
        })
    }

    /// The task of the agent in `tab` whose work ends in a pull request.
    fn building(&self, tab: &str) -> Option<&Task> {
        self.task_tab(tab)
            .filter(|t| t.branch.is_some() && t.helping.is_none())
    }

    /// Whether what the agents in `tabs` build waits for the user's look (`review`) or goes on to
    /// the merge without it (`auto`); none if they build nothing on a branch of their own.
    pub(super) fn flow(&self, tabs: &[String], pr: Option<&PullRequest>) -> Option<&'static str> {
        let own_tree = |tab: &String| {
            let t = self.layout.tabs.get(tab);
            t.is_some_and(|t| t.agent.is_some() && t.own_tree.is_some())
        };
        let task = tabs.iter().find_map(|tab| self.building(tab));
        if task.is_none() && !tabs.iter().any(own_tree) {
            return None;
        }
        let released = pr
            .and_then(|pr| self.all.list.get(&pr.url))
            .is_some_and(|m| m.auto_merge);
        if released || task.is_some_and(|t| t.autopilot) {
            return Some("auto");
        }
        // One that is over leaves nothing to look at.
        pr.is_none_or(|pr| pr.over.is_none()).then_some("review")
    }

    /// What the agents in `tabs` need from the user; `pr` is the pull request their row shows.
    pub(super) fn needs(&self, tabs: &[String], pr: Option<(&String, &PullRequest)>) -> Value {
        let now = bus::now();
        let call = tabs.iter().find_map(|tab| self.open_call(tab));
        let others = tabs.iter().filter_map(|tab| {
            let other = self.layout.tabs.get(tab)?.pull_request.as_ref()?;
            let shown = pr.is_some_and(|(_, pr)| pr.url == other.url);
            (!shown).then_some((tab, other))
        });
        let need = call
            .map(|(tool, at)| Need::new("call", tool, Some(at)))
            .or_else(|| tabs.iter().find_map(|tab| self.asked_of_user(tab)))
            .or_else(|| {
                pr.into_iter()
                    .chain(others)
                    .find_map(|(tab, pr)| self.left_to_user(tab, pr, now))
            });
        json!(need.map(Need::value))
    }

    fn asked_of_user(&self, tab: &str) -> Option<Need> {
        let task = self.task_of(tab);
        if let Some(t) = task.filter(|t| t.state == NEEDS_YOU) {
            let question = t.question.clone().unwrap_or_default();
            let mut need = Need::new("question", question.text, Some(t.changed));
            need.url = question.comment;
            return Some(need);
        }
        let term = self.terms.get(tab)?;
        let asks = self.building(tab).is_some() && term.status == "asking";
        asks.then(|| Need::new("question", "", Some(term.status_at)))
    }

    fn left_to_user(&self, tab: &str, pr: &PullRequest, now: f64) -> Option<Need> {
        let works = self.terms.get(tab).is_some_and(|t| t.busy())
            || self.bus.pane(tab).is_some_and(|p| p.status == "working");
        let agent = self.layout.tabs.get(tab).is_some_and(|t| t.agent.is_some());
        if !agent || pr.over.is_some() || works || pr.checks == Some(Checks::Running) {
            return None;
        }
        let known = self.all.list.get(&pr.url);
        let pushed = known.and_then(|m| m.pushed);
        let failed = matches!(pr.checks, Some(Checks::Failed { .. }));
        // It may have been fixed since, with nobody left to ask about it.
        let broken = failed || known.is_none_or(|m| m.red || m.conflict);
        if let Some(why) = self.gave_up_on(&pr.url).filter(|_| broken) {
            return Some(Need::new("fix", why, pushed));
        }
        if let Some(stuck) = self.rework_at(&pr.url) {
            return stuck.then(|| Need::new("fix", NO_AGENT, pushed));
        }
        let task = self.building(tab);
        let handed_in = task.is_some_and(|t| t.state == DONE);
        if task.is_some() && !handed_in || !handed_in && !self.rested(tab, SETTLED) {
            return None;
        }
        if pr.draft {
            let since = task.map(|t| t.changed);
            return Some(Need::new("look", "", since.or(pushed)));
        }
        if failed {
            // Its agent is told, unless the user turned that off.
            let told = self.settings.check_watch;
            return (!told).then(|| Need::new("fix", "A check failed.", pushed));
        }
        let known = known?;
        // Its agent is told of a conflict too, once it is its turn.
        let goes_on = known.stopped.is_none() || known.auto_merge;
        if known.conflict && goes_on && self.settings.check_watch {
            return None;
        }
        of_ready(known, self.all.ready.get(&pr.url).copied(), now)
    }

    /// Until when the agent in one of `tabs` stands still because its account is full.
    pub(super) fn stuck_until(&self, tabs: &[String]) -> Option<f64> {
        let now = bus::now();
        let full = tabs.iter().filter_map(|tab| {
            let stopped = self.bus.pane(tab)?.status == "limit";
            let moves = self.terms.get(tab).is_some_and(|t| t.handover.is_some());
            let account = &self.layout.tabs.get(tab)?.account;
            (stopped && !moves).then(|| self.full_account(account, now))?
        });
        full.reduce(f64::min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: f64 = 10_000.0;

    fn mine() -> Mine {
        Mine {
            number: 7,
            url: "u7".into(),
            pushed: Some(NOW - 3600.0),
            ..Mine::default()
        }
    }

    fn kind(m: &Mine, stuck: Option<&'static str>, ready: f64) -> Option<&'static str> {
        of_left(m, stuck, Some(ready), NOW).map(|n| n.kind)
    }

    #[test]
    fn a_draft_nobody_works_on_waits_for_a_look() {
        let draft = Mine {
            draft: true,
            ..mine()
        };
        assert_eq!(kind(&draft, None, NOW), Some("look"));
        assert_eq!(kind(&draft, Some("stuck"), NOW), Some("look"));
        let red = Mine {
            red: true,
            ..draft.clone()
        };
        assert_eq!(kind(&red, Some("stuck"), NOW), Some("fix"));
        let running = Mine {
            running: true,
            ..draft.clone()
        };
        assert_eq!(kind(&running, None, 0.0), None);
        let fresh = Mine {
            pushed: Some(NOW - 30.0),
            ..draft
        };
        assert_eq!(kind(&fresh, None, 0.0), None);
    }

    #[test]
    fn what_a_fresh_agent_goes_on_with_does_not_need_the_user() {
        let mut s = super::super::codex_flow::Stage::new(&[".claude"]);
        let red = Mine {
            red: true,
            ..mine()
        };
        let needs = |core: &Core| {
            let need = core.left_alone(&red, Some(NOW - 90.0), NOW);
            need.map(|n| (n.kind, n.text))
        };
        assert_eq!(needs(&s.core).unwrap().1, "A check failed.");
        s.core.tasks.list.push(Task {
            state: DONE.into(),
            waits: true,
            branch: Some("b".into()),
            worktree: Some("w".into()),
            pull_request: Some(json!({"url": "u7"})),
            ..Task::default()
        });
        assert_eq!(needs(&s.core), None, "one will be told");
        s.core.settings.check_watch = false;
        assert!(needs(&s.core).is_some());
        s.core.tasks.list[0].rework = Some(Default::default());
        assert_eq!(needs(&s.core), None, "one is on its way");
    }

    #[test]
    fn a_ready_one_waits_only_without_the_label_and_after_a_moment() {
        assert_eq!(kind(&mine(), None, NOW - 5.0), None);
        assert_eq!(kind(&mine(), None, NOW - 90.0), Some("merge"));
        let red = Mine {
            red: true,
            ..mine()
        };
        assert_eq!(kind(&red, None, NOW - 90.0), Some("fix"));
        let stopped = Mine {
            stopped: Some(("A finding is open".into(), 5.0)),
            ..mine()
        };
        assert_eq!(kind(&stopped, None, NOW), Some("blocked"));
        let conflicting = Mine {
            conflict: true,
            ..mine()
        };
        assert_eq!(kind(&conflicting, None, NOW), Some("fix"));
        let again = Mine {
            auto_merge: true,
            ..stopped
        };
        assert_eq!(kind(&again, None, 0.0), None);
        let released_red = Mine {
            red: true,
            ..again.clone()
        };
        assert_eq!(kind(&released_red, None, NOW - 90.0), Some("fix"));
        assert_eq!(kind(&released_red, None, NOW - 5.0), None);
        let released_conflicting = Mine {
            conflict: true,
            ..again
        };
        assert_eq!(kind(&released_conflicting, None, NOW), Some("fix"));
    }
}
