//! Agents whose work is in a pull request: they sleep while it is open, and once it is merged or
//! closed their workspace closes. GitHub is asked only for agents that wait for that.

use serde_json::Value;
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
        github::stand(&project, folder, &self.branch, |pr| {
            self.task.is_some() || self.is_of_this_work(pr)
        })
    }

    /// Whether a pull request that is over was still open when the agent started and has all of
    /// its work: a branch name can be used again, and an agent can go on after a merge.
    fn is_of_this_work(&self, pr: &Value) -> bool {
        let closed = pr["closedAt"].as_str().and_then(crate::limits::unix_time);
        if closed.is_some_and(|at| at < self.since.floor()) {
            return false;
        }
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
            })
        });
        let agents = self.layout.tabs.iter().filter_map(|(tab, t)| {
            let own = t.own_tree.as_ref()?;
            self.may_leave(tab).then(|| Waiting {
                task: None,
                tab: tab.clone(),
                repo: own.repo.clone(),
                worktree: own.path.clone(),
                branch: own.branch.clone(),
                since: own.at,
            })
        });
        tasks.chain(agents).collect()
    }

    /// Keeps the open pull request of the agent in `tab` for its row in the sidebar.
    pub(super) fn note_pull_request(&mut self, tab: &str, stand: &Stand) {
        let Some(t) = self.layout.tabs.get_mut(tab) else {
            return;
        };
        let open = stand.open().filter(|_| t.agent.is_some());
        if t.pull_request != open {
            t.pull_request = open;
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
        if !self.may_leave(tab) || self.looked_at(tab) {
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

    /// Whether closing `tab` cuts nothing off: no turn, question, draft, message or held call, and
    /// no other terminal in the worktree of its agent.
    pub(super) fn may_close(&self, tab: &str) -> bool {
        let Some(t) = self.layout.tabs.get(tab) else {
            return true;
        };
        let worktree = t
            .own_tree
            .as_ref()
            .map(|own| own.path.as_str())
            .or_else(|| self.task_tab(tab)?.worktree.as_deref());
        if worktree.is_some_and(|w| self.others_in(w, tab)) {
            return false;
        }
        let coming = self.held_events.iter().any(|(to, ..)| to == tab);
        if t.agent.is_some() && (coming || self.bus.has_messages(tab)) {
            return false;
        }
        let asks = |s: &str| matches!(s, "working" | "asking");
        self.terms.get(tab).is_none_or(|term| {
            !term.busy()
                && Self::may_sleep(term)
                && !self.holds_call(tab)
                && !self.bus.pane(tab).is_some_and(|p| asks(&p.status))
        })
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
