//! What happens to the agent of a task that is over: its terminal closes, its worktree goes if
//! nothing is lost, and its conversation stays to be opened again.

use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

use super::github;
use super::pull_requests::SELDOM;
use super::{Core, Msg};
use crate::bus;
use crate::worktree::Stays;

/// How often a worktree that something is in the way of is tried again, two minutes apart.
pub(super) const TIDY_TRIES: u32 = 30;

fn normal_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    let path = path.trim_end_matches('/');
    if cfg!(windows) {
        path.to_lowercase()
    } else {
        path.to_string()
    }
}

/// Whether `path` is `folder` or in it.
pub(super) fn is_in(path: &str, folder: &str) -> bool {
    normal_path(path)
        .strip_prefix(&normal_path(folder))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

impl Core {
    /// Keeps what it takes to resume the agent of a task once its terminal is gone.
    pub(super) fn keep_conversation(&mut self, tab: &str) {
        let Some(t) = self.layout.tabs.get(tab) else {
            return;
        };
        let Some(agent) = t.agent.clone().filter(|a| a.session.is_some()) else {
            return;
        };
        let account = t.account.clone();
        let mut changed = false;
        for task in &mut self.tasks.list {
            if task.agent.as_deref() == Some(tab) && task.conversation.as_ref() != Some(&agent) {
                task.conversation = Some(agent.clone());
                task.account = account.clone();
                changed = true;
            }
        }
        if changed {
            self.save_tasks();
        }
    }

    /// Closes the agents of tasks that are done or stopped once they rest, unless the user pinned
    /// them, and lets those sleep whose pull request is open.
    pub(super) fn close_finished_tasks(&mut self) {
        let mut over = Vec::new();
        let mut handed_in = Vec::new();
        for t in &self.tasks.list {
            let Some(tab) = &t.agent else { continue };
            if t.agent_to_close() {
                over.push((t.id.clone(), tab.clone(), t.keep_worktree));
            } else if t.waits_for_merge() && self.terms.contains_key(tab) {
                handed_in.push(tab.clone());
            }
        }
        for tab in handed_in {
            if self.is_resting(&tab)
                && self.may_close(&tab)
                && self.rested(&tab, crate::paths::rested_secs())
                && !self.looked_at(&tab)
                && self.can_come_back(&tab)
            {
                self.put_to_sleep_now(&tab);
            }
        }
        for (id, tab, stopped_by_user) in over {
            if !stopped_by_user && (self.is_pinned(&tab) || !self.may_close(&tab)) {
                continue;
            }
            if self.layout.tabs.contains_key(&tab) {
                self.drop_tab(&tab);
                self.save();
            }
            if let Some(t) = self.task_mut(&id) {
                t.close();
            }
            self.save_tasks();
        }
    }

    /// Removes the worktrees of closed agents, unless a terminal is in them.
    pub(super) fn tidy_worktrees(&mut self, now: f64) {
        let due: Vec<String> = self
            .tasks
            .list
            .iter()
            .filter(|t| t.tidy > 0)
            .filter(|t| self.tasks.tidy_at.get(&t.id).is_none_or(|at| now >= *at))
            .filter(|t| !t.worktree.as_ref().is_some_and(|w| self.others_in(w, "")))
            .map(|t| t.id.clone())
            .collect();
        for id in due {
            self.tasks.tidy_at.insert(id.clone(), f64::INFINITY);
            self.retire_worktree(&id);
        }
    }

    fn retire_worktree(&mut self, id: &str) {
        let Some(t) = self.tasks.list.iter().find(|t| t.id == id) else {
            return;
        };
        let (Some(path), Some(branch)) = (t.worktree.clone(), t.branch.clone()) else {
            return;
        };
        let (project, repo) = (t.project.clone(), t.folder.clone());
        let (id, tx) = (id.to_string(), self.tx.clone());
        let helping = t.helping.is_some();
        self.runtime.spawn_blocking(move || {
            // The processes of the closed terminal may still sit in the folder.
            std::thread::sleep(Duration::from_secs(1));
            let kept = crate::worktree::retire(&path, &branch, |branch| match helping {
                true => Some(crate::worktree::pushed_commits(&repo, branch)),
                false => github::kept_heads(&project, &repo, branch),
            });
            let _ = tx.send(Msg::Run(Box::new(move |core| core.retired(&id, kept))));
        });
    }

    fn retired(&mut self, id: &str, kept: Result<(), Stays>) {
        let again = bus::now() + crate::paths::pull_request_secs() * SELDOM;
        self.tasks.tidy_at.insert(id.to_string(), again);
        let Some(t) = self.task_mut(id) else { return };
        let why = match kept {
            Ok(()) => None,
            Err(Stays::ForNow(_)) if t.tidy > 1 => {
                t.tidy -= 1;
                return self.save_tasks();
            }
            Err(Stays::ForNow(why) | Stays::Needed(why)) => Some(why),
        };
        t.tidy = 0;
        if let Some(why) = why {
            let stays = format!("Its worktree stays: {why}.");
            t.note = Some(match t.note.take() {
                Some(note) => format!("{note} {stays}"),
                None => stays,
            });
        }
        self.tasks.tidy_at.remove(id);
        self.save_tasks();
    }

    /// Opens the conversation of a task again, as a workspace of the user's own.
    pub(super) fn open_task(&mut self, client: u64, request: Value) {
        let p = request["params"].clone();
        let found = self
            .who_steers(client, &p)
            .and_then(|_| self.named(&p["args"], |t| t.conversation.is_some()));
        let task = match found {
            Ok((i, _)) => self.tasks.list[i].clone(),
            Err(e) => return self.answer(client, request, Err(e)),
        };
        let title = task.title.clone();
        let session = task.conversation.as_ref().and_then(|c| c.session.as_ref());
        let runs =
            |t: &crate::model::Tab| t.agent.as_ref().and_then(|a| a.session.as_ref()) == session;
        if session.is_some() && self.layout.tabs.values().any(runs) {
            let said = format!("\"{title}\" is open in the sidebar of shellrunner already.");
            return self.answer(client, request, Ok(json!(said)));
        }
        let kept = task
            .conversation
            .clone()
            .and_then(|c| Some((c.cwd.clone()?, c)));
        let Some((cwd, conversation)) = kept else {
            let e = "Its conversation was not kept, so it cannot be opened again.";
            return self.answer(client, request, Err(e.into()));
        };
        let tx = self.tx.clone();
        self.runtime.spawn_blocking(move || {
            // The session belongs to its worktree, wherever the agent went from there.
            let tree = task.worktree.as_deref().zip(task.branch.as_deref());
            let made = tree.map_or(Ok(()), |(tree, branch)| {
                crate::worktree::restore(&task.folder, tree, branch)
            });
            let there = [Some(cwd.as_str()), tree.map(|(tree, _)| tree)]
                .into_iter()
                .flatten()
                .find(|dir| Path::new(dir).is_dir())
                .map(str::to_owned)
                .ok_or_else(|| made.err().unwrap_or("Its folder is gone.".into()));
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                let opened = there.and_then(|cwd| {
                    let mut params = json!({"cwd": cwd, "name": task.title});
                    if !task.account.is_empty() {
                        params["account"] = json!(task.account);
                    }
                    let made = core.create_workspace(&params)?;
                    let tab = made["tab"].as_str().unwrap_or("").to_string();
                    if let Some(t) = core.layout.tabs.get_mut(&tab) {
                        t.agent = Some(conversation);
                    }
                    if let Some(term) = core.terms.get_mut(&tab) {
                        term.resume = true;
                    }
                    core.changed();
                    Ok(json!(format!(
                        "The conversation of \"{title}\" is open again, in the sidebar of shellrunner."
                    )))
                });
                core.answer(client, request, opened);
            })));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_in_itself_and_in_those_above_it_only() {
        assert!(is_in(r"/w/app.worktrees/x/", "/w/app.worktrees/x"));
        assert!(is_in("/w/app.worktrees/x/src", "/w/app.worktrees/x"));
        assert!(!is_in("/w/app.worktrees/x-2", "/w/app.worktrees/x"));
        assert!(!is_in("/w/app.worktrees", "/w/app.worktrees/x"));
        assert!(!is_in("", "/w"));
    }
}
