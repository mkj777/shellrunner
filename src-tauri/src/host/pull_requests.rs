//! Agents whose work is in a pull request: they sleep while it is open, and once it is merged or
//! closed their workspace closes. GitHub is asked about all of them in one question, often only
//! while an answer may change what the sidebar shows.

use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use super::checks::Seen;
use super::conflicts::Open;
use super::github::{self, Answers, Branch, Lists, Quota, Stand, Trouble};
use super::own_work::{Found, Own};
use super::tasks::{short_title, text, Outcome, Task, DONE, TITLE};
use super::{Core, Msg};
use crate::bus;
use crate::model::PullRequest;
use crate::worked::Head;

/// Seconds an agent of `start_agent` is idle before it sleeps, which hands nothing in and may still be talked to.
const RESTED_LONG: f64 = 1800.0;
/// How many times longer the next question waits if no agent is about to need the answer.
pub(super) const SELDOM: f64 = 12.0;
/// The same at most, after GitHub could not be asked several times.
const AFTER_TROUBLE: f64 = 60.0;
/// Seconds an agent may be done with its turn and still have a new pull request.
const JUST_WORKED: f64 = 60.0;

#[derive(Default)]
pub(super) struct Watch {
    /// When GitHub is asked next.
    at: f64,
    /// When it is asked also if nobody is about to need the answer.
    seldom_at: f64,
    asking: bool,
    /// How often in a row GitHub could not be asked.
    failed: i32,
    covered: HashMap<String, Covered>,
    /// Agents that went on after the merge: their pull request does not have all of their work.
    ahead: HashSet<String>,
    /// Why agents whose pull request is over are still there, by terminal.
    stays: HashMap<String, &'static str>,
    /// Branches with something to fix, whose earlier commits are asked about too.
    pub(super) back: BTreeSet<Branch>,
}

/// Which heads of pull requests have all the work of an agent, as finding out starts git.
#[derive(Default, Clone)]
struct Covered {
    at: f64,
    heads: HashMap<String, bool>,
}

/// An agent whose branch has a pull request or may get one.
struct Waiting {
    /// The task, or the terminal of an agent without one.
    task: Option<String>,
    tab: String,
    repo: String,
    worktree: String,
    branch: String,
    /// When an agent without a task started.
    since: f64,
    /// Whether the answer may put the agent to sleep or close it, and is not only shown.
    decides: bool,
    /// Whether a pull request of it is known.
    known: bool,
    /// Whether the answer is wanted as soon as possible.
    soon: bool,
    covered: Covered,
    /// It has work that came after its pull request was over.
    ahead: bool,
    /// The newest commit of its open pull request.
    seen: Option<Seen>,
}

/// What a round of questions came to.
struct Round {
    answers: Vec<(Waiting, Stand)>,
    own: Vec<Found>,
    /// Of pull requests whose agent is gone.
    left: Vec<Seen>,
    /// The pull requests that are merged or closed, by project and number.
    over: Vec<(String, u64)>,
    /// All open ones of the repositories where one has a conflict.
    open: HashMap<String, Vec<Open>>,
    quota: Option<Quota>,
    /// Why there is no answer at all.
    trouble: Option<Trouble>,
}

impl Waiting {
    /// Its project, leaving in `branch` the one that is asked about.
    fn place(&mut self) -> Branch {
        let here = Path::new(&self.worktree).is_dir();
        // Without a task nothing holds an agent to the branch it started on.
        let current = match (&self.task, here) {
            (None, true) => crate::worktree::current_branch(&self.worktree),
            _ => None,
        };
        if let Some(current) = current {
            self.branch = current;
        }
        let branch = Head::Branch(self.branch.clone());
        (super::rights::project_of(&self.repo), branch)
    }

    /// What became of its pull requests in `list`.
    fn judge(&mut self, list: Vec<Value>, keep: f64) -> Stand {
        let now = bus::now();
        let mut covered = std::mem::take(&mut self.covered);
        if now - covered.at >= keep {
            covered = Covered {
                at: now,
                ..Covered::default()
            };
        }
        let covered = RefCell::new(covered);
        let (stand, ahead) = github::stand(
            list,
            |pr| self.task.is_some() || self.was_open_at_start(pr),
            |pr| self.task.is_some() || self.is_covered_by(pr, &covered),
        );
        self.covered = covered.into_inner();
        self.ahead = ahead;
        stand
    }

    /// Takes the newest commit of the open pull request in `list`, asked as `place`.
    fn look_at_checks(&mut self, list: &[Value], place: &Branch) {
        self.seen = github::report(list).map(|report| Seen {
            tab: self.tab.clone(),
            project: place.0.clone(),
            asked: place.clone(),
            report,
            rank: f64::MAX,
        });
    }

    /// Whether a pull request that is over was still open when the agent started: a branch name
    /// can be used again.
    fn was_open_at_start(&self, pr: &Value) -> bool {
        let closed = pr["closedAt"].as_str().and_then(crate::limits::unix_time);
        closed.is_none_or(|at| at >= self.since.floor())
    }

    /// Whether a pull request has all the agent's work: it can go on after a merge. An agent is
    /// never closed on a remembered answer.
    fn is_covered_by(&self, pr: &Value, known: &RefCell<Covered>) -> bool {
        let Some(head) = pr["headRefOid"].as_str() else {
            return false;
        };
        let before = known.borrow().heads.get(head).copied();
        if let Some(before) = before.filter(|covered| !covered || !self.decides) {
            return before;
        }
        let covered = crate::worktree::is_covered(&self.repo, &self.worktree, &self.branch, head);
        known.borrow_mut().heads.insert(head.to_string(), covered);
        covered
    }
}

/// Asks about all agents at once. A project that is not on github.com has to be asked about branch
/// by branch, so that is done only if `all` is set and for agents that rest or have a pull request.
fn ask(
    waiting: Vec<Waiting>,
    mut own: Vec<Own>,
    left: Vec<(String, u64)>,
    (back, lines): (BTreeSet<Branch>, BTreeSet<String>),
    all: bool,
    keep: f64,
) -> Round {
    let mut together = Vec::new();
    let mut alone = Vec::new();
    for mut w in waiting {
        let place = w.place();
        match github::repository(&place.0) {
            Some(_) => together.push((w, place)),
            None if all && (w.decides || w.known) => alone.push((w, place)),
            None => {}
        }
    }
    let mut round = Round {
        answers: Vec::new(),
        own: Vec::new(),
        left: Vec::new(),
        over: Vec::new(),
        open: HashMap::new(),
        quota: None,
        trouble: None,
    };
    let numbered = |(project, number): &(String, u64)| (project.clone(), Head::Number(*number));
    let mut branches: BTreeSet<Branch> = together.iter().map(|(_, place)| place.clone()).collect();
    branches.extend(own.iter_mut().flat_map(Own::look));
    branches.extend(left.iter().map(numbered));
    let mut found = Some(Lists::new());
    if !branches.is_empty() {
        let branches: Vec<Branch> = branches.into_iter().collect();
        match github::pull_requests_of(&branches, &back, &lines) {
            Ok(Answers { lists, open, quota }) => {
                round.quota = quota;
                round.open = open;
                for (mut w, place) in together {
                    if let Some(list) = lists.get(&place) {
                        w.look_at_checks(list, &place);
                        let stand = w.judge(list.clone(), keep);
                        round.answers.push((w, stand));
                    }
                }
                for place in left.iter().map(numbered) {
                    let Some(list) = lists.get(&place) else {
                        continue;
                    };
                    if let Some(report) = github::report(list) {
                        round.left.push(Seen {
                            tab: String::new(),
                            project: place.0.clone(),
                            asked: place,
                            report,
                            rank: 0.0,
                        });
                    }
                }
                round.over = over_in(&lists);
                found = Some(lists);
            }
            Err(trouble) => {
                round.trouble = Some(trouble);
                found = None;
            }
        }
    }
    let own = own.into_iter().map(|o| o.found(found.as_ref()));
    round.own = own.collect();
    for (mut w, (project, _)) in alone {
        let here = Path::new(&w.worktree).is_dir();
        let folder = if here { &w.worktree } else { &w.repo };
        if let Ok(list) = github::pull_requests(&project, folder, &w.branch) {
            let stand = w.judge(list, keep);
            round.answers.push((w, stand));
        }
    }
    round
}

fn over_in(lists: &Lists) -> Vec<(String, u64)> {
    let over = lists.iter().flat_map(|((project, _), list)| {
        let done = list.iter().filter(|pr| pr["state"] != "OPEN");
        done.filter_map(|pr| Some((project.clone(), pr["number"].as_u64()?)))
    });
    over.collect()
}

/// Seconds until the next question, which grow as the quota runs out: the agents need it too.
pub(super) fn pause(quota: Option<Quota>, every: f64, now: f64) -> f64 {
    let Some(quota) = quota.filter(|q| q.limit > 0.0) else {
        return every;
    };
    let until_full = (quota.resets - now).max(every);
    match quota.left / quota.limit {
        left if left >= 0.25 => every,
        left if left >= 0.1 => (every * 6.0).min(until_full),
        left if left >= 0.02 => (every * 30.0).min(until_full),
        _ => until_full,
    }
}

/// Seconds until GitHub is asked again after it could not be asked `failed` times in a row.
pub(super) fn retry(trouble: &Trouble, failed: i32, every: f64) -> f64 {
    match trouble.lasting {
        true => every * AFTER_TROUBLE,
        false => every * 2f64.powi(failed.min(10)).min(AFTER_TROUBLE),
    }
}

impl Core {
    /// Asks what became of the pull requests of agents. Says nothing if GitHub does not answer, and
    /// then asks less often.
    pub(super) fn watch_pull_requests(&mut self, now: f64) {
        if self.watch.asking || now < self.watch.at {
            return;
        }
        let every = crate::paths::pull_request_secs();
        self.watch.at = now + every;
        let waiting = self.waiting();
        let own = self.own_work();
        let left = self.checks_left();
        let all = now >= self.watch.seldom_at;
        let soon = waiting.iter().any(|w| w.soon) || own.iter().any(|o| o.soon);
        let nobody = waiting.is_empty() && own.is_empty() && left.is_empty();
        if nobody || !all && !soon {
            return;
        }
        if all {
            self.watch.seldom_at = now + every * SELDOM;
        }
        self.watch.asking = true;
        let tx = self.tx.clone();
        let more = (self.watch.back.clone(), self.line.asked.clone());
        self.runtime.spawn_blocking(move || {
            let round = ask(waiting, own, left, more, all, every * SELDOM);
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.pull_requests_stand(round, now)
            })));
        });
    }

    /// Takes the answers to the question asked at `asked`.
    fn pull_requests_stand(&mut self, round: Round, asked: f64) {
        let every = crate::paths::pull_request_secs();
        self.watch.asking = false;
        self.watch.failed = match round.trouble {
            Some(_) => self.watch.failed.saturating_add(1),
            None => 0,
        };
        self.watch.at = match &round.trouble {
            Some(trouble) => bus::now() + retry(trouble, self.watch.failed, every),
            None => asked + pause(round.quota, every, asked),
        };
        let mut seen = round.left;
        for (mut waiting, stand) in round.answers {
            seen.extend(waiting.seen.take());
            self.note_pull_request(&waiting.tab, &stand);
            let covered = std::mem::take(&mut waiting.covered);
            if !covered.heads.is_empty() {
                self.watch.covered.insert(waiting.tab.clone(), covered);
            }
            match waiting.ahead {
                true => self.watch.ahead.insert(waiting.tab.clone()),
                false => self.watch.ahead.remove(&waiting.tab),
            };
            if !waiting.decides {
                continue;
            }
            match &waiting.task {
                Some(id) => self.task_stands(id, stand),
                None => self.agent_stands(&waiting, stand),
            }
        }
        seen.extend(self.note_own_work(round.own));
        if round.trouble.is_none() {
            self.line_up(&mut seen, &round.open);
        }
        self.note_checks(seen, round.over);
        let tabs = &self.layout.tabs;
        self.watch.covered.retain(|tab, _| tabs.contains_key(tab));
    }

    fn waiting(&self) -> Vec<Waiting> {
        let runs = |tab: &str| self.layout.tabs.get(tab).is_some_and(|t| t.agent.is_some());
        let tasks = self.tasks.list.iter().filter(|t| t.helping.is_none());
        let tasks = tasks.filter_map(|t| {
            let tab = t.agent.clone()?;
            let decides = t.waits_for_merge();
            (decides || !t.closed && runs(&tab)).then_some(())?;
            Some(Waiting {
                task: Some(t.id.clone()),
                repo: t.folder.clone(),
                worktree: t.worktree.clone()?,
                branch: t.branch.clone()?,
                since: 0.0,
                decides,
                known: self.shown(&tab).is_some(),
                soon: decides || self.may_change_soon(&tab),
                covered: Covered::default(),
                ahead: false,
                seen: None,
                tab,
            })
        });
        let agents = self.layout.tabs.iter().filter_map(|(tab, t)| {
            let own = t.own_tree.as_ref().filter(|_| t.agent.is_some())?;
            Some(Waiting {
                task: None,
                tab: tab.clone(),
                repo: own.repo.clone(),
                worktree: own.path.clone(),
                branch: own.branch.clone(),
                since: own.at,
                decides: self.may_leave(tab),
                known: t.pull_request.is_some(),
                soon: self.may_change_soon(tab) || self.may_close_soon(tab),
                covered: self.watch.covered.get(tab).cloned().unwrap_or_default(),
                ahead: false,
                seen: None,
            })
        });
        tasks.chain(agents).collect()
    }

    fn shown(&self, tab: &str) -> Option<&PullRequest> {
        self.layout.tabs.get(tab)?.pull_request.as_ref()
    }

    /// Whether the pull request of the agent in `tab` may look different any moment: it is open, or
    /// the agent works or just did and may have opened one.
    pub(super) fn may_change_soon(&self, tab: &str) -> bool {
        let open = self.shown(tab).is_some_and(|pr| pr.over.is_none());
        let works = self.terms.get(tab).is_some_and(|t| t.busy())
            || self.bus.pane(tab).is_some_and(|p| p.status == "working");
        open || works || !self.rested(tab, JUST_WORKED)
    }

    /// Whether nothing holds the agent in `tab` any more after its pull request was over.
    fn may_close_soon(&self, tab: &str) -> bool {
        self.shown(tab).is_some_and(|pr| pr.over.is_some())
            && !self.watch.ahead.contains(tab)
            && !self.looked_at(tab)
            && self.may_leave(tab)
    }

    /// Keeps the pull request of the agent in `tab` for its row in the sidebar.
    pub(super) fn note_pull_request(&mut self, tab: &str, stand: &Stand) {
        let Some(t) = self.layout.tabs.get_mut(tab) else {
            return;
        };
        let shown = stand.shown().filter(|_| t.agent.is_some());
        if t.pull_request != shown {
            t.pull_request = shown;
            self.changed();
        }
    }

    fn task_stands(&mut self, id: &str, stand: Stand) {
        let Some(t) = self.task_mut(id).filter(|t| t.waits) else {
            return;
        };
        match stand {
            Stand::Open { pr, .. } if t.pull_request.as_ref() == Some(&pr) => return,
            Stand::Open { pr, .. } => t.pull_request = Some(pr),
            Stand::Over { pr, .. } => {
                t.pull_request = Some(pr);
                t.waits = false;
            }
            Stand::Missing if t.pull_request.is_none() => t.waits = false,
            Stand::Missing => return,
        }
        self.save_tasks();
    }

    fn agent_stands(&mut self, agent: &Waiting, stand: Stand) {
        let tab = agent.tab.as_str();
        if agent.ahead || !self.may_leave(tab) || self.looked_at(tab) {
            return;
        }
        match stand {
            Stand::Over { pr, merged } => self.close_merged(agent, pr, merged),
            Stand::Open { draft: false, .. }
                if self.rested(tab, RESTED_LONG) && self.can_come_back(tab) =>
            {
                self.put_to_sleep_now(tab)
            }
            _ => {}
        }
    }

    /// Closes the workspace of an agent of `start_agent` whose pull request is over. It goes on
    /// the task list as done, where its conversation can be opened again.
    fn close_merged(&mut self, agent: &Waiting, pr: Value, merged: bool) {
        let tab = agent.tab.as_str();
        let name = self.workspace_name_of(tab).unwrap_or_default();
        let mut title = short_title(&text(&Value::from(name), 200).replace('\n', " "), TITLE);
        if title.is_empty() {
            title = short_title(&agent.branch, TITLE);
        }
        let pane = self.bus.pane(tab).unwrap_or_default();
        let started_by = self.layout.tabs.get(tab).and_then(|t| t.started_by.clone());
        let how = if merged {
            "merged"
        } else {
            "closed without a merge"
        };
        let now = bus::now();
        self.tasks.next += 1;
        let mut task = Task {
            id: format!("T{}", self.tasks.next),
            title,
            project: super::rights::project_of(&agent.repo),
            folder: agent.repo.clone(),
            computer: self.computer_name(),
            state: DONE.into(),
            agent: Some(agent.tab.clone()),
            branch: Some(agent.branch.clone()),
            worktree: Some(agent.worktree.clone()),
            pull_request: Some(pr),
            result: Some(Outcome {
                summary: format!("Its pull request was {how}."),
                ..Outcome::default()
            }),
            by: format!("agent {}", started_by.unwrap_or_default()),
            from: pane.starter.unwrap_or_default(),
            provider: pane.kind.unwrap_or_default(),
            model: pane.model.unwrap_or_default(),
            effort: pane.effort,
            at: now,
            changed: now,
            ..Task::default()
        };
        task.close();
        self.tasks.list.push(task);
        self.drop_tab(tab);
        self.save();
        self.save_tasks();
    }

    /// Whether an agent with a worktree of its own may be put to sleep or closed: it rests, and
    /// the user did not take its workspace by pinning it or by opening something beside it.
    fn may_leave(&self, tab: &str) -> bool {
        let has_agent = self.layout.tabs.get(tab).is_some_and(|t| t.agent.is_some());
        let rests = self.bus.pane(tab).is_some_and(|p| p.status == "idle");
        let idle =
            self.asleep.contains(tab) || rests && self.rested(tab, crate::paths::rested_secs());
        has_agent && !self.is_pinned(tab) && idle && self.may_close(tab)
    }

    /// Whether the pull request that ends the agent in `tab` is merged.
    fn is_merged(&self, tab: &str) -> bool {
        let pr = self.shown(tab);
        pr.is_some_and(|pr| pr.over.as_deref() == Some("merged"))
            && self.goes_with_its_pull_request(tab)
    }

    /// Whether the user keeps the workspace of `tab` by pinning it.
    pub(super) fn is_pinned(&self, tab: &str) -> bool {
        let place = self.layout.place_of(tab);
        place
            .and_then(|(ws, _)| self.layout.workspace(&ws))
            .is_some_and(|w| w.pinned)
    }

    /// Whether closing `tab` cuts nothing off.
    pub(super) fn may_close(&self, tab: &str) -> bool {
        self.held_by(tab).is_none()
    }

    /// What closing `tab` would cut off: a turn, question, draft, message, held call or another
    /// terminal in the worktree of its agent.
    fn held_by(&self, tab: &str) -> Option<&'static str> {
        let t = self.layout.tabs.get(tab)?;
        let worktree = t
            .own_tree
            .as_ref()
            .map(|own| own.path.as_str())
            .or_else(|| self.task_tab(tab)?.worktree.as_deref());
        if worktree.is_some_and(|w| self.others_in(w, tab)) {
            return Some("another terminal is in its worktree");
        }
        let coming = self.held_events.iter().any(|(to, ..)| to == tab);
        if t.agent.is_some() && (coming || self.bus.has_messages(tab)) {
            return Some("a message waits for it");
        }
        let term = self.terms.get(tab)?;
        let said = self.bus.pane(tab).map(|p| p.status).unwrap_or_default();
        if self.holds_call(tab) || term.status == "asking" || said == "asking" {
            return Some("it waits for your answer");
        }
        if term.busy() || said == "working" {
            return Some("it is working");
        }
        if Self::has_text(term) && !self.is_merged(tab) {
            return Some("unsent text is in its input");
        }
        let typing = term.input.waiting().is_some() || term.handover.is_some();
        typing.then_some("something is still being typed into it")
    }

    /// Why an agent stays although its pull request is over, as the window shows it.
    pub(super) fn stays(&self, tab: &str) -> Option<&'static str> {
        self.watch.stays.get(tab).copied()
    }

    /// Looks again why agents whose pull request is over are still there.
    pub(super) fn watch_stays(&mut self) {
        let over =
            |t: &crate::model::Tab| t.pull_request.as_ref().is_some_and(|p| p.over.is_some());
        let tabs = self
            .layout
            .tabs
            .iter()
            .filter(|(tab, t)| over(t) && self.goes_with_its_pull_request(tab));
        let stays: HashMap<String, &'static str> = tabs
            .filter_map(|(tab, _)| Some((tab.clone(), self.why_it_stays(tab)?)))
            .collect();
        if stays != self.watch.stays {
            self.watch.stays = stays;
            self.state_dirty = true;
        }
    }

    fn why_it_stays(&self, tab: &str) -> Option<&'static str> {
        if self.is_pinned(tab) {
            return Some("its workspace is pinned");
        }
        let ahead = self.watch.ahead.contains(tab);
        let task = self.task_tab(tab);
        let open = task.is_some_and(Task::open);
        let looked_at = task.is_none() && self.looked_at(tab);
        self.held_by(tab)
            .or(open.then_some("its task is not handed in yet"))
            .or(ahead.then_some("it has work that came after its pull request"))
            .or(looked_at.then_some("you are looking at it"))
    }

    /// Whether a terminal other than `tab` is in `folder`.
    pub(super) fn others_in(&self, folder: &str, tab: &str) -> bool {
        let mut others = self.layout.tabs.iter().filter(|(id, _)| *id != tab);
        others.any(|(_, t)| super::task_close::is_in(&t.cwd, folder))
    }

    /// Whether the agent in `tab` has been idle for `long` seconds and no message was handed to it
    /// since.
    pub(super) fn rested(&self, tab: &str, long: f64) -> bool {
        let now = bus::now();
        let since = |at: Option<f64>| at.is_none_or(|at| now - at >= long);
        since(self.bus.pane(tab).map(|p| p.at))
            && since(self.terms.get(tab).map(|t| t.status_at))
            && since(self.posted.get(tab).copied())
    }

    /// Whether somebody looks at `tab` right now, in a window or as a chat on the phone. Being
    /// attached says nothing: a window stays attached to every terminal it once showed.
    pub(super) fn looked_at(&self, tab: &str) -> bool {
        self.watched(tab)
            || self
                .clients
                .values()
                .any(|c| c.chat.as_ref().is_some_and(|chat| chat.tab == tab))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::PaneState;
    use crate::host::Term;
    use crate::model::{Agent, OwnTree, Tab};
    use serde_json::json;

    struct Stage {
        core: Core,
        root: std::path::PathBuf,
        _messages: std::sync::mpsc::Receiver<Msg>,
        _runtime: tokio::runtime::Runtime,
    }

    impl Drop for Stage {
        fn drop(&mut self) {
            crate::paths::TEST_ROOT.set(None);
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    impl Stage {
        fn new() -> Stage {
            let root = std::env::temp_dir().join(format!("sr-pulls-{}", bus::unique()));
            crate::paths::TEST_ROOT.set(Some(root.clone()));
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            let (tx, _messages) = std::sync::mpsc::channel();
            let core = Core::new(tx, runtime.handle().clone());
            Stage {
                core,
                root,
                _messages,
                _runtime: runtime,
            }
        }

        /// An agent of `start_agent` with a worktree, in `status` for `secs` seconds.
        fn agent(&mut self, status: &str, secs: f64) -> String {
            let own_tree = OwnTree {
                repo: "repo".into(),
                path: self.root.join("tree").to_string_lossy().into_owned(),
                branch: "fix".into(),
                at: 0.0,
            };
            let tab = Tab {
                agent: Some(Agent::default()),
                own_tree: Some(own_tree),
                ..Tab::default()
            };
            let (_, tab) = self.core.layout.create_workspace(tab, ".claude");
            let mut term = Term::new();
            term.status = status.into();
            term.status_at = bus::now() - secs;
            self.core.terms.insert(tab.clone(), term);
            let pane = PaneState {
                pane: tab.clone(),
                status: status.into(),
                at: bus::now() - secs,
                ..PaneState::default()
            };
            self.core.bus.save_pane(&pane).unwrap();
            tab
        }

        fn soon(&self) -> Vec<bool> {
            self.core.waiting().iter().map(|w| w.soon).collect()
        }

        /// Hands the host the answer that every agent's pull request stands at `stand`.
        fn answer(&mut self, stand: &Stand) {
            let waiting = self.core.waiting().into_iter();
            let round = Round {
                answers: waiting.map(|w| (w, stand.clone())).collect(),
                own: Vec::new(),
                left: Vec::new(),
                over: Vec::new(),
                open: HashMap::new(),
                quota: None,
                trouble: None,
            };
            self.core.pull_requests_stand(round, bus::now());
        }
    }

    fn shown(over: Option<&str>) -> Option<PullRequest> {
        Some(PullRequest {
            number: 7,
            url: "u".into(),
            draft: over.is_none(),
            over: over.map(Into::into),
            checks: None,
            cancelled: Vec::new(),
        })
    }

    fn draft() -> Stand {
        Stand::Open {
            pr: json!({"number": 7, "url": "u"}),
            draft: true,
            checks: None,
            cancelled: Vec::new(),
        }
    }

    fn over(merged: bool) -> Stand {
        Stand::Over {
            pr: json!({"number": 7, "url": "u"}),
            merged,
        }
    }

    fn merged() -> Stand {
        over(true)
    }

    #[test]
    fn a_working_agent_shows_its_pull_request_and_is_neither_closed_nor_put_to_sleep() {
        let mut stage = Stage::new();
        let tab = stage.agent("working", 7200.0);
        assert!(!stage.core.waiting()[0].decides);
        for (stand, over) in [(draft(), None), (merged(), Some("merged"))] {
            stage.answer(&stand);
            assert_eq!(stage.core.layout.tabs[&tab].pull_request, shown(over));
            assert!(stage.core.terms.contains_key(&tab));
        }
        assert!(stage.core.tasks.list.is_empty());
    }

    #[test]
    fn a_resting_agent_closes_once_its_pull_request_is_merged() {
        let mut stage = Stage::new();
        let tab = stage.agent("idle", 7200.0);
        stage.answer(&draft());
        assert!(stage.core.layout.tabs.contains_key(&tab));
        stage.answer(&merged());
        assert!(!stage.core.layout.tabs.contains_key(&tab));
        assert_eq!(stage.core.tasks.list.len(), 1);
    }

    #[test]
    fn unsent_text_holds_an_agent_only_until_its_pull_request_is_merged() {
        let mut stage = Stage::new();
        let tab = stage.agent("idle", 7200.0);
        let term = stage.core.terms.get_mut(&tab).unwrap();
        term.input.typed("half a sentence", bus::now() - 60.0);
        let ready = Stand::Open {
            pr: json!({"number": 7, "url": "u"}),
            draft: false,
            checks: None,
            cancelled: Vec::new(),
        };
        for stand in [ready, over(false)] {
            stage.answer(&stand);
            stage.answer(&stand);
            assert!(
                stage.core.terms.contains_key(&tab),
                "neither asleep nor closed"
            );
        }
        stage.core.watch_stays();
        let stays = stage.core.stays(&tab);
        assert_eq!(stays, Some("unsent text is in its input"));

        stage.answer(&merged());
        assert_eq!(stage.soon(), [true], "the next question comes at once");
        stage.answer(&merged());
        assert!(!stage.core.layout.tabs.contains_key(&tab));
        assert_eq!(stage.core.tasks.list.len(), 1);
    }

    #[test]
    fn an_agent_that_works_or_asks_stays_after_the_merge() {
        for status in ["working", "asking"] {
            let mut stage = Stage::new();
            let tab = stage.agent(status, 7200.0);
            for _ in 0..2 {
                stage.answer(&merged());
            }
            assert!(stage.core.layout.tabs.contains_key(&tab), "{status}");
        }
    }

    #[test]
    fn a_suggestion_in_the_input_does_not_keep_an_agent_awake() {
        let mut stage = Stage::new();
        let tab = stage.agent("idle", 7200.0);
        let rule = "─".repeat(40);
        let suggestion = "❯ \x1b[7mI\x1b[2m\x1b[27m want it merged\x1b[22m";
        let term = stage.core.terms.get_mut(&tab).unwrap();
        term.screen
            .feed(format!("{rule}\r\n{suggestion}\r\n{rule}").as_bytes());
        assert!(stage.core.is_resting(&tab));
    }

    #[test]
    fn a_task_handed_in_closes_after_the_merge_with_text_in_its_input() {
        let mut stage = Stage::new();
        let tab = stage.agent("idle", 7200.0);
        let own = stage.core.layout.tabs.get_mut(&tab).unwrap();
        let tree = own.own_tree.take().unwrap();
        stage.core.tasks.list.push(Task {
            id: "T1".into(),
            state: DONE.into(),
            waits: true,
            agent: Some(tab.clone()),
            folder: tree.repo,
            worktree: Some(tree.path),
            branch: Some(tree.branch),
            ..Task::default()
        });
        let term = stage.core.terms.get_mut(&tab).unwrap();
        term.input.typed("half a sentence", bus::now() - 60.0);
        stage.answer(&draft());
        stage.core.close_finished_tasks();
        assert!(stage.core.terms.contains_key(&tab));
        stage.answer(&merged());
        stage.core.close_finished_tasks();
        assert!(!stage.core.layout.tabs.contains_key(&tab));
    }

    #[test]
    fn an_open_task_shows_its_pull_request_and_stays_open() {
        let mut stage = Stage::new();
        let tab = stage.agent("working", 0.0);
        let own = stage.core.layout.tabs.get_mut(&tab).unwrap();
        let tree = own.own_tree.take().unwrap();
        stage.core.tasks.list.push(Task {
            id: "T1".into(),
            state: super::super::tasks::WORKING.into(),
            agent: Some(tab.clone()),
            folder: tree.repo,
            worktree: Some(tree.path),
            branch: Some(tree.branch),
            ..Task::default()
        });
        assert_eq!(stage.soon(), [true]);
        for (stand, over) in [(draft(), None), (merged(), Some("merged"))] {
            stage.answer(&stand);
            assert_eq!(stage.core.layout.tabs[&tab].pull_request, shown(over));
        }
        let task = &stage.core.tasks.list[0];
        assert!(task.open() && !task.waits && task.pull_request.is_none());
        stage.core.terms.get_mut(&tab).unwrap().status = "idle".into();
        let pane = PaneState {
            pane: tab.clone(),
            status: "idle".into(),
            ..PaneState::default()
        };
        stage.core.bus.save_pane(&pane).unwrap();
        stage.core.watch_stays();
        assert_eq!(
            stage.core.stays(&tab),
            Some("its task is not handed in yet")
        );
    }

    #[test]
    fn github_is_asked_often_only_while_something_may_change() {
        let mut stage = Stage::new();
        assert!(stage.soon().is_empty());
        let tab = stage.agent("idle", 7200.0);
        assert_eq!(stage.soon(), [false]);
        for over in [None, Some("merged")] {
            stage.core.layout.tabs.get_mut(&tab).unwrap().pull_request = shown(over);
            assert_eq!(stage.soon(), [true]);
        }
        stage.core.watch.ahead.insert(tab.clone());
        assert_eq!(stage.soon(), [false], "it went on after the merge");
        stage.agent("idle", 20.0);
        stage.agent("working", 7200.0);
        assert_eq!(stage.soon().iter().filter(|soon| **soon).count(), 2);
    }

    #[test]
    fn github_is_asked_less_often_when_the_quota_runs_out_or_it_does_not_answer() {
        let left = |left: f64| {
            let quota = Quota {
                left,
                limit: 5000.0,
                resets: 2000.0,
            };
            pause(Some(quota), 10.0, 0.0)
        };
        assert_eq!(
            [4000.0, 1000.0, 300.0, 50.0].map(left),
            [10.0, 60.0, 300.0, 2000.0]
        );
        assert_eq!(pause(None, 10.0, 0.0), 10.0);
        let trouble = |lasting| Trouble {
            said: String::new(),
            lasting,
        };
        let waits = [1, 2, 3, 9].map(|failed| retry(&trouble(false), failed, 10.0));
        assert_eq!(waits, [20.0, 40.0, 80.0, 600.0]);
        assert_eq!(retry(&trouble(true), 1, 10.0), 600.0);
    }
}
