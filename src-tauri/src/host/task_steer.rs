//! What the user does with a task that is handed out: answer it, add to it, stop it, follow it.

use serde_json::{json, Value};

use super::approvals::text;
use super::task_say::Narrow;
use super::tasks::{Task, CHECKING, NEEDS_YOU, STOPPED, WORKING};
use super::Core;
use crate::bus;

const USER_ONLY: &str = "Only the user does this: from the Claude desktop app, or in a turn they \
    typed in a session they opened. Nothing was changed.";

/// Whether an answer says to merge and nothing else.
fn allows_merge(answer: &str) -> bool {
    let said = answer.trim().trim_end_matches(['.', '!']).to_lowercase();
    ["merge", "merge it", "yes", "yes, merge", "yes, merge it"].contains(&said.as_str())
}

/// What a follow-up is told about the earlier task: what came of it, not its conversation.
fn came_of(t: &Task) -> String {
    let mut told = format!(
        "\n\nThis follows the earlier task \"{}\" ({}) in {}. You do not have its conversation.",
        t.title, t.state, t.project
    );
    match &t.result {
        Some(r) => told.push_str(&format!(
            "\nIts result: {}\nWhat was decided there: {}\nHow it was checked: {}",
            r.summary, r.decided, r.verified
        )),
        None => told.push_str(&format!("\nIt has no result yet. Its task was: {}", t.text)),
    }
    if let Some(url) = t.pull_request.as_ref().and_then(|pr| pr["url"].as_str()) {
        told.push_str(&format!("\nIts pull request: {url}"));
    }
    if let Some(branch) = &t.branch {
        told.push_str(&format!("\nIts branch: {branch}"));
    }
    told
}

impl Core {
    /// The newest task called `named`, by id or title, that fits; else the newest of that name.
    pub(super) fn find_task(
        &self,
        named: &str,
        project: &str,
        fits: impl Fn(&Task) -> bool,
    ) -> Result<(usize, bool), String> {
        let named = named.trim();
        let narrow = Narrow::of(&json!({"task": named, "project": project}));
        let matches = |t: &Task| narrow.fits(&t.id, &t.title, &t.project, &t.state);
        let list = &self.tasks.list;
        list.iter()
            .rposition(|t| matches(t) && fits(t))
            .map(|i| (i, true))
            .or_else(|| list.iter().rposition(matches).map(|i| (i, false)))
            .filter(|_| !named.is_empty())
            .ok_or_else(|| {
                format!("There is no task called \"{named}\". Read the list with tasks.")
            })
    }

    /// The title of the task a new one follows, and what its agent is told about it.
    pub(super) fn followed(&self, named: &str) -> Result<(String, String), String> {
        let (i, _) = self.find_task(named, "", |_| true)?;
        let t = &self.tasks.list[i];
        Ok((t.title.clone(), came_of(t)))
    }

    pub(super) fn steer_task(&mut self, client: u64, request: Value) {
        let p = request["params"].clone();
        let method = request["method"].as_str().unwrap_or("");
        let tool = match method {
            "tasks.answer" => "answer_task",
            "tasks.note" => "add_note",
            _ => "stop_task",
        };
        // The window names no terminal, an agent's helper always does.
        let asked = match p["pane"].is_null() && self.is_app(client) {
            true => Ok(super::tasks::Asker {
                from: "window".into(),
                by: "user in the shellrunner window".into(),
                user: true,
            }),
            false => self.who_asks(client, &p, tool),
        };
        let done = asked.and_then(|asker| {
            if !asker.user {
                return Err(USER_ONLY.into());
            }
            let args = &p["args"];
            match tool {
                "answer_task" => self.answer_task(args, &asker.by),
                "add_note" => self.add_note(args, &asker.by),
                _ => self.stop_task(args, &asker.by),
            }
        });
        self.answer(client, request, done.map(|said| json!(said)));
    }

    fn named(&self, args: &Value, fits: impl Fn(&Task) -> bool) -> Result<(usize, bool), String> {
        let task = args["task"].as_str().unwrap_or("");
        let project = args["project"].as_str().unwrap_or("");
        let found = self.find_task(task, project, &fits)?;
        let mut projects: Vec<&str> = self
            .tasks
            .list
            .iter()
            .filter(|t| fits(t) && t.title.eq_ignore_ascii_case(task.trim()))
            .map(Task::short_project)
            .collect();
        projects.sort_unstable();
        projects.dedup();
        if project.is_empty() && projects.len() > 1 {
            return Err(format!(
                "Tasks called \"{task}\" are in {}. Say which in project. Nothing was changed.",
                projects.join(" and ")
            ));
        }
        Ok(found)
    }

    fn has_agent(&self, t: &Task) -> Option<String> {
        let tab = t.agent.as_ref()?;
        self.layout.tabs.get(tab)?.agent.as_ref()?;
        Some(tab.clone())
    }

    fn answer_task(&mut self, args: &Value, by: &str) -> Result<String, String> {
        let (i, waits) = self.named(args, |t| t.state == NEEDS_YOU)?;
        let t = &self.tasks.list[i];
        let title = t.title.clone();
        if !waits {
            return Err(format!(
                "\"{title}\" does not wait for an answer any more. Nothing was changed."
            ));
        }
        let question = t.question.clone().unwrap_or_default();
        if question.kind == "approval" {
            return Err(format!(
                "\"{title}\" waits for an approval, not for an answer: read it with approvals and \
                 pass the user's yes or no on. Nothing was changed."
            ));
        }
        let answer = text(&args["answer"], 4_000);
        if answer.is_empty() {
            return Err("Say the user's answer in answer.".into());
        }
        if question.kind == "gh" {
            return Err(format!(
                "\"{title}\" waits for the GitHub CLI, not for an answer: shellrunner looks again \
                 by itself. Nothing was changed."
            ));
        }
        if question.kind == "pull request" && allows_merge(&answer) {
            return Ok(self.allow_merge(i, by));
        }
        let Some(tab) = self.has_agent(t) else {
            return Err(format!(
                "The agent of \"{title}\" has ended. Hand out a follow-up with follows instead."
            ));
        };
        let (id, project, short) = (
            t.id.clone(),
            t.project.clone(),
            t.short_project().to_string(),
        );
        let t = &mut self.tasks.list[i];
        t.state = WORKING.into();
        t.question = None;
        t.reminded = false;
        t.changed = bus::now();
        self.save_tasks();
        self.tell_agent(
            &tab,
            &format!(
                "The user answers your question \"{}\": {answer}\nGo on with your task.",
                question.text
            ),
        );
        self.record("user", &tab, &project, &format!("{id} answered by {by}"));
        Ok(format!(
            "\"{title}\" in {short} has your answer and goes on."
        ))
    }

    /// The user's yes to a task they had not ordered themselves: shellrunner merges it once clean.
    fn allow_merge(&mut self, i: usize, by: &str) -> String {
        let t = &mut self.tasks.list[i];
        t.yes = true;
        t.merge_only = true;
        let after = if t.release {
            " Tag and publishing still wait for your own yes."
        } else {
            ""
        };
        t.state = CHECKING.into();
        t.question = None;
        t.changed = bus::now();
        let (id, project, short) = (
            t.id.clone(),
            t.project.clone(),
            t.short_project().to_string(),
        );
        let (title, tab) = (t.title.clone(), t.agent.clone().unwrap_or_default());
        self.tasks.looked.remove(&id);
        self.save_tasks();
        self.record(
            "user",
            &tab,
            &project,
            &format!("{id} may be merged, said by {by}"),
        );
        format!(
            "\"{title}\" in {short} is merged as soon as its checks and review are clean.{after}"
        )
    }

    fn add_note(&mut self, args: &Value, by: &str) -> Result<String, String> {
        let (i, works) = self.named(args, |t| t.state == WORKING)?;
        let t = &self.tasks.list[i];
        let title = t.title.clone();
        if !works {
            return Err(format!(
                "\"{title}\" is not being worked on any more. Hand out a follow-up with start_task \
                 and follows instead. Nothing was changed."
            ));
        }
        let note = text(&args["note"], 4_000);
        if note.is_empty() {
            return Err("Say in note what to add.".into());
        }
        let added = format!("The user adds to your task: {note}");
        let tab = t.agent.clone().filter(|a| self.layout.tabs.contains_key(a));
        let (id, project) = (t.id.clone(), t.project.clone());
        match &tab {
            Some(tab) => self.tell_agent(tab, &added),
            None => self.tasks.list[i].additions.push(added),
        }
        self.save_tasks();
        self.record(
            "user",
            tab.as_deref().unwrap_or(""),
            &project,
            &format!("{id} added to by {by}"),
        );
        Ok(format!(
            "The agent of \"{title}\" reads it at its next step."
        ))
    }

    fn stop_task(&mut self, args: &Value, by: &str) -> Result<String, String> {
        let (i, open) = self.named(args, Task::open)?;
        let t = &mut self.tasks.list[i];
        let title = t.title.clone();
        if !open {
            return Err(format!("\"{title}\" is over already. Nothing was changed."));
        }
        t.state = STOPPED.into();
        t.question = None;
        t.keep_worktree = true;
        t.note = Some("The user stopped it.".into());
        t.changed = bus::now();
        let (id, project, short) = (
            t.id.clone(),
            t.project.clone(),
            t.short_project().to_string(),
        );
        let tab = t.agent.clone().unwrap_or_default();
        self.save_tasks();
        self.record("user", &tab, &project, &format!("{id} stopped by {by}"));
        self.close_finished_tasks();
        Ok(format!(
            "\"{title}\" in {short} is stopped. Its branch and files stay."
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bare_yes_says_to_merge() {
        for said in ["merge", "Merge it.", "yes", "Yes, merge it!"] {
            assert!(allows_merge(said), "{said}");
        }
        for said in [
            "no",
            "do not merge",
            "yes, but rename it first",
            "merge later",
        ] {
            assert!(!allows_merge(said), "{said}");
        }
    }
}
