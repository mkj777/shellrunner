//! Watches the pull requests that agents handed in: merges clean ones, wakes the agent once for what
//! is open, and asks the user where neither helps.

use super::github::{self, Seen, Trouble, Verdict};
use super::tasks::{kind, Question, Task, CHECKING, DONE, NEEDS_YOU, STOPPED, WORKING};
use super::{Core, Msg};
use crate::bus;

/// Why a task needs the user: its pull request, or `gh` itself.
const PULL: &str = "pull request";
const NO_GH: &str = "gh";
/// Looks in a row without an answer, and merges GitHub refuses, before the user hears of it.
const LOOKS: u8 = 20;
const REFUSED: u8 = 3;

/// Seconds between two looks at one pull request; test builds may shorten it.
fn every() -> f64 {
    let short = cfg!(debug_assertions)
        .then(|| std::env::var("SHELLRUNNER_WATCH_SECS").ok())
        .flatten();
    short.and_then(|s| s.parse().ok()).unwrap_or(30.0)
}

impl Task {
    fn pull_number(&self) -> Option<u64> {
        self.pull_request.as_ref()?["number"].as_u64()
    }

    /// Whether the user is needed for its pull request and not for its agent.
    pub(super) fn waits_outside(&self) -> bool {
        self.state == NEEDS_YOU
            && self
                .question
                .as_ref()
                .is_some_and(|q| matches!(q.kind.as_str(), PULL | NO_GH))
    }

    fn is_watched(&self) -> bool {
        self.pull_number().is_some() && (self.state == CHECKING || self.waits_outside())
    }

    /// The strongest model already works on it.
    fn strong(&self) -> bool {
        self.took_over || self.model.contains("opus") || self.model.contains("fable")
    }
}

/// What the agent is told when its pull request is not clean.
fn wake_text(open: &str) -> String {
    format!(
        "Your pull request cannot be merged yet. This is everything that is open now:\n{open}\n\n\
         Fix all of it on your branch, test it and push. If a finding of the review is wrong, answer \
         it in its thread with your reason instead. Then hand in again with finish_task and end your \
         turn: shellrunner watches the checks and runs the review again. Do not merge."
    )
}

impl Core {
    pub(super) fn watches_pull_requests(&self) -> bool {
        self.tasks.list.iter().any(|t| t.state == CHECKING)
    }

    /// Looks at the pull requests whose turn it is; what waits for the user is looked at less often.
    pub(super) fn watch_pull_requests(&mut self) {
        let now = bus::now();
        let due: Vec<(String, String, u64)> = self
            .tasks
            .list
            .iter()
            .filter(|t| t.is_watched() && !self.tasks.looking.contains(&t.id))
            .filter(|t| {
                let pause = every() * if t.state == CHECKING { 1.0 } else { 10.0 };
                let last = self.tasks.looked.get(&t.id);
                last.is_none_or(|at| now - at >= pause)
            })
            .filter_map(|t| Some((t.id.clone(), t.project.clone(), t.pull_number()?)))
            .collect();
        for (id, project, number) in due {
            self.tasks.looking.insert(id.clone());
            self.tasks.looked.insert(id.clone(), now);
            let tx = self.tx.clone();
            self.runtime.spawn_blocking(move || {
                let answer = github::look(&project, number);
                let _ = tx.send(Msg::Run(Box::new(move |core| core.looked(&id, answer))));
            });
        }
    }

    fn watched_task(&self, id: &str) -> Option<&Task> {
        self.tasks
            .list
            .iter()
            .find(|t| t.id == id && t.is_watched())
    }

    fn looked(&mut self, id: &str, answer: Result<Seen, Trouble>) {
        self.tasks.looking.remove(id);
        let Some(t) = self.watched_task(id).cloned() else {
            return;
        };
        let seen = match answer {
            Ok(seen) => seen,
            Err(trouble) => return self.no_answer(id, trouble),
        };
        let mut watch = t.watch.clone();
        watch.failures = 0;
        // What the user was told holds until the commit changes or an endless check ends.
        let told = t.question.as_ref().is_some_and(|q| q.kind == PULL)
            && watch.head == seen.head
            && watch.pending_since.is_none();
        let branch = t.branch.as_deref().unwrap_or("");
        let verdict = github::judge(&seen, &mut watch, branch, t.strong(), every(), bus::now());
        let news = matches!(verdict, Verdict::Wait | Verdict::Merged | Verdict::Closed)
            || verdict == Verdict::Merge && t.yes;
        if told && !news {
            if t.watch.failures > 0 {
                if let Some(t) = self.task_mut(id) {
                    t.watch.failures = 0;
                }
                self.save_tasks();
            }
            return;
        }
        if watch != t.watch {
            if let Some(t) = self.task_mut(id) {
                t.watch = watch;
            }
            self.save_tasks();
        }
        match verdict {
            Verdict::Wait => self.checks_again(id),
            Verdict::Merged => self.look_where_it_lives(id, seen, false),
            Verdict::Closed => self.pull_request_closed(id),
            Verdict::Merge if t.yes => self.merge(id, seen),
            Verdict::Merge => self.needs_user(
                id,
                PULL,
                "Its pull request is clean. You did not order this task yourself, so the merge is up to you: \
                 answer merge and shellrunner does it.",
            ),
            Verdict::Wake(open) => self.wake_for(id, &open),
            Verdict::TakeOver(open) => self.take_over(id, &open),
            Verdict::Rerun(run) => self.rerun(id, run),
            Verdict::NeedsYou(why) => self.needs_user(id, PULL, &why),
        }
    }

    fn no_answer(&mut self, id: &str, trouble: Trouble) {
        let Some(t) = self.task_mut(id) else { return };
        t.watch.failures = t.watch.failures.saturating_add(1);
        if trouble.lasting || t.watch.failures >= LOOKS {
            let why = format!("{}, so its pull request is not watched.", trouble.said);
            self.needs_user(id, NO_GH, &why);
        }
    }

    pub(super) fn needs_user(&mut self, id: &str, kind: &str, why: &str) {
        let Some(t) = self.task_mut(id) else { return };
        let known = t.state == NEEDS_YOU
            && t.question
                .as_ref()
                .is_some_and(|q| q.kind == kind && q.text == why);
        if known {
            return;
        }
        t.state = NEEDS_YOU.into();
        t.question = Some(Question {
            text: why.into(),
            kind: kind.into(),
            ..Question::default()
        });
        t.changed = bus::now();
        let (agent, project) = (t.agent.clone().unwrap_or_default(), t.project.clone());
        self.save_tasks();
        self.record(
            "rule",
            &agent,
            &project,
            &format!("{id} needs the user: {why}"),
        );
    }

    pub(super) fn pull_request_needs_user(&mut self, id: &str, why: &str) {
        self.needs_user(id, PULL, why);
    }

    /// Something moves again, so the user is no longer needed.
    fn checks_again(&mut self, id: &str) {
        let Some(t) = self.task_mut(id).filter(|t| t.state == NEEDS_YOU) else {
            return;
        };
        t.state = CHECKING.into();
        t.question = None;
        t.changed = bus::now();
        self.save_tasks();
    }

    fn pull_request_closed(&mut self, id: &str) {
        let Some(t) = self.task_mut(id) else { return };
        t.state = STOPPED.into();
        t.question = None;
        t.note = Some("Its pull request was closed without a merge.".into());
        t.changed = bus::now();
        self.save_tasks();
    }

    /// Merges the commit that was looked at and asks GitHub whether it is in.
    fn merge(&mut self, id: &str, seen: Seen) {
        let Some((project, number)) = self
            .watched_task(id)
            .and_then(|t| Some((t.project.clone(), t.pull_number()?)))
        else {
            return;
        };
        self.tasks.looking.insert(id.to_string());
        let (tx, id) = (self.tx.clone(), id.to_string());
        self.runtime.spawn_blocking(move || {
            let merged = github::merge(&project, number, &seen);
            let after = github::look(&project, number);
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.tasks.looking.remove(&id);
                match (merged, after) {
                    (_, Ok(now)) if now.merged() => core.look_where_it_lives(&id, now, true),
                    (_, Ok(now)) if now.head != seen.head => {}
                    (Ok(()), _) => core.refused(&id, "it took the merge but did not do it"),
                    (Err(e), _) => core.refused(&id, &e.said),
                }
            })));
        });
    }

    /// GitHub did not merge a clean commit; a few more looks may, then the user has to see to it.
    fn refused(&mut self, id: &str, why: &str) {
        let Some(t) = self.task_mut(id) else { return };
        t.watch.refused = t.watch.refused.saturating_add(1);
        let enough = t.watch.refused >= REFUSED;
        self.save_tasks();
        if enough {
            self.needs_user(id, PULL, &format!("GitHub does not merge it: {why}."));
        }
    }

    /// Finds out whether the merge went live, then ends the task.
    fn look_where_it_lives(&mut self, id: &str, seen: Seen, by_us: bool) {
        let Some(project) = self
            .tasks
            .list
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.project.clone())
        else {
            return;
        };
        self.tasks.looking.insert(id.to_string());
        let (tx, id) = (self.tx.clone(), id.to_string());
        self.runtime.spawn_blocking(move || {
            let live = github::goes_live(&project, &seen.base);
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.tasks.looking.remove(&id);
                core.merged(&id, &seen, by_us, live);
            })));
        });
    }

    fn merged(&mut self, id: &str, seen: &Seen, by_us: bool, live: bool) {
        let Some(t) = self.task_mut(id).filter(|t| t.state != DONE) else {
            return;
        };
        let mut notes = vec![if by_us {
            format!("shellrunner merged it into {}.", seen.base)
        } else {
            format!("It was merged into {} outside shellrunner.", seen.base)
        }];
        if live {
            notes.push(format!(
                "The repository deploys {} by itself, so with the merge it is live.",
                seen.base
            ));
        }
        // A release goes on after its merge, unless the user stopped it meanwhile.
        let publishes = t.release && t.state != STOPPED;
        t.state = if publishes { WORKING } else { DONE }.into();
        t.version_merged |= publishes;
        t.question = None;
        t.changed = bus::now();
        let mut result = t.result.take().unwrap_or_default();
        result.minor = seen.minor();
        result.notes = notes;
        t.result = Some(result);
        t.note_takeover();
        let number = t.pull_number().unwrap_or_default();
        let (agent, project) = (t.agent.clone().unwrap_or_default(), t.project.clone());
        let commit: String = seen.head.chars().take(10).collect();
        let what = if by_us {
            format!(
                "{id} allowed the merge of pull request {number} at {commit} into {}: {} (handed out by {})",
                seen.base, t.title, t.by
            )
        } else {
            format!("{id} is done: pull request {number} was merged outside shellrunner")
        };
        self.save_tasks();
        self.record(if by_us { "user" } else { "rule" }, &agent, &project, &what);
        if publishes {
            self.wake_to_publish(id, &seen.base);
        }
    }

    fn wake_for(&mut self, id: &str, open: &str) {
        let agent = self.watched_task(id).and_then(|t| t.agent.clone());
        let there = agent.filter(|tab| {
            let tab = self.layout.tabs.get(tab);
            tab.is_some_and(|t| t.agent.is_some())
        });
        let Some(tab) = there else {
            return self.needs_user(
                id,
                PULL,
                "Its pull request is not clean, and its agent was closed.",
            );
        };
        let Some(t) = self.task_mut(id) else { return };
        t.state = WORKING.into();
        t.question = None;
        t.reminded = false;
        t.changed = bus::now();
        let project = t.project.clone();
        self.save_tasks();
        self.record(
            "rule",
            &tab,
            &project,
            &format!("{id} was woken, its pull request is not clean"),
        );
        self.tell_agent(&tab, &wake_text(open));
    }

    /// Gives the task to a new agent on the strongest model in the same worktree, with the open
    /// points and not the conversation, and closes the old one.
    fn take_over(&mut self, id: &str, open: &str) {
        let Some(stronger) = kind("hard") else { return };
        let Some(t) = self.task_mut(id) else { return };
        let old = t.agent.take();
        let pull = t.pull_request.clone().unwrap_or_default();
        t.brief = Some(format!(
            "Another agent built this in this folder, on the branch {}, and opened pull request {} \
             ({}). Two reviews in a row found something that blocks the merge, so you take over with \
             fresh eyes: read the diff against the default branch and the threads of the review \
             first. {}",
            t.branch.as_deref().unwrap_or(""),
            pull["number"],
            pull["url"].as_str().unwrap_or(""),
            wake_text(open)
        ));
        t.model = stronger.model.into();
        t.effort = stronger.effort.map(str::to_owned);
        t.took_over = true;
        t.state = WORKING.into();
        t.question = None;
        t.reminded = false;
        t.changed = bus::now();
        let project = t.project.clone();
        self.save_tasks();
        self.record(
            "rule",
            old.as_deref().unwrap_or(""),
            &project,
            &format!("{id} goes to Opus after two reviews in a row with a blocker"),
        );
        if let Some(old) = old.filter(|tab| self.layout.tabs.contains_key(tab)) {
            self.drop_tab(&old);
            self.save();
        }
        self.start_waiting_tasks();
    }

    fn rerun(&mut self, id: &str, run: u64) {
        let Some(project) = self.watched_task(id).map(|t| t.project.clone()) else {
            return;
        };
        self.checks_again(id);
        self.tasks.looking.insert(id.to_string());
        let (tx, id) = (self.tx.clone(), id.to_string());
        self.runtime.spawn_blocking(move || {
            let asked = github::rerun(&project, run);
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.tasks.looking.remove(&id);
                if let Err(trouble) = asked {
                    core.no_answer(&id, trouble);
                }
            })));
        });
    }
}
