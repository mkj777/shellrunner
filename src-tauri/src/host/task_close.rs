//! What happens to the agent of a task that is over: its terminal closes, and its merged worktree goes.

use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

use super::github;
use super::{Core, Msg};
use crate::bus;

/// How long a finished task's agent may still be in its turn before it is closed anyway.
const LAST_TURN: f64 = 600.0;

fn normal_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    let path = path.trim_end_matches('/');
    if cfg!(windows) {
        path.to_lowercase()
    } else {
        path.to_string()
    }
}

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
                let stopped_by_user = task.keep_worktree;
                if !stopped_by_user && in_turn && now - task.changed < LAST_TURN {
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
}
