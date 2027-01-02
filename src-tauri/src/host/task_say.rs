//! "What happened?": the task list of this and the group's computers, in sentences to read aloud.

use serde_json::{json, Value};
use std::time::Duration;

use super::tasks::{names, short_title, Task, CHECKING, DONE, NEEDS_YOU, STOPPED, TITLE, WORKING};
use super::{Core, Msg};
use crate::bus;

/// The longest overview, so that it stays below 1,500 tokens.
const BUDGET: usize = 4_500;
/// The longest title said in a sentence about several tasks.
const SAID: usize = 60;
/// Finished tasks of other computers remembered as heard.
const HEARD: usize = 500;

/// What a question about the list is narrowed to.
#[derive(Default)]
pub(super) struct Narrow {
    project: Option<String>,
    state: Option<String>,
    task: Option<String>,
}

impl Narrow {
    pub(super) fn of(p: &Value) -> Narrow {
        let given = |key: &str| {
            let v = p[key].as_str().map(str::trim).filter(|v| !v.is_empty());
            v.map(str::to_lowercase)
        };
        Narrow {
            project: given("project"),
            state: given("state"),
            task: given("task"),
        }
    }

    fn any(&self) -> bool {
        self.project.is_some() || self.state.is_some() || self.task.is_some()
    }

    pub(super) fn fits(&self, id: &str, title: &str, project: &str, state: &str) -> bool {
        let project = project.to_lowercase();
        let short = project.rsplit('/').next().unwrap_or("");
        self.project
            .as_ref()
            .is_none_or(|p| *p == project || p == short || project.is_empty() && p == NOWHERE)
            && self.state.as_ref().is_none_or(|s| s == state)
            && self
                .task
                .as_ref()
                .is_none_or(|t| *t == id.to_lowercase() || names(t, title))
    }
}

/// One task as the sentences need it, without ids or folders but its own key.
pub(super) fn brief(t: &Task, account: Option<String>, now: f64) -> Value {
    json!({"key": t.id, "title": t.title, "project": t.short_project(), "state": t.state,
        "model": super::providers::worker(&t.provider, &t.model), "account": account,
        "question": t.question, "result": t.result,
        "link": t.pull_request.as_ref().and_then(|pr| pr["url"].as_str()), "note": t.note,
        "repository": t.project, "issues": t.issues, "waits": t.waits_for_merge(),
        "branch": t.branch, "autopilot": t.autopilot, "unread": t.unread, "effort": t.effort,
        "follows": t.follows, "started": t.agent.is_some(), "changed": t.changed, "main": t.main,
        "minutes": ((now - t.at) / 60.0).max(0.0) as u64, "heard": t.told})
}

/// A text on one line, cut at a sentence or word near `max`.
fn clip(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let cut: String = line.chars().take(max).collect();
    let at = cut
        .rfind(". ")
        .map(|i| i + 1)
        .filter(|i| *i > cut.len() / 2)
        .or_else(|| cut.rfind(' '))
        .unwrap_or(cut.len());
    format!("{}…", &cut[..at])
}

fn ended(text: String) -> String {
    if text.is_empty() || text.ends_with(['.', '!', '?', '…']) {
        text
    } else {
        format!("{text}.")
    }
}

/// What the project of a task that belongs to none is called where one has to be named.
pub(super) const NOWHERE: &str = "no project";

/// Where a task works, for a sentence.
pub(super) fn within(project: &str) -> String {
    match project {
        "" => "outside of your projects".into(),
        project => format!("in {project}"),
    }
}

fn place(t: &Value, longest: usize) -> String {
    let word = |key: &str| t[key].as_str().unwrap_or("");
    let computer = match t["computer"].as_str() {
        Some(c) => format!(" on {c}"),
        None => String::new(),
    };
    format!(
        "\"{}\" {}{computer}",
        short_title(word("title"), longest),
        within(&clip(word("project"), 40))
    )
}

fn asked(t: &Value, max: usize) -> String {
    let q = &t["question"];
    let said = ended(clip(q["text"].as_str().unwrap_or(""), max));
    let options: Vec<String> = q["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|o| o.as_str().map(|o| clip(o, 40)))
        .collect();
    match (q["kind"].as_str(), options.as_slice()) {
        (_, []) => said,
        (_, [one]) => format!("{said} The option is {one}."),
        (_, [first @ .., last]) => {
            format!("{said} The options are {} or {last}.", first.join(", "))
        }
    }
}

fn model(t: &Value) -> String {
    let mut c = t["model"].as_str().unwrap_or("").chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// The account it runs on; computers with an older version name none.
fn on(t: &Value) -> String {
    let account = t["account"].as_str();
    account.map_or(String::new(), |name| {
        format!("{}{name}", super::tasks::ON_ACCOUNT)
    })
}

fn runs(t: &Value) -> String {
    match on(t) {
        none if none.is_empty() => none,
        on => format!(" It runs{on}."),
    }
}

/// One task in one or two sentences.
fn line(t: &Value, longest: usize) -> String {
    let what = place(t, longest);
    let note = ended(clip(t["note"].as_str().unwrap_or(""), 110));
    let said = match t["state"].as_str().unwrap_or("") {
        NEEDS_YOU => format!("{what} needs you: {}{}", asked(t, 160), runs(t)),
        DONE => {
            let summary = t["result"]["summary"].as_str().unwrap_or("");
            format!("{what} is done. {} {note}", ended(clip(summary, 220)))
        }
        STOPPED => format!("{what} was stopped. {note}"),
        CHECKING => format!("{what} waits for its checks and review."),
        _ if t["started"] != true => format!("{what} is starting{}.", on(t)),
        _ => format!(
            "{what} is being worked on by {}{}, handed out {} minutes ago.",
            model(t),
            on(t),
            t["minutes"]
        ),
    };
    said.trim_end().to_string()
}

/// One task with everything there is to say about it.
fn whole(t: &Value) -> String {
    let mut said = match t["state"].as_str().unwrap_or("") {
        DONE => format!("{} is done.", place(t, TITLE)),
        STOPPED => format!("{} was stopped.", place(t, TITLE)),
        NEEDS_YOU => format!(
            "{} needs you: {}{}",
            place(t, TITLE),
            asked(t, 1_000),
            runs(t)
        ),
        _ => line(t, TITLE),
    };
    let mut add = |label: &str, text: &str| {
        if !text.is_empty() {
            said.push_str(&format!(" {label}{}", ended(clip(text, 1_500))));
        }
    };
    let word = |v: &Value| v.as_str().unwrap_or("").to_string();
    add("", &word(&t["result"]["summary"]));
    add("The agent decided: ", &word(&t["result"]["decided"]));
    add(
        "It was checked like this: ",
        &word(&t["result"]["verified"]),
    );
    add("It follows ", &word(&t["follows"]));
    let issues = t["issues"].as_array().into_iter().flatten();
    let issues: Vec<String> = issues.map(Value::to_string).collect();
    if !issues.is_empty() {
        add("", &format!("Issues it solves: {}", issues.join(", ")));
    }
    add("", &word(&t["note"]));
    if let Some(link) = t["link"].as_str() {
        said.push_str(&format!(" The pull request is {link}"));
    }
    said
}

/// The sentences, and the finished tasks among them that count as heard now.
fn say(tasks: &[Value], narrow: &Narrow) -> (String, Vec<String>) {
    if narrow.task.is_some() {
        let said: Vec<String> = tasks.iter().take(3).map(whole).collect();
        return match said.is_empty() {
            true => ("There is no task of that name.".into(), Vec::new()),
            false => (said.join("\n"), Vec::new()),
        };
    }
    let state = |t: &Value| t["state"].as_str().unwrap_or("").to_string();
    let newest = |mut list: Vec<&Value>| {
        list.sort_by(|a, b| {
            let at = |t: &Value| t["changed"].as_f64().unwrap_or(0.0);
            at(b).total_cmp(&at(a))
        });
        list.into_iter().cloned().collect::<Vec<Value>>()
    };
    let in_states = |states: &[&str]| {
        newest(
            tasks
                .iter()
                .filter(|t| states.contains(&state(t).as_str()))
                .collect(),
        )
    };
    let needs = in_states(&[NEEDS_YOU]);
    let mut finished = in_states(&[DONE, STOPPED]);
    let runs = in_states(&[WORKING, CHECKING]);
    if !narrow.any() {
        finished.retain(|t| t["heard"] != true);
    }
    let heading = |list: &[Value], one: &str, many: &str| match list.len() {
        1 => one.to_string(),
        n => many.replace("{n}", &n.to_string()),
    };
    let parts = [
        (
            heading(&needs, "1 task needs you.", "{n} tasks need you."),
            &needs,
        ),
        (
            if narrow.any() {
                "Finished:".to_string()
            } else {
                "Finished since you last asked:".to_string()
            },
            &finished,
        ),
        ("Running:".to_string(), &runs),
    ];
    let mut said: Vec<String> = Vec::new();
    let mut heard = Vec::new();
    let (mut length, mut left) = (0, 0);
    for (title, list) in parts {
        let mut titled = false;
        for t in list {
            let text = line(t, SAID);
            let more = text.chars().count() + if titled { 1 } else { title.len() + 2 };
            if length + more > BUDGET {
                left += 1;
                continue;
            }
            if !titled {
                said.push(title.clone());
                titled = true;
            }
            length += more;
            said.push(text);
            if matches!(state(t).as_str(), DONE | STOPPED) && !narrow.any() {
                heard.extend(t["key"].as_str().map(str::to_owned));
            }
        }
    }
    if said.is_empty() {
        said.push(match narrow.any() {
            true => "No task matches.".into(),
            false => "Nothing needs you, nothing is new and nothing runs.".into(),
        });
    }
    if left > 0 {
        said.push(format!("And {left} more; ask about one project or task."));
    }
    (said.join("\n"), heard)
}

impl Core {
    /// The list: sentences for the Claude desktop app, the entries for everyone else.
    pub(super) fn read_tasks(&mut self, client: u64, request: Value) {
        let p = &request["params"];
        if !self.is_desktop(client, p["pane"].as_str().unwrap_or("")) {
            let listed = self.list_tasks(p);
            return self.answer(client, request, listed);
        }
        let links: Vec<_> = self
            .online_links()
            .into_iter()
            .map(|(id, link)| {
                let answer = link.request("peer.tasks", json!({}));
                (self.member_name(&id), id, answer)
            })
            .collect();
        if links.is_empty() {
            return self.say_tasks(client, request, Vec::new());
        }
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let mut theirs = Vec::new();
            for (name, id, answer) in links {
                let listed = tokio::time::timeout(Duration::from_secs(5), answer)
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .and_then(Result::ok)
                    .unwrap_or_default();
                for mut t in listed["tasks"].as_array().cloned().unwrap_or_default() {
                    let key = format!("@{id}/{}", t["key"].as_str().unwrap_or(""));
                    t["key"] = json!(key);
                    t["computer"] = json!(name);
                    theirs.push(t);
                }
            }
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.say_tasks(client, request, theirs);
            })));
        });
    }

    fn say_tasks(&mut self, client: u64, request: Value, theirs: Vec<Value>) {
        let narrow = Narrow::of(&request["params"]);
        let now = bus::now();
        let mut all: Vec<Value> = self
            .tasks
            .list
            .iter()
            .map(|t| brief(t, self.account_of_task(t), now))
            .collect();
        for mut t in theirs {
            let key = t["key"].as_str().unwrap_or("").to_string();
            t["heard"] = json!(self.tasks.told_elsewhere.contains(&key));
            all.push(t);
        }
        all.retain(|t| {
            let word = |key: &str| t[key].as_str().unwrap_or("");
            // Another computer's ids are not this one's: only its titles name its tasks.
            let id = if t["computer"].is_null() {
                word("key")
            } else {
                ""
            };
            narrow.fits(id, word("title"), word("project"), word("state"))
        });
        if narrow.task.is_some() {
            all.reverse();
        }
        let (said, heard) = say(&all, &narrow);
        for key in &heard {
            if key.starts_with('@') {
                self.tasks.told_elsewhere.push(key.clone());
            } else if let Some(t) = self.task_mut(key) {
                t.told = true;
            }
        }
        if !heard.is_empty() {
            let over = self.tasks.told_elsewhere.len().saturating_sub(HEARD);
            self.tasks.told_elsewhere.drain(..over);
            self.save_tasks();
        }
        self.answer(client, request, Ok(json!({"said": said})));
    }

    /// The tasks of this computer for another one of the group.
    pub(super) fn tasks_for_peer(&self, client: u64) -> Result<Value, String> {
        if !self.is_computer(client) {
            return Err("Only computers of the group may ask".into());
        }
        let now = bus::now();
        let theirs = self
            .computer_behind(client)
            .map(|(id, _)| format!("@{id}/"));
        let mut over = 0;
        let tasks: Vec<Value> = self
            .tasks
            .list
            .iter()
            .rev()
            .filter(|t| {
                over += usize::from(!t.open());
                let holds_issue = t.state == STOPPED && !t.issues.is_empty();
                t.open() || over <= 30 || t.waits_for_merge() || holds_issue
            })
            .map(|t| {
                let mut told = brief(t, self.account_of_task(t), now);
                told["agent"] = json!(self.has_agent(t).is_some());
                let asked = theirs.as_ref().is_ok_and(|id| t.from.starts_with(id));
                told["main"] = json!(t.main && asked);
                told
            })
            .collect();
        Ok(json!({"tasks": tasks}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(n: usize, state: &str) -> Value {
        let long = "It does what was asked and a lot more besides that. ".repeat(12);
        json!({"key": format!("T{n}"), "title": format!("A task with a forty letter title {n:02}"),
            "project": "some-rather-long-project-name", "state": state, "model": "sonnet",
            "started": true, "minutes": 12, "changed": n, "note": long,
            "question": {"text": long, "options": [long, long, long], "kind": "question"},
            "result": {"summary": long, "decided": long, "verified": long}})
    }

    #[test]
    fn ten_tasks_are_said_in_full_and_stay_small() {
        let states = [NEEDS_YOU, DONE, STOPPED, WORKING, CHECKING];
        let tasks: Vec<Value> = (0..10).map(|n| task(n, states[n % 5])).collect();
        let (said, heard) = say(&tasks, &Narrow::default());
        for n in 0..10 {
            assert!(said.contains(&format!("title {n:02}")), "{n}: {said}");
        }
        // Four characters a token in English, three at worst.
        assert!(said.len() <= 1_500 * 4, "{}", said.len());
        assert!(said.chars().count() <= BUDGET + 200, "{said}");
        assert!(!said.contains("T1"), "{said}");
        assert_eq!(heard.len(), 4, "{heard:?}");
        let order = ["need you", "Finished since", "Running:"].map(|h| said.find(h).unwrap());
        assert!(order.is_sorted(), "{said}");
    }

    #[test]
    fn many_long_titles_are_said_short_and_stay_small() {
        let tasks: Vec<Value> = (0..40)
            .map(|n| {
                let mut t = task(n, WORKING);
                t["title"] = json!(format!("Nr {n:02} {}", "a long title ".repeat(7)));
                t
            })
            .collect();
        let (said, _) = say(&tasks, &Narrow::default());
        assert!(said.chars().count() <= BUDGET + 200, "{said}");
        assert!(said.contains("more; ask about"), "{said}");
        let name = said.split('"').nth(1).unwrap();
        assert!(
            name.chars().count() <= SAID && name.ends_with('…'),
            "{name}"
        );
        let narrow = Narrow::of(&json!({"task": name}));
        let title = tasks[39]["title"].as_str().unwrap();
        assert!(narrow.fits("", title, "p", WORKING), "{name}");
    }

    #[test]
    fn what_was_heard_is_not_new_and_what_does_not_fit_stays_new() {
        let mut done = task(1, DONE);
        done["heard"] = json!(true);
        let (said, heard) = say(&[done.clone()], &Narrow::default());
        assert_eq!(said, "Nothing needs you, nothing is new and nothing runs.");
        assert!(heard.is_empty());
        let narrow = Narrow::of(&json!({"project": "some-rather-long-project-name"}));
        let (said, heard) = say(&[done], &narrow);
        assert!(said.contains("Finished:") && heard.is_empty(), "{said}");

        let many: Vec<Value> = (0..40).map(|n| task(n, DONE)).collect();
        let (said, heard) = say(&many, &Narrow::default());
        assert!(said.contains("more; ask about"), "{said}");
        assert!(heard.len() < 40 && heard.contains(&"T39".to_string()));
    }

    #[test]
    fn one_running_task_is_told_with_its_whole_title() {
        let mut t = task(3, WORKING);
        let title = "a long title ".repeat(7);
        t["title"] = json!(title.trim());
        let (said, _) = say(&[t], &Narrow::of(&json!({"task": "T3"})));
        assert!(said.contains(title.trim()), "{said}");
    }

    #[test]
    fn one_task_is_told_whole_with_its_link() {
        let mut t = task(3, DONE);
        t["link"] = json!("https://github.com/o/r/pull/3");
        let narrow = Narrow::of(&json!({"task": "T3"}));
        let (said, _) = say(&[t], &narrow);
        for part in ["decided", "checked", "https://github.com/o/r/pull/3"] {
            assert!(said.contains(part), "{part}: {said}");
        }
    }
}
