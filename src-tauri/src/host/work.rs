//! The user's work in one list: the tasks of all computers, their pull requests and the issues of
//! their projects, and what they say to it. Asked for only while a window shows it.

use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::time::Duration;

use super::github::{self, Mine, Trouble};
use super::pull_requests::{pause, retry};
use super::tasks::{text, Outcome, Task, DONE, NEEDS_YOU};
use super::work_github::{self, Found};
use super::{Core, Msg};
use crate::bus;
use crate::proto::Frame;

/// Seconds between two questions about issues and merged pull requests.
const EVERY: f64 = 120.0;
/// Seconds between two questions to the other computers about their tasks.
const THEIRS_EVERY: f64 = 10.0;
const PEERS_WITHIN: Duration = Duration::from_secs(20);
/// The most repositories whose issues are asked for.
const REPOSITORIES: usize = 15;
const LONGEST: usize = 4_000;
const NOT_LISTED: &str = "This pull request is not among your open ones any more.";

#[derive(Default)]
pub(super) struct Work {
    at: f64,
    asking: bool,
    failed: i32,
    found: Found,
    answered: Option<f64>,
    error: Option<String>,
    /// The repositories the last answer was about.
    asked_of: Vec<String>,
    /// The tasks of the other computers.
    theirs: Vec<Value>,
    theirs_at: f64,
    asking_theirs: bool,
}

/// Where a pull request stands, in the words of the window.
fn standing(need: Option<&str>, draft: bool, auto_merge: bool, works: bool) -> &'static str {
    match need {
        Some("question" | "call") => "question",
        Some("look") => "look",
        Some("fix") => "fix",
        Some("blocked") => "blocked",
        Some("merge") => "merge",
        _ if works || draft => "running",
        _ if auto_merge => "merging",
        _ => "checking",
    }
}

/// What the agent of a session is told when the user wants its pull request changed.
fn to_session(url: &str, note: &str) -> String {
    format!(
        "The user looked at your pull request {url} and wants this changed: {note}\nPush it to its \
         branch and leave it a draft or ready as it is."
    )
}

impl Core {
    /// The operating system of another computer, as far as it is known.
    fn system_of(&self, id: &str) -> Option<&str> {
        self.devices.known.get(id)?.system.as_deref()
    }

    fn shows_work(&self) -> bool {
        self.clients.values().any(|c| c.work.is_some())
    }

    /// Sends the list to those who show it, and keeps it current.
    pub(super) fn watch_work(&mut self, now: f64) {
        if !self.shows_work() {
            return;
        }
        if !self.work.asking_theirs && now >= self.work.theirs_at {
            self.ask_their_tasks();
        }
        let repos = self.work_repositories();
        let more = repos.iter().any(|r| !self.work.asked_of.contains(r));
        if !self.work.asking && (now >= self.work.at || more && self.work.error.is_none()) {
            self.ask_work(repos);
        }
        self.push_work();
    }

    fn push_work(&mut self) {
        let state = self.work_state();
        let stamp = state.to_string();
        let changed = |c: &&mut super::Client| c.work.as_ref().is_some_and(|seen| *seen != stamp);
        for c in self.clients.values_mut().filter(changed) {
            let _ = c
                .out
                .send(Frame::Json(json!({"event": "work", "data": state})));
            c.work = Some(stamp.clone());
        }
    }

    /// The user's projects on GitHub: those with a chat first, then those with work.
    fn work_repositories(&self) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut companions: Vec<_> = self.companions.list.iter().collect();
        companions.sort_by(|a, b| b.used.total_cmp(&a.used));
        let chats = companions
            .into_iter()
            .filter_map(|c| self.repo_of(c.project.as_deref()?));
        let tasks = self.tasks.list.iter().rev().map(|t| t.project.clone());
        let pulls = self.all.pulls().map(|m| m.project.clone());
        chats
            .chain(tasks)
            .chain(pulls)
            .filter(|r| github::repository(r).is_some() && seen.insert(r.to_lowercase()))
            .take(REPOSITORIES)
            .collect()
    }

    /// The repository on GitHub of a project's folder, as it was last opened.
    pub(super) fn repo_of(&self, folder: &str) -> Option<String> {
        let plain = |p: &str| p.replace('\\', "/").to_lowercase();
        let folder = plain(folder);
        let known = self.recent.iter().find(|e| plain(&e.path) == folder);
        known.and_then(|e| e.repo.clone())
    }

    fn ask_work(&mut self, repos: Vec<String>) {
        self.work.asking = true;
        let tx = self.tx.clone();
        self.runtime.spawn_blocking(move || {
            let found = work_github::look(&repos);
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.work_found(repos, found)
            })));
        });
    }

    fn work_found(&mut self, repos: Vec<String>, found: Result<Found, Trouble>) {
        let now = bus::now();
        let work = &mut self.work;
        work.asking = false;
        work.asked_of = repos;
        match found {
            Ok(found) => {
                work.failed = 0;
                work.error = None;
                work.answered = Some(now);
                work.at = now + pause(found.quota, EVERY, now);
                work.found = found;
            }
            Err(trouble) => {
                work.failed = work.failed.saturating_add(1);
                work.at = now + retry(&trouble, work.failed, EVERY);
                work.error = Some(trouble.said);
            }
        }
    }

    fn ask_their_tasks(&mut self) {
        let links: Vec<_> = self
            .online_links()
            .into_iter()
            .map(|(id, link)| {
                let answer = link.request("peer.tasks", json!({}));
                (
                    self.member_name(&id),
                    self.system_of(&id).map(str::to_owned),
                    id,
                    answer,
                )
            })
            .collect();
        self.work.asking_theirs = true;
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let mut theirs = Vec::new();
            for (name, system, id, answer) in links {
                let listed = tokio::time::timeout(Duration::from_secs(5), answer).await;
                let listed = listed.ok().and_then(Result::ok).and_then(Result::ok);
                let listed = listed.unwrap_or_default();
                for mut t in listed["tasks"].as_array().cloned().unwrap_or_default() {
                    t["key"] = json!(format!("@{id}/{}", t["key"].as_str().unwrap_or("")));
                    t["computer"] = json!(name);
                    t["system"] = json!(system);
                    t["tab"] = Value::Null;
                    theirs.push(t);
                }
            }
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.work.asking_theirs = false;
                core.work.theirs_at = bus::now() + THEIRS_EVERY;
                core.work.theirs = theirs;
            })));
        });
    }

    fn task_shown(&self, t: &Task) -> Value {
        let mut shown = super::task_say::brief(t, self.account_of_task(t), t.at);
        if let Some(of) = shown.as_object_mut() {
            // Both change by themselves and would send the whole list again.
            of.remove("minutes");
            of.remove("heard");
        }
        shown["folder"] = json!(t.folder);
        shown["from"] = json!(t.from);
        shown["tab"] = json!(self.has_agent(t));
        shown["text"] = json!(text(&json!(t.text), 1_000));
        shown["due"] = json!(t.rework.is_some());
        shown["main"] = json!(t.main && !t.from.starts_with('@'));
        shown
    }

    fn pull_shown(&self, m: &Mine) -> Value {
        let (need, works, at) = self.pull_stands(m);
        let kind = need["kind"].as_str();
        json!({"url": m.url, "number": m.number, "title": m.title, "repository": m.project,
            "draft": m.draft, "head": m.head, "branch": m.branch, "added": m.added,
            "removed": m.removed, "autoMerge": m.auto_merge, "conflict": m.conflict,
            "checks": if m.running { "running" } else if m.red { "failed" } else { "" },
            "updated": m.updated.or(m.pushed), "needs": need, "at": at,
            "status": standing(kind, m.draft, m.auto_merge, works)})
    }

    /// What a pull request needs from the user, whether an agent is at it, and where that is.
    fn pull_stands(&self, m: &Mine) -> (Value, bool, Value) {
        let of = |t: &crate::model::Tab| t.pull_request.as_ref().is_some_and(|pr| pr.url == m.url);
        if let Some((tab, t)) = self.layout.tabs.iter().find(|(_, t)| of(t)) {
            let need = self.needs(
                std::slice::from_ref(tab),
                t.pull_request.as_ref().map(|pr| (tab, pr)),
            );
            let busy = self.terms.get(tab).is_some_and(|t| t.busy());
            let open = self.task_of(tab).is_some_and(Task::open);
            return (need, busy || open, json!({"tab": tab}));
        }
        for (id, peer) in self.peers.iter().filter(|(_, p)| p.online()) {
            let Some(w) = peer.workspace_for(&m.url) else {
                continue;
            };
            let busy = w["busy"] == true;
            let at = json!({"computer": self.member_name(id), "system": self.system_of(id)});
            return (w["needs"].clone(), busy, at);
        }
        let need = self.left(m);
        let works = self.rework_at(&m.url) == Some(false);
        (need, works, Value::Null)
    }

    pub(super) fn work_state(&self) -> Value {
        let own = self.tasks.list.iter().filter(|t| t.helping.is_none());
        let own = own.rev().map(|t| self.task_shown(t));
        let tasks: Vec<Value> = own.chain(self.work.theirs.iter().cloned()).collect();
        let pulls: Vec<Value> = self.all.pulls().map(|m| self.pull_shown(m)).collect();
        let (listed, error) = self.all.answered();
        let found = &self.work.found;
        json!({"tasks": tasks, "pulls": pulls, "merged": found.merged, "issues": found.issues,
            "login": found.login, "at": self.work.answered.or(listed),
            "error": self.work.error.as_deref().or(error)})
    }

    /// What the window asks about the work. Some answers come later, as GitHub or another computer
    /// has to be asked.
    pub(super) fn work_request(&mut self, client: u64, request: Value) {
        let p = request["params"].clone();
        let said = match request["method"].as_str().unwrap_or("") {
            "work.get" => {
                let state = self.work_state();
                if let Some(c) = self.clients.get_mut(&client) {
                    c.work = Some(state.to_string());
                }
                Ok(state)
            }
            "work.leave" => {
                if let Some(c) = self.clients.get_mut(&client) {
                    c.work = None;
                }
                Ok(Value::Null)
            }
            "work.look" => return self.look_at(client, request),
            "work.approve" => return self.approve(client, request),
            "work.label" => return self.label(client, request),
            "work.issue" => return self.write_issue(client, request),
            method => {
                let what = method.trim_start_matches("work.");
                return self.say_to_work(client, request.clone(), what, &p);
            }
        };
        self.answer(client, request, said);
    }

    /// Does something on GitHub off the host's loop and answers with what came of it.
    fn on_github(
        &self,
        client: u64,
        request: Value,
        what: impl FnOnce() -> Result<Value, String> + Send + 'static,
        then: impl FnOnce(&mut Core, &Value) + Send + 'static,
    ) {
        let tx = self.tx.clone();
        self.runtime.spawn_blocking(move || {
            let done = what();
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                if let Ok(done) = &done {
                    then(core, done);
                }
                core.answer(client, request, done);
            })));
        });
    }

    fn look_at(&mut self, client: u64, request: Value) {
        let p = &request["params"];
        let project = p["repository"].as_str().unwrap_or("").to_string();
        let number = p["number"].as_u64().unwrap_or(0);
        let what = move || work_github::details(&project, number);
        self.on_github(client, request, what, |_, _| {});
    }

    /// The user finds a pull request good as they saw it.
    fn approve(&mut self, client: u64, request: Value) {
        let p = &request["params"];
        let url = p["url"].as_str().unwrap_or("").to_string();
        let head = p["head"].as_str().unwrap_or("").to_string();
        let Some(m) = self.all.pull(&url).cloned() else {
            return self.answer(client, request, Err(NOT_LISTED.into()));
        };
        if head.is_empty() {
            let why = "It is not known which commit you saw. Open it first.";
            return self.answer(client, request, Err(why.into()));
        }
        let what = move || {
            work_github::approve(github::graphql, &m.project, m.number, &head)
                .map(|merges| json!({"merges": merges}))
        };
        self.on_github(client, request, what, move |core, done| {
            core.all.approved(&url, done["merges"] == true);
            core.look_again();
        });
    }

    fn look_again(&mut self) {
        self.work.at = 0.0;
        self.all.ask_soon();
        self.state_dirty = true;
    }

    /// Sets or takes off one of the two labels shellrunner acts on.
    fn label(&mut self, client: u64, request: Value) {
        let p = &request["params"];
        let (repo, number) = (p["repository"].as_str(), p["number"].as_u64());
        let (label, on) = (p["label"].as_str().unwrap_or(""), p["on"] == true);
        let name = match label {
            "start" => super::queue::label(),
            "autopilot" => "autopilot".to_string(),
            _ => return self.answer(client, request, Err("There is no such label".into())),
        };
        let (Some(repo), Some(number)) = (repo.map(str::to_owned), number) else {
            return self.answer(client, request, Err("Say which issue".into()));
        };
        let what = move || work_github::label(&repo, number, &name, on).map(|()| Value::Null);
        self.on_github(client, request, what, |core, _| core.look_again());
    }

    fn write_issue(&mut self, client: u64, request: Value) {
        let p = &request["params"];
        let repo = p["repository"].as_str().unwrap_or("").to_string();
        let title = text(&p["title"], 200).replace('\n', " ");
        let body = text(&p["body"], 20_000);
        if title.is_empty() {
            return self.answer(client, request, Err("Give the issue a title".into()));
        }
        let mut labels = Vec::new();
        if p["start"] == true {
            labels.push(super::queue::label());
        }
        if p["autopilot"] == true {
            labels.push("autopilot".to_string());
        }
        let what = move || work_github::write_issue(&repo, &title, &body, &labels);
        self.on_github(client, request, what, |core, _| core.look_again());
    }

    /// An answer, a change or a note that a report was read, for a task or pull request wherever its
    /// agent is.
    fn say_to_work(&mut self, client: u64, request: Value, what: &str, p: &Value) {
        let task = p["task"].as_str().unwrap_or("");
        if let Some((id, theirs)) = task.strip_prefix('@').and_then(|t| t.split_once('/')) {
            let mut sent = p.clone();
            sent["task"] = json!(theirs);
            return self.say_there(client, request, id.to_string(), what, sent);
        }
        let url = p["url"].as_str().unwrap_or("");
        let here = !task.is_empty()
            || self.session_on(url).is_some()
            || self.task_behind("", url).is_some();
        let there = self.peers.iter().find(|(_, peer)| {
            peer.online()
                && (peer.answered().any(|u| u == url) || peer.workspace_for(url).is_some())
        });
        if let Some((id, _)) = there.filter(|_| !here) {
            return self.say_there(client, request, id.clone(), what, p.clone());
        }
        self.say_here(client, request, what, p);
    }

    fn say_there(&self, client: u64, request: Value, id: String, what: &str, mut sent: Value) {
        sent["do"] = json!(what);
        let name = self.member_name(&id);
        let links = self.online_links();
        let Some((_, link)) = links.into_iter().find(|(peer, _)| *peer == id) else {
            let why = format!("{name} is not reachable right now. Nothing was changed.");
            return self.answer(client, request, Err(why));
        };
        let answer = link.request("peer.work", sent);
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let said = match tokio::time::timeout(PEERS_WITHIN, answer).await {
                Ok(Ok(Err(e))) if e == super::providers::UNKNOWN_THERE => Err(format!(
                    "{name} runs an older shellrunner. Update it first."
                )),
                Ok(Ok(said)) => said,
                _ => Err(format!(
                    "{name} did not answer. Look there before you try again."
                )),
            };
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.work.theirs_at = 0.0;
                core.answer(client, request, said);
            })));
        });
    }

    /// The same from another computer of the group, whose host asked its user.
    pub(super) fn work_from_peer(&mut self, client: u64, request: Value) {
        if !self.is_computer(client) {
            let why = "Only computers of the group may ask";
            return self.answer(client, request, Err(why.into()));
        }
        let p = request["params"].clone();
        self.say_here(client, request, p["do"].as_str().unwrap_or(""), &p);
    }

    fn say_here(&mut self, client: u64, request: Value, what: &str, p: &Value) {
        let said = text(&p["text"], LONGEST);
        let task = p["task"].as_str().unwrap_or("");
        let done = match what {
            _ if said.is_empty() && what != "done" => Err("Write something first".into()),
            "answer" => self.answer_task(&json!({"task": task, "answer": said})),
            "change" => match self.change(task, p["url"].as_str().unwrap_or(""), &said) {
                Ok(Change::Told(told)) => Ok(told),
                Ok(Change::TakeOn(m)) => return self.take_on(client, request, *m, said),
                Err(e) => Err(e),
            },
            "done" => self.report_read(task),
            _ => Err(super::providers::UNKNOWN_THERE.into()),
        };
        self.answer(client, request, done.map(|said| json!(said)));
    }

    fn report_read(&mut self, task: &str) -> Result<String, String> {
        self.task_mut(task).ok_or("This task is gone.")?.unread = false;
        self.save_tasks();
        Ok("Done".into())
    }

    /// Hands a change to the agent that worked on it; what is left without one is for a new one.
    fn change(&mut self, task: &str, url: &str, note: &str) -> Result<Change, String> {
        let known = self.tasks.list.iter().find(|t| match task.is_empty() {
            false => t.id == task,
            true => t.pull_request.as_ref().is_some_and(|pr| pr["url"] == url),
        });
        if known.is_some_and(|t| t.state == NEEDS_YOU) {
            return Err("It asked you something. Answer that first.".into());
        }
        if let Some(t) = known.filter(|t| t.open() || t.waits_for_merge()) {
            let told = self.add_note(&json!({"task": t.id, "note": note}))?;
            return Ok(Change::Told(told));
        }
        let url = match url.is_empty() {
            true => known.and_then(|t| t.pull_request.as_ref()?["url"].as_str()),
            false => Some(url),
        };
        let url = url.ok_or("It is over and has no pull request to change.")?;
        if let Some(tab) = self.session_on(url) {
            self.tell_agent(&tab, &to_session(url, note));
            return Ok(Change::Told("Its agent reads it at its next step.".into()));
        }
        let pull = self.all.pull(url).cloned().ok_or(NOT_LISTED)?;
        Ok(Change::TakeOn(Box::new(pull)))
    }

    /// The agent here whose session shows the pull request at `url`.
    fn session_on(&self, url: &str) -> Option<String> {
        let mut tabs = self.layout.tabs.iter().filter(|(_, t)| t.agent.is_some());
        let of = tabs.find(|(_, t)| t.pull_request.as_ref().is_some_and(|pr| pr.url == url));
        of.map(|(tab, _)| tab.clone())
    }

    /// Makes a task of a pull request that no agent is left for, so that a new one goes on with it.
    fn take_on(&mut self, client: u64, request: Value, m: Mine, note: String) {
        let refused = match self.folder_of(&m.project) {
            _ if m.fork => {
                "It comes from a copy of the repository, so write the change on GitHub.".to_string()
            }
            None => format!(
                "{} is not on this computer yet. Open its folder here once.",
                m.project.rsplit('/').next().unwrap_or(&m.project)
            ),
            Some(folder) => {
                let tx = self.tx.clone();
                self.runtime.spawn_blocking(move || {
                    let place = crate::worktree::place(&folder, &m.branch);
                    let _ = tx.send(Msg::Run(Box::new(move |core| {
                        let done = place.map(|path| {
                            core.taken_on(m, folder, path, note);
                            json!("A new agent goes on with it on the same branch.")
                        });
                        core.answer(client, request, done);
                    })));
                });
                return;
            }
        };
        self.answer(client, request, Err(refused));
    }

    fn taken_on(&mut self, m: Mine, folder: String, path: String, note: String) {
        let (provider, model, effort) = self.for_building();
        self.tasks.next += 1;
        let id = format!("T{}", self.tasks.next);
        let now = bus::now();
        self.tasks.list.push(Task {
            id: id.clone(),
            title: super::tasks::short_title(&m.title, super::tasks::TITLE),
            text: format!("Go on with the pull request {}", m.url),
            project: m.project,
            folder,
            computer: self.computer_name(),
            state: DONE.into(),
            waits: true,
            branch: Some(m.branch),
            worktree: Some(path),
            pull_request: Some(json!({"number": m.number, "url": m.url, "state": "open"})),
            result: Some(Outcome {
                summary: "The pull request was there before this task.".into(),
                ..Outcome::default()
            }),
            by: "the user".into(),
            provider,
            model,
            effort,
            at: now,
            changed: now,
            ..Task::default()
        });
        self.rework(&id, super::rework::Due::note(note));
    }
}

/// What becomes of a change the user asks for.
#[derive(Debug)]
enum Change {
    Told(String),
    /// No agent is left for this pull request.
    TakeOn(Box<Mine>),
}

#[cfg(test)]
mod tests {
    use super::super::codex_flow::{Stage, TAB};
    use super::*;
    use crate::model::{Agent, PullRequest};

    const URL: &str = "https://github.com/example/app/pull/7";

    fn mine() -> Mine {
        Mine {
            number: 7,
            url: URL.into(),
            title: "Keep the language".into(),
            project: "example/app".into(),
            branch: "fix-language".into(),
            draft: true,
            ..Mine::default()
        }
    }

    /// An agent that is at rest in a session of the user, and one open pull request.
    fn stage() -> Stage {
        let mut s = Stage::new(&[".claude"]);
        s.put(None, "idle");
        s.core.layout.tabs.get_mut(TAB).unwrap().agent = Some(Agent::default());
        s.core.all.keep(mine());
        s
    }

    fn change(s: &mut Stage, task: &str, url: &str) -> Result<Change, String> {
        s.core.change(task, url, "Make it red.")
    }

    #[test]
    fn a_pull_request_stands_where_its_need_or_its_agent_says() {
        for (need, draft, auto_merge, works, expected) in [
            (Some("look"), true, false, false, "look"),
            (Some("call"), true, false, true, "question"),
            (None, true, false, true, "running"),
            (None, true, false, false, "running"),
            (None, false, true, false, "merging"),
            (None, false, true, true, "running"),
            (None, false, false, false, "checking"),
            (Some("merge"), false, false, false, "merge"),
        ] {
            let stands = standing(need, draft, auto_merge, works);
            assert_eq!(stands, expected, "{need:?}");
        }
    }

    #[test]
    fn a_change_goes_to_the_session_that_has_the_pull_request_else_to_a_new_agent() {
        let mut s = stage();
        let taken = change(&mut s, "", URL).unwrap();
        assert!(matches!(taken, Change::TakeOn(m) if m.number == 7));
        s.core.layout.tabs.get_mut(TAB).unwrap().pull_request = Some(PullRequest {
            number: 7,
            url: URL.into(),
            ..PullRequest::default()
        });
        assert!(matches!(change(&mut s, "", URL).unwrap(), Change::Told(_)));
        let read = s.core.bus.take_messages(TAB);
        assert!(read[0].text.contains("Make it red."), "{}", read[0].text);
        assert!(change(&mut s, "", "https://github.com/example/app/pull/8").is_err());
    }

    #[test]
    fn a_change_to_a_task_waits_for_its_agent_and_an_open_question_comes_first() {
        let mut s = stage();
        s.core.tasks.list.push(Task {
            id: "T1".into(),
            project: "example/app".into(),
            state: NEEDS_YOU.into(),
            waits: true,
            agent: Some(TAB.into()),
            branch: Some("fix-language".into()),
            worktree: Some(s.root.join("tree").to_string_lossy().into_owned()),
            pull_request: Some(json!({"number": 7, "url": URL})),
            ..Task::default()
        });
        assert!(change(&mut s, "T1", "").unwrap_err().contains("first"));
        s.core.tasks.list[0].state = DONE.into();
        assert!(matches!(change(&mut s, "", URL).unwrap(), Change::Told(_)));
        s.core.tasks.list[0].waits = false;
        s.core.tasks.list[0].pull_request = None;
        assert!(
            change(&mut s, "T1", "").is_err(),
            "nothing is left to change"
        );
    }

    #[test]
    fn a_new_agent_takes_on_a_pull_request_that_no_task_was_about() {
        let mut s = stage();
        let folder = s.cwd();
        s.core
            .taken_on(mine(), folder, "tree".into(), "Make it red.".into());
        let t = &s.core.tasks.list[0];
        assert_eq!(t.branch.as_deref(), Some("fix-language"));
        assert!(t.waits_for_merge() && t.rework.is_some());
        assert_eq!(s.core.work_state()["tasks"][0]["due"], true);
        assert_eq!(s.core.work_state()["pulls"][0]["needs"], Value::Null);
    }

    #[test]
    fn the_list_is_only_made_for_who_shows_it() {
        let mut s = stage();
        s.core.watch_work(bus::now());
        assert!(!s.core.work.asking && !s.core.work.asking_theirs);
        s.core.tasks.list.push(Task {
            project: "example/site".into(),
            ..Task::default()
        });
        assert_eq!(s.core.work_repositories(), ["example/site", "example/app"]);
    }
}
