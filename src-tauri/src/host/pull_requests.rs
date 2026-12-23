//! Agents whose work is in a pull request: they sleep while it is open, and once it is merged or
//! closed their workspace closes. GitHub is asked only for agents that wait for that.

use serde_json::Value;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::github::{self, Stand};
use super::tasks::{text, Outcome, Task, DONE, TITLE};
use super::{Core, Msg};
use crate::bus;

/// Seconds an agent that handed in is idle before it sleeps, so that no message on its way is lost.
pub(super) const RESTED: f64 = 10.0;
/// The same for an agent of `start_agent`, which hands nothing in: it may still wait for its checks.
const RESTED_LONG: f64 = 1800.0;
/// How many times longer the next question waits after GitHub could not be asked.
const AFTER_TROUBLE: f64 = 5.0;

#[derive(Default)]
pub(super) struct Watch {
    /// When GitHub is asked next.
    at: f64,
    asking: bool,
    /// Agents that went on after the merge: their pull request does not have all of their work.
    ahead: HashSet<String>,
    /// Why agents whose pull request is over are still there, by terminal.
    stays: HashMap<String, &'static str>,
}

/// An agent that waits for its pull request.
struct Waiting {
    /// The task, or the terminal of an agent without one.
    task: Option<String>,
    tab: String,
    repo: String,
    worktree: String,
    branch: String,
    /// When an agent without a task started.
    since: f64,
    /// It has work that came after its pull request was over.
    ahead: bool,
}

impl Waiting {
    /// What became of the pull request, leaving in `branch` the one that was asked about.
    fn ask(&mut self) -> Result<Stand, github::Trouble> {
        let here = Path::new(&self.worktree).is_dir();
        let folder = if here { &self.worktree } else { &self.repo };
        // Without a task nothing holds an agent to the branch it started on.
        let current = match (&self.task, here) {
            (None, true) => crate::worktree::current_branch(&self.worktree),
            _ => None,
        };
        if let Some(current) = current {
            self.branch = current;
        }
        let project = super::rights::project_of(&self.repo);
        let covered = Cell::new(self.task.is_some());
        let stand = github::stand(&project, folder, &self.branch, |pr| {
            covered.set(covered.get() || self.is_covered_by(pr));
            self.task.is_some() || self.was_open_at_start(pr)
        })?;
        self.ahead = !covered.get() && matches!(stand, Stand::Over { .. });
        Ok(stand)
    }

    /// Whether a pull request that is over was still open when the agent started: a branch name
    /// can be used again.
    fn was_open_at_start(&self, pr: &Value) -> bool {
        let closed = pr["closedAt"].as_str().and_then(crate::limits::unix_time);
        closed.is_none_or(|at| at >= self.since.floor())
    }

    /// Whether a pull request has all the agent's work: it can go on after a merge.
    fn is_covered_by(&self, pr: &Value) -> bool {
        pr["headRefOid"].as_str().is_some_and(|head| {
            crate::worktree::is_covered(&self.repo, &self.worktree, &self.branch, head)
        })
    }
}

impl Core {
    /// Asks what became of the pull requests agents wait for. Says nothing if GitHub does not
    /// answer, and then asks less often.
    pub(super) fn watch_pull_requests(&mut self, now: f64) {
        if self.watch.asking || now < self.watch.at {
            return;
        }
        let every = crate::paths::pull_request_secs();
        self.watch.at = now + every;
        let waiting = self.waiting();
        if waiting.is_empty() {
            return;
        }
        self.watch.asking = true;
        let tx = self.tx.clone();
        self.runtime.spawn_blocking(move || {
            let answers: Vec<(Waiting, Stand)> = waiting
                .into_iter()
                .filter_map(|mut w| w.ask().ok().map(|stand| (w, stand)))
                .collect();
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.watch.asking = false;
                if answers.is_empty() {
                    core.watch.at = bus::now() + every * AFTER_TROUBLE;
                }
                for (waiting, stand) in answers {
                    core.note_pull_request(&waiting.tab, &stand);
                    match waiting.ahead {
                        true => core.watch.ahead.insert(waiting.tab.clone()),
                        false => core.watch.ahead.remove(&waiting.tab),
                    };
                    match &waiting.task {
                        Some(id) => core.task_stands(id, stand),
                        None => core.agent_stands(&waiting, stand),
                    }
                }
            })));
        });
    }

    fn waiting(&self) -> Vec<Waiting> {
        let tasks = self.tasks.list.iter().filter(|t| t.waits_for_merge());
        let tasks = tasks.filter_map(|t| {
            Some(Waiting {
                task: Some(t.id.clone()),
                tab: t.agent.clone()?,
                repo: t.folder.clone(),
                worktree: t.worktree.clone()?,
                branch: t.branch.clone()?,
                since: 0.0,
                ahead: false,
            })
        });
        let agents = self.layout.tabs.iter().filter_map(|(tab, t)| {
            let own = t.own_tree.as_ref()?;
            let known = t.agent.is_some() && t.pull_request.is_some();
            (known || self.may_leave(tab)).then(|| Waiting {
                task: None,
                tab: tab.clone(),
                repo: own.repo.clone(),
                worktree: own.path.clone(),
                branch: own.branch.clone(),
                since: own.at,
                ahead: false,
            })
        });
        tasks.chain(agents).collect()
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
            Stand::Open { draft: false, .. } if self.rested(tab, RESTED_LONG) => {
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
        let mut title = text(&Value::from(name), TITLE).replace('\n', " ");
        if title.is_empty() {
            title = agent.branch.chars().take(TITLE).collect();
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
        let idle = self.asleep.contains(tab) || self.is_resting(tab) && self.rested(tab, RESTED);
        has_agent && !self.is_pinned(tab) && idle && self.may_close(tab)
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
        if Self::has_text(term) {
            return Some("unsent text is in its input");
        }
        (!Self::may_sleep(term)).then_some("something is still being typed into it")
    }

    /// Why an agent stays although its pull request is over, as the window shows it.
    pub(super) fn stays(&self, tab: &str) -> Option<&'static str> {
        self.watch.stays.get(tab).copied()
    }

    /// Looks again why agents whose pull request is over are still there.
    pub(super) fn watch_stays(&mut self) {
        let over =
            |t: &crate::model::Tab| t.pull_request.as_ref().is_some_and(|p| p.over.is_some());
        let tabs = self.layout.tabs.iter().filter(|(_, t)| over(t));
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
        let looked_at = self.task_tab(tab).is_none() && self.looked_at(tab);
        self.held_by(tab)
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
