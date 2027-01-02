//! What the user does with a task that is handed out: answer it, add to it, stop it, follow it.

use serde_json::{json, Value};

use super::rework::{wants_answer, Due, Who};
use super::task_say::{within, Narrow, NOWHERE};
use super::tasks::{names_exactly, text, Task, STOPPED, WORKING};
use super::Core;
use crate::bus;

/// What a follow-up is told about the earlier task: what came of it, not its conversation.
fn came_of(t: &Task) -> String {
    let mut told = format!(
        "\n\nThis follows the earlier task \"{}\" ({}) {}. You do not have its conversation.",
        t.title,
        t.state,
        within(&t.project)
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

/// The tasks `named` means, by id or title: those called exactly so, else those whose one title
/// starts so. Fails if it is the start of several titles.
fn called<'a>(
    list: &'a [Task],
    named: &str,
    project: &str,
) -> Result<Vec<(usize, &'a Task)>, String> {
    let named = named.trim();
    let narrow = Narrow::of(&json!({"task": named, "project": project}));
    let mut found: Vec<(usize, &Task)> = list
        .iter()
        .enumerate()
        .filter(|(_, t)| narrow.fits(&t.id, &t.title, &t.project, &t.state))
        .collect();
    let exact = |t: &Task| t.id.eq_ignore_ascii_case(named) || names_exactly(named, &t.title);
    if found.iter().any(|(_, t)| exact(t)) {
        found.retain(|(_, t)| exact(t));
        return Ok(found);
    }
    let mut titles: Vec<&str> = found.iter().map(|(_, t)| t.title.as_str()).collect();
    titles.sort_by_key(|title| title.to_lowercase());
    titles.dedup_by_key(|title| title.to_lowercase());
    if !named.is_empty() && titles.len() > 1 {
        return Err(format!(
            "\"{named}\" fits several tasks: \"{}\". Say the whole title. Nothing was changed.",
            titles.join("\", \"")
        ));
    }
    Ok(found)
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
        let found = called(&self.tasks.list, named, project)?;
        found
            .iter()
            .rfind(|(_, t)| fits(t))
            .map(|(i, _)| (*i, true))
            .or_else(|| found.last().map(|(i, _)| (*i, false)))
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
        let done = self.who_steers(client, &p).and_then(|_| {
            let args = &p["args"];
            match method {
                "tasks.answer" => self.answer_task(args),
                "tasks.note" => self.add_note(args),
                _ => self.stop_task(args),
            }
        });
        self.answer(client, request, done.map(|said| json!(said)));
    }

    pub(super) fn named(
        &self,
        args: &Value,
        fits: impl Fn(&Task) -> bool,
    ) -> Result<(usize, bool), String> {
        let task = args["task"].as_str().unwrap_or("");
        let project = args["project"].as_str().unwrap_or("");
        let found = self.find_task(task, project, &fits)?;
        let mut projects: Vec<&str> = called(&self.tasks.list, task, project)?
            .into_iter()
            .filter(|(_, t)| fits(t))
            .map(|(_, t)| match t.short_project() {
                "" => NOWHERE,
                project => project,
            })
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

    pub(super) fn has_agent(&self, t: &Task) -> Option<String> {
        let tab = t.agent.as_ref()?;
        self.layout.tabs.get(tab)?.agent.as_ref()?;
        Some(tab.clone())
    }

    pub(super) fn answer_task(&mut self, args: &Value) -> Result<String, String> {
        let (i, waits) = self.named(args, wants_answer)?;
        let t = &self.tasks.list[i];
        let title = t.title.clone();
        if !waits {
            return Err(format!(
                "\"{title}\" does not wait for an answer any more. Nothing was changed."
            ));
        }
        let question = t.question.clone().unwrap_or_default();
        if question.kind == super::starts::START {
            return Err(format!(
                "\"{title}\" has not begun, and only the user can answer that in its terminal: {} \
                 Nothing was changed.",
                question.text
            ));
        }
        let answer = text(&args["answer"], 4_000);
        if answer.is_empty() {
            return Err("Say the user's answer in answer.".into());
        }
        let short = t.short_project().to_string();
        let id = t.id.clone();
        let fresh = match self.take_answer(&id, answer)? {
            Who::Fresh => {
                " A new agent does that, as the one that asked is gone or paused for over an hour."
            }
            _ => "",
        };
        Ok(format!(
            "\"{title}\" in {short} has your answer and goes on.{fresh}"
        ))
    }

    pub(super) fn add_note(&mut self, args: &Value) -> Result<String, String> {
        let (i, works) = self.named(args, |t| t.state == WORKING || t.waits_for_merge())?;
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
        if t.waits_for_merge() || t.rework.is_some() {
            return self.change_task(i, note);
        }
        let added = format!("The user adds to your task: {note}");
        let tab = t.agent.clone().filter(|a| self.layout.tabs.contains_key(a));
        match &tab {
            Some(tab) => self.tell_agent(tab, &added),
            None => self.tasks.list[i].additions.push(added),
        }
        self.save_tasks();
        Ok(format!(
            "The agent of \"{title}\" reads it at its next step."
        ))
    }

    /// A change to work that is handed in, or that already waits for its agent.
    fn change_task(&mut self, i: usize, note: String) -> Result<String, String> {
        let t = &self.tasks.list[i];
        let (id, title) = (t.id.clone(), t.title.clone());
        let who = self.who_goes_on(t, bus::now());
        if who == Who::Nobody {
            return Err(format!(
                "\"{title}\" has no agent any more. Hand out a follow-up with start_task and follows \
                 instead. Nothing was changed."
            ));
        }
        let after =
            "If a check, review or fixer runs on that pull request and it is no draft, it waits \
                     for them.";
        self.rework(&id, Due::note(note));
        Ok(match who {
            Who::Fresh => format!(
                "A new agent goes on with \"{title}\" on the same pull request, as the earlier one \
                 is gone or paused for over an hour. {after}"
            ),
            _ => format!("The agent of \"{title}\" reads it at its next step. {after}"),
        })
    }

    fn stop_task(&mut self, args: &Value) -> Result<String, String> {
        let (i, open) = self.named(args, Task::open)?;
        let t = &mut self.tasks.list[i];
        let title = t.title.clone();
        if !open {
            return Err(format!("\"{title}\" is over already. Nothing was changed."));
        }
        t.state = STOPPED.into();
        t.question = None;
        t.rework = None;
        t.keep_worktree = true;
        t.note = Some("The user stopped it.".into());
        t.changed = bus::now();
        let short = t.short_project().to_string();
        self.save_tasks();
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
    fn an_exact_title_wins_and_a_start_of_several_titles_is_refused() {
        let list = [
            "Sort the mail",
            "Sort the mail by date",
            "Sort the mail by size",
        ]
        .map(|title| Task {
            title: title.into(),
            ..Task::default()
        });
        let found = |named: &str| {
            called(&list, named, "").map(|f| f.iter().map(|(i, _)| *i).collect::<Vec<_>>())
        };
        assert_eq!(found("sort the mail"), Ok(vec![0]));
        assert_eq!(found("Sort the mail by d…"), Ok(vec![1]));
        let refused = found("Sort the mail by…").unwrap_err();
        assert!(
            refused.contains("by date") && refused.contains("by size"),
            "{refused}"
        );
    }
}
