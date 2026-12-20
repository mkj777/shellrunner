//! What happens to the agent of a task that is over: its terminal closes, its merged worktree goes,
//! and its conversation stays to be opened again.

use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

use super::approvals::PROMPT;
use super::github;
use super::task_release::normal_path;
use super::{Core, Msg};
use crate::bus;

/// How long a finished task's agent may still be in its turn before it is closed anyway.
const LAST_TURN: f64 = 600.0;

/// The heads of the merged pull requests of `branch`.
fn merged_heads(repo: &str, branch: &str) -> Vec<String> {
    let mut cmd = github::gh();
    cmd.current_dir(repo).args([
        "pr",
        "list",
        "--head",
        branch,
        "--state",
        "merged",
        "--json",
        "headRefOid",
        "--limit",
        "20",
    ]);
    github::output(cmd, Duration::from_secs(30))
        .ok()
        .and_then(|out| serde_json::from_str::<Vec<Value>>(&out).ok())
        .unwrap_or_default()
        .iter()
        .filter_map(|pr| pr["headRefOid"].as_str().map(str::to_owned))
        .collect()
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

    /// Closes the agents of tasks that are done or stopped, once their turn has ended.
    pub(super) fn close_finished_tasks(&mut self) {
        let now = bus::now();
        let over: Vec<(String, String)> = self
            .tasks
            .list
            .iter()
            .filter(|t| t.agent_to_close())
            .filter_map(|t| Some((t.id.clone(), t.agent.clone()?)))
            .collect();
        for (id, tab) in over {
            let Some(task) = self.tasks.list.iter().find(|t| t.id == id).cloned() else {
                continue;
            };
            if self.layout.tabs.contains_key(&tab) {
                let in_turn = self
                    .terms
                    .get(&tab)
                    .is_some_and(|x| x.busy() || x.handover.is_some());
                let asked = self.approvals.list.iter().any(|a| {
                    a.agent == tab
                        && a.kind != PROMPT
                        && matches!(a.state.as_str(), "open" | "approved")
                });
                let stopped_by_user = task.keep_worktree;
                if !stopped_by_user && (asked || in_turn && now - task.changed < LAST_TURN) {
                    continue;
                }
                self.drop_tab(&tab);
                self.save();
            }
            if let Some(t) = self.task_mut(&id) {
                t.closed = true;
            }
            self.save_tasks();
            if !task.keep_worktree {
                self.retire_worktree(&id);
            }
        }
    }

    fn retire_worktree(&mut self, id: &str) {
        let Some(t) = self.tasks.list.iter().find(|t| t.id == id) else {
            return;
        };
        let (Some(path), Some(branch)) = (t.worktree.clone(), t.branch.clone()) else {
            return;
        };
        let (repo, id, tx) = (t.folder.clone(), id.to_string(), self.tx.clone());
        let helping = t.helping.is_some();
        self.runtime.spawn_blocking(move || {
            // The processes of the closed terminal may still sit in the folder.
            std::thread::sleep(Duration::from_secs(1));
            let kept = crate::worktree::retire(&repo, &path, &branch, |branch| match helping {
                true => crate::worktree::pushed_commits(&repo, branch),
                false => merged_heads(&repo, branch),
            });
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                let Err(why) = kept else { return };
                if let Some(t) = core.task_mut(&id) {
                    let stays = format!("Its worktree stays: {why}.");
                    t.note = Some(match t.note.take() {
                        Some(note) => format!("{note} {stays}"),
                        None => stays,
                    });
                    core.save_tasks();
                }
            })));
        });
    }

    /// Opens the conversation of a task in a session of the user's own.
    pub(super) fn open_task(&mut self, client: u64, request: Value) {
        if !self.is_app(client) {
            let e = "Only shellrunner's own window opens the conversation of a task.";
            return self.answer(client, request, Err(e.into()));
        }
        let named = request["params"]["task"].as_str().unwrap_or("");
        let task = match self.find_task(named, "", |_| true) {
            Ok((i, _)) => self.tasks.list[i].clone(),
            Err(e) => return self.answer(client, request, Err(e)),
        };
        if let Some(tab) = task.agent.as_ref().filter(|_| !task.closed) {
            if self.layout.select(tab).is_ok() {
                self.changed();
                return self.answer(client, request, Ok(json!({"tab": tab})));
            }
        }
        let kept = task
            .conversation
            .clone()
            .and_then(|c| Some((c.cwd.clone()?, c)));
        let Some((cwd, conversation)) = kept else {
            let e = "Its conversation was not kept.";
            return self.answer(client, request, Err(e.into()));
        };
        let tx = self.tx.clone();
        self.runtime.spawn_blocking(move || {
            let there = if Path::new(&cwd).is_dir() {
                Ok(())
            } else {
                match (&task.worktree, &task.branch) {
                    (Some(tree), Some(branch)) if normal_path(tree) == normal_path(&cwd) => {
                        crate::worktree::restore(&task.folder, &cwd, branch)
                    }
                    _ => Err("Its folder is gone.".into()),
                }
            };
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                let opened = there.and_then(|()| {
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
                    Ok(json!({"tab": tab}))
                });
                core.answer(client, request, opened);
            })));
        });
    }
}
