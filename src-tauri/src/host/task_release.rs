//! Releases: tasks the user orders separately, which may merge, tag and publish their repository.

use serde_json::{json, Value};
use std::process::Command;
use std::time::Duration;

use super::approvals::text;
use super::github::{self, open_pull_request};
use super::tasks::{Outcome, Task, NEEDS_YOU, STOPPED, WORKING};
use super::{Core, Msg};
use crate::agent_cli::git;
use crate::bus;
use crate::levels;

/// A path as two sources may write it.
pub(super) fn normal_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    let path = path.trim_end_matches('/');
    if cfg!(windows) {
        path.to_lowercase()
    } else {
        path.to_string()
    }
}

/// Whether every remote of the folder, and what `gh` picks, is the repository `project` on GitHub.
fn only_remote(folder: &str, project: &str) -> bool {
    let fits =
        |url: &str| crate::repo::of_url(url).is_some_and(|repo| repo.eq_ignore_ascii_case(project));
    let Some(names) = git(folder, &["remote"]) else {
        return false;
    };
    let urls = |name: &str, push: &[&str]| {
        let args = [&["remote", "get-url", "--all"], push, &[name]].concat();
        git(folder, &args).is_some_and(|urls| urls.lines().all(fits))
    };
    let resolved = git(folder, &["config", "--get-regexp", r"\.gh-resolved$"]).unwrap_or_default();
    let pushes = git(
        folder,
        &["config", "--get-regexp", r"^remote\.origin\.(push|mirror)$"],
    );
    names.lines().any(|n| n == "origin")
        && names.lines().all(|n| urls(n, &[]) && urls(n, &["--push"]))
        && resolved.lines().all(|l| {
            l.split_whitespace()
                .nth(1)
                .is_some_and(|v| v == "base" || v.eq_ignore_ascii_case(project))
        })
        && pushes.is_none_or(|p| p.is_empty())
}

fn gh(folder: &str, args: &[&str]) -> Result<Value, String> {
    let mut cmd: Command = github::gh();
    cmd.current_dir(folder).args(args);
    let out = github::output(cmd, Duration::from_secs(30)).map_err(|e| e.said)?;
    serde_json::from_str(&out).map_err(|_| "gh gave no list".to_string())
}

/// How far a release is.
enum Release {
    /// The version pull request waits for its merge.
    Waits(Value),
    /// Nothing of it waits; its merged pull request.
    Out(Option<Value>),
}

fn released(project: &str, folder: &str, branch: Option<&str>) -> Result<Release, String> {
    let on_github = crate::repo::project(std::path::Path::new(folder)).and_then(|(_, repo)| repo);
    if on_github.is_none() {
        return Ok(Release::Out(None));
    }
    let current = git(folder, &["symbolic-ref", "--short", "-q", "HEAD"]);
    let mut branches: Vec<&str> = current.iter().map(String::as_str).chain(branch).collect();
    branches.dedup();
    let merged = |branch: &str| {
        let args = [
            "pr",
            "list",
            "--head",
            branch,
            "--state",
            "merged",
            "--json",
            "number,url",
            "--limit",
            "1",
            "--repo",
            project,
        ];
        gh(folder, &args).map(|list| list.get(0).cloned())
    };
    for branch in &branches {
        if let Some(pr) = open_pull_request(project, folder, branch).map_err(|e| e.said)? {
            return Ok(Release::Waits(pr));
        }
    }
    let latest = gh(
        folder,
        &[
            "release",
            "list",
            "--limit",
            "1",
            "--json",
            "tagName,isDraft",
            "--repo",
            project,
        ],
    )?;
    if latest[0]["isDraft"] == true {
        return Err(format!(
            "The release {} is still a draft",
            latest[0]["tagName"].as_str().unwrap_or("")
        ));
    }
    for branch in &branches {
        if let Some(pr) = merged(branch)? {
            return Ok(Release::Out(Some(pr)));
        }
    }
    Ok(Release::Out(None))
}

impl Core {
    pub(super) fn no_other_release(&self, project: &str) -> Result<(), String> {
        let running = self
            .tasks
            .list
            .iter()
            .find(|t| t.release && t.open() && t.project.eq_ignore_ascii_case(project));
        match running {
            Some(t) => Err(format!(
                "A release of {} is running already: \"{}\". Only one runs at a time.",
                t.short_project(),
                t.title
            )),
            None => Ok(()),
        }
    }

    /// Before a release is handed out the chat says to the user what is new: this answers that.
    pub(super) fn tell_release_news(&mut self, client: u64, request: Value) {
        let p = &request["params"];
        let claimed = p["pane"].as_str().unwrap_or("");
        let known = self.is_desktop(client, claimed)
            || self.caller(client, claimed).is_some()
            || self.is_app(client);
        let found = match known {
            false => Err("shellrunner could not tell who asks.".to_string()),
            true => self
                .find_project(p["args"]["project"].as_str().unwrap_or(""))
                .and_then(|(folder, project)| {
                    self.no_other_release(&project)?;
                    Ok((folder, project))
                }),
        };
        let (folder, project) = match found {
            Ok(found) => found,
            Err(e) => return self.answer(client, request, Err(e)),
        };
        let tx = self.tx.clone();
        self.runtime.spawn_blocking(move || {
            let new = crate::worktree::news(&folder);
            let name = project.rsplit('/').next().unwrap_or(&project).to_string();
            let since = match &new.since {
                Some(tag) => format!("since {tag}"),
                None => "and there is no release tag yet; the newest changes are".into(),
            };
            let what = match new.subjects.is_empty() {
                true => "nothing".to_string(),
                false => text(&json!(new.subjects.join("; ")), 2_000),
            };
            let said = format!(
                "Nothing was handed out yet. Tell the user that this releases {name} and what is \
                 new {since}: {what}. Once they confirm, call start_task again with the same \
                 arguments and in news what you told them."
            );
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.answer(client, request, Ok(json!(said)));
            })));
        });
    }

    /// A release task that carries the user's yes may, once its version pull request is in, push
    /// one version tag and publish its release without another yes; only those exact lines, in its
    /// own worktree.
    pub(super) fn release_allows(&mut self, tab: &str, command: &str, cwd: &str) -> Option<Value> {
        let tag = levels::release_step(command)?;
        let task = self.task_of(tab)?;
        let due = task.may_publish()
            && task.version_merged
            && task.version.as_deref().is_none_or(|v| v == tag);
        if !due || !matches!(task.state.as_str(), WORKING | NEEDS_YOU) {
            return None;
        }
        let grant = self.layout.tabs.get(tab)?.grant.as_ref()?;
        if grant.level < levels::BUILD || grant.project != task.project {
            return None;
        }
        let (cwd_at, own) = (normal_path(cwd), normal_path(task.worktree.as_deref()?));
        let inside = cwd_at == own || cwd_at.starts_with(&format!("{own}/"));
        if !inside || cwd_at.contains("/..") || !only_remote(cwd, &task.project) {
            return None;
        }
        let (id, project) = (task.id.clone(), task.project.clone());
        self.task_mut(&id)?.version = Some(tag.to_string());
        self.save_tasks();
        self.record(
            "user",
            tab,
            &project,
            &format!("{id}, the release the user ordered, allowed: {command}"),
        );
        Some(json!({"decision": "allow", "reason": format!(
            "This is a step of the release the user ordered as task {id}."
        )}))
    }

    /// A release hands in twice: its version pull request, which shellrunner merges, and then,
    /// once nothing of it waits, what is live.
    pub(super) fn finish_release(
        &mut self,
        client: u64,
        request: Value,
        task: Task,
        outcome: Outcome,
    ) {
        let folder = task.worktree.clone().unwrap_or_default();
        let tx = self.tx.clone();
        self.runtime.spawn_blocking(move || {
            let seen = released(&task.project, &folder, task.branch.as_deref());
            let commit = git(&folder, &["rev-parse", "HEAD"]);
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                let done = match seen {
                    Err(e) => Err(format!("{e}. Nothing was handed in.")),
                    Ok(Release::Waits(pr)) => core.hand_in(&task.id, outcome, Some(pr), commit),
                    Ok(Release::Out(_)) if outcome.verified.is_empty() => {
                        Err("Say in verified where you saw the new version live.".into())
                    }
                    Ok(Release::Out(merged)) => core.hand_in_release(&task, outcome, merged),
                };
                core.answer(client, request, done);
            })));
        });
    }

    fn hand_in_release(
        &mut self,
        task: &Task,
        outcome: Outcome,
        merged: Option<Value>,
    ) -> Result<Value, String> {
        let done = self.hand_in(&task.id, outcome, None, None)?;
        if let Some(t) = self.task_mut(&task.id) {
            t.pull_request = merged.or_else(|| task.pull_request.clone());
            // What was noted at the merge of the version pull request stays in the result.
            if let (Some(result), Some(before)) = (t.result.as_mut(), task.result.as_ref()) {
                result.minor = before.minor.clone();
                result.notes = before.notes.clone();
            }
            self.save_tasks();
        }
        Ok(done)
    }

    /// The version pull request of a release is in: its agent goes on to tag and publish.
    pub(super) fn wake_to_publish(&mut self, id: &str, base: &str) {
        let agent = self.task_mut(id).and_then(|t| t.agent.clone());
        let there = agent.filter(|tab| {
            let tab = self.layout.tabs.get(tab);
            tab.is_some_and(|t| t.agent.is_some())
        });
        let Some(t) = self.task_mut(id) else { return };
        t.question = None;
        t.reminded = false;
        t.changed = bus::now();
        match &there {
            Some(_) => t.state = WORKING.into(),
            None => {
                t.state = STOPPED.into();
                t.note = Some(
                    "Its version pull request is merged, but its agent was closed before publishing."
                        .into(),
                );
            }
        }
        self.save_tasks();
        if let Some(tab) = there {
            self.tell_agent(
                &tab,
                &format!(
                    "shellrunner merged your version pull request into {base}. Go on with your \
                     task: tag the merged commit and publish. Call finish_task again once the new \
                     version is seen live."
                ),
            );
        }
    }
}
