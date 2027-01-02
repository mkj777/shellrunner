//! The tasks: what the user handed out, the agent that works on it and what came of it.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use unicode_segmentation::UnicodeSegmentation;

use super::github::{self, Stand};
use super::providers::{provider, worker};
use super::queue::{self, Begun};
use super::task_close::TIDY_TRIES;
use super::task_helper::{Helping, Sent};
use super::task_issues::{self, Issues};
use super::{state_file, Core, Msg};
use crate::agent_cli::NO_WAITING;
use crate::bus::{self, Message};
use crate::model::DESKTOP;

const KEPT: usize = 200;
/// The longest title that is kept; `start_task` only recommends 40 characters.
pub(super) const TITLE: usize = 100;
const SENTENCES: usize = 5;
/// Comes before the account in the answer to `start_task`.
pub(super) const ON_ACCOUNT: &str = " with the account ";

pub(super) const WORKING: &str = "working";
/// The state of earlier versions while shellrunner watched a pull request; read as done here,
/// and still sent by computers of the group that run an older version.
pub(super) const CHECKING: &str = "checking";
pub(super) const NEEDS_YOU: &str = "needs you";
pub(super) const DONE: &str = "done";
pub(super) const STOPPED: &str = "stopped";

const NOT_FOR_TASKS: &str = "This is not for a task agent: work on your task alone and end it \
    with finish_task, or with ask_user if you cannot go on.";

const REMIND_HELPER: &str = "Your turn ended, but your part is still open. Push your work to the \
    branch and hand it back now with finish_task.";

const REMIND: &str = "Your turn ended, but your task is still open. Hand it in now with \
    finish_task, or ask the user with ask_user if you cannot go on.";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Question {
    pub text: String,
    pub options: Vec<String>,
    /// `question` from `ask_user`, `no result`, or `start` for an agent that does not begin.
    pub kind: String,
    /// Where it stands in the issue of the task.
    pub comment: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Outcome {
    pub summary: String,
    pub decided: String,
    pub verified: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub text: String,
    /// `owner/repo`, or the folder of a project that is not on GitHub; empty for work that belongs
    /// to no project.
    pub project: String,
    /// The root of the project's repository, or the folder of its own.
    pub folder: String,
    pub computer: String,
    pub state: String,
    /// The terminal of its agent.
    pub agent: Option<String>,
    pub branch: Option<String>,
    pub worktree: Option<String>,
    /// The commit the worktree started at.
    pub base: Option<String>,
    pub pull_request: Option<Value>,
    /// The numbers of the issues of `project` that its pull request closes.
    pub issues: Vec<u64>,
    /// All of them had the label `autopilot` when it was handed out: its agent marks the pull
    /// request ready and sets `auto-merge` itself.
    pub autopilot: bool,
    /// The address of the repository the issues are in.
    pub issues_at: String,
    pub question: Option<Question>,
    pub result: Option<Outcome>,
    /// The last answer of an agent that ended without a result.
    pub last_answer: Option<String>,
    /// Who gave it, as the host found it.
    pub by: String,
    /// The pane that gave it, or `claude-desktop`.
    pub from: String,
    /// The main companion gave it, on the computer that `from` names.
    pub main: bool,
    /// `codex` or `antigravity`; empty for Claude.
    pub provider: String,
    pub model: String,
    pub effort: Option<String>,
    pub follows: Option<String>,
    pub skills: Vec<String>,
    pub mcp: Vec<String>,
    /// A sentence about the task that names no folder.
    pub note: Option<String>,
    /// Why it could not start, as the system said it.
    pub error: Option<String>,
    pub reminded: bool,
    /// The user took its agent's terminal in an earlier version: it is not closed with the task.
    pub made_workspace: bool,
    /// What the task it follows came to, as its agent is told.
    pub earlier: String,
    /// What the user added before its agent was there.
    pub additions: Vec<String>,
    /// The agent's conversation, to resume it once its terminal is closed.
    pub conversation: Option<crate::model::Agent>,
    /// The account its agent starts on, and once its terminal is closed the one it ran on.
    pub account: String,
    /// Whether shellrunner picked that account, as nobody named one.
    pub picked: bool,
    /// Whether the terminal of its agent was closed for good.
    pub closed: bool,
    /// The user stopped it: its worktree stays.
    pub keep_worktree: bool,
    /// It is handed in and its pull request was open when last asked: its agent sleeps until that
    /// is merged or closed.
    pub waits: bool,
    /// What came up since its agent stopped and has not reached an agent yet.
    pub rework: Option<super::rework::Rework>,
    /// How many more times its worktree is tried to be removed; 0 when that is settled.
    pub tidy: u32,
    /// The Claude desktop app heard that it is over.
    pub told: bool,
    /// It ended with a report instead of a pull request, and the user has not marked it done.
    pub unread: bool,
    /// The helper this task's agent started on another computer.
    pub helper: Option<Sent>,
    /// Set when this task is the part of a task of another computer that its agent handed here.
    pub helping: Option<Helping>,
    pub at: f64,
    pub changed: f64,
}

impl Task {
    pub(super) fn open(&self) -> bool {
        !matches!(self.state.as_str(), DONE | STOPPED)
    }

    /// Whether it is over and its agent's terminal is still the task's to close.
    pub(super) fn agent_to_close(&self) -> bool {
        !self.open() && !self.closed && !self.made_workspace && !self.waits
    }

    /// Whether its agent sleeps until its pull request is merged or closed.
    pub(super) fn waits_for_merge(&self) -> bool {
        self.waits && !self.open() && !self.made_workspace
    }

    /// Notes that its agent's terminal is gone for good, and that its worktree is to go too.
    pub(super) fn close(&mut self) {
        self.closed = true;
        if !self.keep_worktree && self.worktree.is_some() && self.branch.is_some() {
            self.tidy = TIDY_TRIES;
        }
    }

    /// Whether its agent has handed a part to a helper whose result is yet to come.
    pub(super) fn waits_for_helper(&self) -> bool {
        self.helper.as_ref().is_some_and(|h| h.open())
    }

    pub(super) fn short_project(&self) -> &str {
        self.project.rsplit('/').next().unwrap_or(&self.project)
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Book {
    pub(super) next: u64,
    pub(super) list: Vec<Task>,
    /// Finished tasks of other computers that the Claude desktop app heard of.
    pub(super) told_elsewhere: Vec<String>,
    /// The issues an agent was started for, here or on another computer, by `owner/repo#number`.
    pub(super) begun: BTreeMap<String, Begun>,
    /// Tasks whose agent is being started right now.
    #[serde(skip)]
    pub(super) starting: HashSet<String>,
    /// When the worktree of a task is tried to be removed again; never while that is under way.
    #[serde(skip)]
    pub(super) tidy_at: HashMap<String, f64>,
}

fn book_file() -> PathBuf {
    state_file("tasks.json")
}

impl Book {
    pub fn load() -> Book {
        Book::migrated(bus::read_json(&book_file()).unwrap_or_default())
    }

    /// Tasks that an earlier version left to its pull request watcher are done.
    fn migrated(mut book: Book) -> Book {
        let watched = |t: &Task| {
            t.state == CHECKING
                || (t.state == NEEDS_YOU
                    && t.question
                        .as_ref()
                        .is_some_and(|q| matches!(q.kind.as_str(), "pull request" | "gh")))
        };
        for t in book.list.iter_mut().filter(|t| watched(t)) {
            t.state = DONE.into();
            t.question = None;
            t.waits = t.pull_request.is_some() && t.worktree.is_some() && !t.closed;
        }
        book
    }
}

/// A text field of a request, trimmed, without control characters and at most `longest` long.
pub(super) fn text(v: &Value, longest: usize) -> String {
    v.as_str()
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(longest)
        .collect()
}

/// A title of at most `max` characters, cut after a word where one ends late enough, and never
/// within a letter or emoji.
pub(super) fn short_title(title: &str, max: usize) -> String {
    let title = title.trim();
    if title.chars().count() <= max {
        return title.to_string();
    }
    let (mut end, mut chars, mut word) = (0, 0, 0);
    for letter in title.graphemes(true) {
        if letter.chars().all(char::is_whitespace) {
            word = end;
        }
        chars += letter.chars().count();
        if chars >= max {
            break;
        }
        end += letter.len();
    }
    let at = if title[..word].chars().count() > max / 2 {
        word
    } else {
        end
    };
    format!("{}…", title[..at].trim_end())
}

/// Whether `asked` names the task called `title`: as it is, as long as it was before it was cut,
/// or as short as a list said it.
pub(super) fn names(asked: &str, title: &str) -> bool {
    let title = title.to_lowercase();
    let asked = asked.trim().to_lowercase();
    names_exactly(&asked, &title)
        || asked
            .strip_suffix('…')
            .is_some_and(|start| !start.is_empty() && title.starts_with(start))
}

/// Like `names`, but not by the start of the title alone.
pub(super) fn names_exactly(asked: &str, title: &str) -> bool {
    let title = title.to_lowercase();
    let asked = asked.trim().to_lowercase();
    title == asked || title == short_title(&asked, TITLE)
}

/// What a task agent is told with its task.
fn rules(t: &Task) -> String {
    if t.helping.is_some() {
        return helper_rules(t);
    }
    let usual = match t.branch {
        Some(_) if !t.issues.is_empty() => task_issues::rules(t),
        Some(_) => {
            "Work on the branch of this folder and test what you built. Then push the branch, open \
             its pull request and hand in with finish_task. The user reviews and merges it."
                .into()
        }
        None if t.project.is_empty() => {
            "This folder is for this task alone and in no project. Your summary is the result; name \
             in it where the files are that the user should have."
                .into()
        }
        None => "Work in this folder; your summary is the result.".to_string(),
    };
    let work = match &t.rework {
        Some(_) => super::rework::rules(t, &usual),
        None => usual,
    };
    format!(
        "\n\n[Set by shellrunner, not by the sender] This is your one task. {work} Decide small \
         things yourself and name them in your result; use ask_user only if different answers lead \
         to clearly different results that are expensive to undo. Report no progress: nobody waits \
         for you, and the task list holds the state. End with finish_task, or with ask_user if you \
         cannot go on. {NO_WAITING}"
    )
}

fn helper_rules(t: &Task) -> String {
    let branch = t.branch.as_deref().unwrap_or("its branch");
    let computer = t.helping.as_ref().map_or("", |h| h.computer.as_str());
    format!(
        "\n\n[Set by shellrunner, not by the sender] You are a helper: you do one part of a task \
         that an agent on {computer} works on, and you work on its branch {branch} in this folder. \
         Test what you built, commit and push it to that branch with `git push`, then hand your \
         result back once with finish_task and end your turn: the agent that started you is woken \
         with it and does the rest. Do not open a pull request and start no helpers. You cannot ask \
         the user; if you cannot go on, say so in your result. Decide small things yourself and \
         name them in decided. {NO_WAITING}"
    )
}

/// What an agent is told once its question is noted: the user reads it in the agent's terminal,
/// where a tool call is folded away.
fn to_write(q: &Question) -> String {
    let options: String = (1..)
        .zip(&q.options)
        .map(|(n, option)| format!("\n{n}. {option}"))
        .collect();
    format!(
        "Your task waits for the user, who reads your question in this terminal. End your turn now \
         with exactly this as your whole message, and nothing after it:\n\n{}{options}\n\nThe \
         answer comes as your next prompt, maybe as the number of an option.",
        q.text
    )
}

fn branch_of(title: &str, id: &str) -> String {
    let mut slug = String::new();
    for c in title.to_ascii_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug: String = slug.trim_end_matches('-').chars().take(30).collect();
    let slug = slug.trim_end_matches('-');
    let id = id.to_ascii_lowercase();
    if slug.is_empty() {
        format!("task/{id}")
    } else {
        format!("task/{slug}-{id}")
    }
}

fn sentences(text: &str) -> usize {
    let chars: Vec<char> = text.trim().chars().collect();
    chars
        .iter()
        .enumerate()
        .filter(|(i, c)| {
            matches!(c, '.' | '!' | '?')
                && chars.get(i + 1).is_none_or(|n| n.is_whitespace())
                && !(*i > 0 && matches!(chars[i - 1], '.' | '!' | '?'))
        })
        .count()
        .max(1)
}

/// Who asks about a task, as the host found it.
pub(super) struct Asker {
    /// The pane, or `claude-desktop`.
    pub from: String,
    pub by: String,
    /// Whether it is the main companion of its computer.
    pub main: bool,
}

impl Core {
    pub(super) fn save_tasks(&mut self) {
        drop_old(&mut self.tasks.list, |tab| {
            self.layout.tabs.contains_key(tab)
        });
        let _ = bus::write_json(&book_file(), &self.tasks);
        self.state_dirty = true;
    }

    pub(super) fn task_mut(&mut self, id: &str) -> Option<&mut Task> {
        self.tasks.list.iter_mut().find(|t| t.id == id)
    }

    /// The open task whose agent runs in `tab`.
    pub(super) fn task_of(&self, tab: &str) -> Option<&Task> {
        self.tasks
            .list
            .iter()
            .rev()
            .find(|t| t.open() && t.agent.as_deref() == Some(tab))
    }

    /// The task whose agent runs in `tab` as long as that terminal is no workspace of the user's.
    pub(super) fn task_tab(&self, tab: &str) -> Option<&Task> {
        self.tasks
            .list
            .iter()
            .rev()
            .find(|t| t.agent.as_deref() == Some(tab) && !t.made_workspace)
    }

    /// Whether the agent in `tab` waits for the user's answer to go on with its task.
    pub(super) fn asks_user(&self, tab: &str) -> bool {
        self.task_of(tab).is_some_and(|t| t.state == NEEDS_YOU)
    }

    /// Whether the agent in `tab` was started for a task, open or not.
    pub(super) fn works_on_task(&self, tab: &str) -> bool {
        !tab.is_empty()
            && self
                .tasks
                .list
                .iter()
                .any(|t| t.agent.as_deref() == Some(tab))
    }

    /// Whether the user turned the terminal of a task's agent into a workspace of their own.
    pub(super) fn taken_by_user(&self, tab: &str) -> bool {
        let mut tasks = self.tasks.list.iter();
        tasks.any(|t| t.agent.as_deref() == Some(tab) && t.made_workspace)
    }

    /// Requests about tasks; only the host changes their state.
    pub(super) fn tasks_request(&mut self, client: u64, request: Value) {
        let p = request["params"].clone();
        let method = request["method"].as_str().unwrap_or("").to_string();
        match method.as_str() {
            "tasks.start" => self.start_task(client, request),
            "tasks.finish" => self.finish_task(client, request),
            "tasks.helper" => self.start_helper(client, request),
            "tasks.list" => self.read_tasks(client, request),
            "tasks.answer" | "tasks.note" | "tasks.stop" => self.steer_task(client, request),
            "tasks.open" => self.open_task(client, request),
            "tasks.ask" => match self.own_task(client, &p) {
                Ok((i, _)) if !self.tasks.list[i].issues.is_empty() => {
                    let task = self.tasks.list[i].clone();
                    self.ask_in_issue(client, request, task);
                }
                _ => {
                    let asked = self.ask_user(client, &p);
                    self.answer(client, request, asked);
                }
            },
            method => self.answer(client, request, Err(format!("Unknown method {method}"))),
        }
    }

    /// Agents of tasks work alone: they send, start and steer nothing.
    pub(super) fn refuse_task_agent(&self, request: &Value) -> Result<(), String> {
        let p = &request["params"];
        let asker = match request["method"].as_str() {
            Some("agents.send" | "agents.start") => &p["message"]["from"],
            Some("agents.control") => &p["caller"],
            _ => return Ok(()),
        };
        match self.works_on_task(asker.as_str().unwrap_or("")) {
            true => Err(NOT_FOR_TASKS.into()),
            false => Ok(()),
        }
    }

    /// Who calls, told by the processes of the connection, never by what it says.
    pub(super) fn who_asks(&self, client: u64, p: &Value) -> Result<Asker, String> {
        let claimed = p["pane"].as_str().unwrap_or("");
        if self.is_desktop(client, claimed) {
            return Ok(Asker {
                from: DESKTOP.into(),
                by: "the Claude desktop app".into(),
                main: false,
            });
        }
        let pane = self
            .caller(client, claimed)
            .ok_or("shellrunner could not tell who asks, so nothing was done.")?;
        let name = self
            .workspace_name_of(&pane)
            .unwrap_or_else(|| pane.clone());
        let started = self
            .layout
            .tabs
            .get(&pane)
            .is_some_and(|t| t.started_by.is_some());
        let by = if started || self.works_on_task(&pane) {
            format!("agent {name}")
        } else {
            format!("session {name}")
        };
        let main = self.companions.of_tab(&pane).is_some_and(|c| c.main);
        Ok(Asker {
            from: pane,
            by,
            main,
        })
    }

    /// `who_asks` for handing out and steering tasks, which a task agent never does.
    pub(super) fn who_steers(&self, client: u64, p: &Value) -> Result<Asker, String> {
        let asker = self.who_asks(client, p)?;
        match self.works_on_task(&asker.from) {
            true => Err(NOT_FOR_TASKS.into()),
            false => Ok(asker),
        }
    }

    /// Where a task works and what its project is: a repository, or any other folder as it is. Without
    /// a project it gets a folder of its own once it is on the list.
    pub(super) fn find_place(&self, asked: &str) -> Result<(String, String, bool), String> {
        let asked = asked.trim();
        if asked.is_empty() {
            return Ok((String::new(), String::new(), false));
        }
        let folder = match asked.strip_prefix('~') {
            Some(rest) => self.home.clone() + rest,
            None => asked.to_string(),
        };
        let path = Path::new(&folder);
        if path.is_absolute() && path.is_dir() && crate::repo::project(path).is_none() {
            let project = super::rights::project_of(&folder);
            return Ok((folder, project, false));
        }
        let (folder, project) = self.find_project(asked)?;
        Ok((folder, project, true))
    }

    /// The repository of a project name or folder among those shellrunner knows.
    pub(super) fn find_project(&self, asked: &str) -> Result<(String, String), String> {
        let asked = asked.trim();
        if asked.is_empty() {
            return Err("Say which project the task is for.".into());
        }
        let folder = match asked.strip_prefix('~') {
            Some(rest) => self.home.clone() + rest,
            None => asked.to_string(),
        };
        if Path::new(&folder).is_dir() {
            let (root, _) = crate::repo::project(Path::new(&folder))
                .ok_or("That folder is not in a git repository.")?;
            let root = root.to_string_lossy().into_owned();
            let project = super::rights::project_of(&root);
            return Ok((root, project));
        }
        let known: Vec<&crate::recent::Entry> =
            self.recent.iter().filter(|e| e.kind != "folder").collect();
        let lower = asked.to_lowercase();
        let short = |e: &crate::recent::Entry| {
            let path = e.path.replace('\\', "/");
            let folder = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
            e.repo
                .as_deref()
                .and_then(|r| r.rsplit('/').next())
                .unwrap_or(folder)
                .to_lowercase()
        };
        let fits: Vec<&&crate::recent::Entry> = known
            .iter()
            .filter(|e| {
                e.name.to_lowercase() == lower
                    || short(e) == lower
                    || e.repo.as_deref().is_some_and(|r| r.to_lowercase() == lower)
            })
            .collect();
        let key = |e: &crate::recent::Entry| e.repo.clone().unwrap_or_else(|| e.path.clone());
        let mut groups: Vec<String> = fits.iter().map(|e| key(e)).collect();
        groups.dedup();
        groups.sort();
        groups.dedup();
        match groups.as_slice() {
            [] => {
                let mut names: Vec<String> = known.iter().map(|e| short(e)).collect();
                names.sort();
                names.dedup();
                names.truncate(12);
                Err(if names.is_empty() {
                    format!(
                        "shellrunner knows no project called {asked} yet. Name its folder instead."
                    )
                } else {
                    format!(
                        "There is no project called {asked}. The projects shellrunner knows are {}. \
                         Naming its folder works too.",
                        names.join(", ")
                    )
                })
            }
            [_] => {
                let main = fits.first().ok_or("No project")?;
                if !Path::new(&main.path).is_dir() {
                    return Err(format!("The folder of {asked} is gone."));
                }
                Ok((main.path.clone(), super::rights::project_of(&main.path)))
            }
            many => {
                let names: Vec<&str> = many.iter().map(String::as_str).collect();
                Err(format!(
                    "{asked} fits several projects: {}. Say which one.",
                    names.join(", ")
                ))
            }
        }
    }

    /// What `plan_start` needs to start the agent of a task.
    pub(super) fn start_params(&self, t: &Task) -> (Value, Message) {
        let (folder, branch) = match &t.worktree {
            Some(worktree) => (worktree, &None),
            None => (&t.folder, &t.branch),
        };
        let kind = match t.provider.as_str() {
            "" => "claude",
            provider => provider,
        };
        let named = !t.picked && crate::bus::kind_of(&t.account) == kind;
        let params = json!({"folder": folder, "worktree": branch, "model": t.model,
            "effort": t.effort.as_deref().unwrap_or("default"),
            "provider": t.provider, "name": t.title, "profile": "lite", "mcp": t.mcp, "skills": t.skills,
            "account": if named { t.account.as_str() } else { "" }});
        let name = match t.from.as_str() {
            _ if t.helping.is_some() => {
                let h = t.helping.as_ref();
                format!(
                    "an agent on {}",
                    h.map_or("another computer", |h| h.computer.as_str())
                )
            }
            DESKTOP if t.by == queue::BY => queue::BY.to_string(),
            DESKTOP => "the Claude desktop app".to_string(),
            from => self
                .workspace_name_of(from)
                .unwrap_or_else(|| "a session".into()),
        };
        let message = Message {
            from: t.from.clone(),
            from_account: String::new(),
            from_folder: String::new(),
            text: match &t.rework {
                Some(rework) => super::rework::brief(t, rework),
                None => format!("Task \"{}\":\n{}{}", t.title, t.text, t.earlier),
            },
            at: bus::now(),
            workspace: Some(name),
            computer: None,
        };
        (params, message)
    }

    /// Answers as soon as the task is on the list: making its worktree waits for the remote, and
    /// the caller gives up after 30 seconds.
    fn start_task(&mut self, client: u64, request: Value) {
        let target = text(&request["params"]["args"]["computer"], 80);
        if !target.is_empty() && !target.eq_ignore_ascii_case(&self.computer_name()) {
            return self.forward_task(client, request, &target);
        }
        self.start_task_as(client, request, None);
    }

    /// Puts a task on the list whose issues are known, and starts its agent.
    pub(super) fn start_with(&mut self, client: u64, request: Value, asker: Asker, issues: Issues) {
        let id = match self.hand_out(&request["params"], asker, issues) {
            Ok(id) => id,
            Err(e) => return self.answer(client, request, Err(e)),
        };
        let Some(task) = self.tasks.list.iter().find(|t| t.id == id).cloned() else {
            return;
        };
        if task.branch.is_none() {
            return self.launch_task(&id, Some((client, request)));
        }
        let said = self.sentence(&task);
        self.answer(client, request, Ok(json!(said)));
        self.launch_task(&id, None);
    }

    /// Checks a new task and puts it on the list; starts nothing.
    pub(super) fn hand_out(
        &mut self,
        p: &Value,
        asker: Asker,
        issues: Issues,
    ) -> Result<String, String> {
        let args = &p["args"];
        let title = text(&args["title"], 200).replace('\n', " ");
        if title.is_empty() {
            return Err("Give the task a short title.".into());
        }
        let title = short_title(&title, TITLE);
        let task_text = text(&args["task"], 20_000);
        if task_text.is_empty() {
            return Err("Say in task what should come out and how to see that it works.".into());
        }
        let here = self.computer_name();
        let place = self.find_place(args["project"].as_str().unwrap_or(""))?;
        let (mut folder, project, versioned) = place;
        self.issues_free(&project, &issues.numbers)?;
        let list = |key: &str| -> Vec<String> {
            args[key]
                .as_array()
                .into_iter()
                .flatten()
                .map(|v| text(v, 80))
                .filter(|v| !v.is_empty())
                .collect()
        };
        let provider = Some(provider(args)?).filter(|p| *p != "claude");
        let or = |key: &str, longest: usize, default: &str| match text(&args[key], longest) {
            none if none.is_empty() && provider.is_none() => default.to_string(),
            chosen => chosen,
        };
        let (model, effort) = (or("model", 40, "sonnet"), or("effort", 20, "medium"));
        let account = match text(&args["account"], 80) {
            name if name.is_empty() => name,
            name => match provider {
                Some(kind) => self.account_with(kind, &name)?,
                None => self.account_for(&name)?,
            },
        };
        let (follows, earlier) = match text(&args["follows"], 200) {
            f if f.is_empty() => (None, String::new()),
            f => {
                let (title, told) = self.followed(&f)?;
                (Some(title), told)
            }
        };
        self.tasks.next += 1;
        let id = format!("T{}", self.tasks.next);
        let now = bus::now();
        if folder.is_empty() {
            folder = Self::loose_folder(Some(&id))?;
        }
        let mut task = Task {
            id: id.clone(),
            branch: (versioned && args["worktree"] != false).then(|| branch_of(&title, &id)),
            title,
            text: task_text,
            project,
            folder,
            computer: here,
            state: WORKING.into(),
            by: asker.by,
            from: asker.from,
            main: asker.main,
            provider: provider.unwrap_or_default().into(),
            model,
            effort: Some(effort).filter(|e| !e.is_empty()),
            follows,
            earlier,
            skills: list("skills"),
            mcp: list("mcp"),
            issues: issues.numbers,
            autopilot: issues.autopilot,
            issues_at: issues.at,
            account,
            at: now,
            changed: now,
            ..Task::default()
        };
        let (params, message) = self.start_params(&task);
        task.picked = task.account.is_empty();
        // What was picked now is kept, so that the answer names the account it starts on.
        task.account = self.plan_start(&params, message)?.account;
        for number in &task.issues {
            let begun = Begun::here(now);
            self.tasks
                .begun
                .insert(queue::key(&task.project, *number), begun);
        }
        self.tasks.list.push(task);
        self.save_tasks();
        Ok(id)
    }

    /// Starts the agent of a task; `reply` is the request that handed it out, if it waits.
    pub(super) fn launch_task(&mut self, id: &str, reply: Option<(u64, Value)>) {
        let Some(task) = self.tasks.list.iter().find(|t| t.id == id).cloned() else {
            return;
        };
        let (params, message) = self.start_params(&task);
        let mut start = match self.plan_start(&params, message) {
            Ok(start) => start,
            Err(e) => return self.not_started(id, e, reply),
        };
        start.task = Some(id.to_string());
        start.helper = task.helping.is_some();
        self.tasks.starting.insert(id.to_string());
        let Some(prepare) = start.prepare() else {
            let launched = self.launch_start(start, None);
            return self.started(id, launched, None, reply);
        };
        let (tx, id) = (self.tx.clone(), id.to_string());
        self.runtime.spawn_blocking(move || {
            let made = prepare.run(&tx);
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                let base = made.as_ref().ok().and_then(Option::as_ref);
                let base = base.map(|m| (m.path.clone(), m.commit.clone()));
                if core.stopped_while_starting(&id, &base) {
                    return;
                }
                let made = made.map_err(|e| core.guide.explain(start.kind, &start.model, e));
                let launched = made.and_then(|made| core.launch_start(start, made));
                core.started(&id, launched, base, reply);
            })));
        });
    }

    fn stopped_while_starting(&mut self, id: &str, base: &Option<(String, String)>) -> bool {
        let Some(t) = self.task_mut(id).filter(|t| t.state != WORKING) else {
            return false;
        };
        if let Some((path, commit)) = base {
            t.worktree = Some(path.clone());
            t.base = Some(commit.clone());
        }
        self.tasks.starting.remove(id);
        self.save_tasks();
        true
    }

    fn started(
        &mut self,
        id: &str,
        launched: Result<Value, String>,
        base: Option<(String, String)>,
        reply: Option<(u64, Value)>,
    ) {
        self.tasks.starting.remove(id);
        let launched = match launched {
            Ok(launched) => launched,
            Err(e) => return self.not_started(id, e, reply),
        };
        let Some(t) = self.task_mut(id) else { return };
        t.agent = launched["id"].as_str().map(str::to_owned);
        if let Some((path, commit)) = base {
            t.worktree = Some(path);
            t.base = Some(commit);
        }
        t.note = launched["note"].as_str().map(str::to_owned);
        t.changed = bus::now();
        let additions = std::mem::take(&mut t.additions);
        let task = t.clone();
        self.save_tasks();
        if !task.issues.is_empty() {
            drop(self.ask_queues(json!({})));
        }
        if let Some(tab) = &task.agent {
            for added in additions {
                self.tell_agent(tab, &added);
            }
        }
        if let Some((client, request)) = reply {
            let said = self.sentence(&task);
            self.answer(client, request, Ok(json!(said)));
        }
    }

    fn not_started(&mut self, id: &str, error: String, reply: Option<(u64, Value)>) {
        self.tasks.starting.remove(id);
        self.issues_not_begun(id, &error);
        if let Some(t) = self.task_mut(id) {
            t.state = STOPPED.into();
            t.note = Some("It could not start.".into());
            t.error = Some(error.clone());
            t.changed = bus::now();
        }
        self.save_tasks();
        if let Some((client, request)) = reply {
            self.answer(
                client,
                request,
                Err(format!("The task could not start: {error}")),
            );
        }
    }

    /// The answer to `start_task`: one sentence that reads well aloud.
    pub(super) fn sentence(&self, t: &Task) -> String {
        let mut said = format!(
            "The task \"{}\" is starting {} on {}",
            t.title,
            super::task_say::within(t.short_project()),
            worker(&t.provider, &t.model)
        );
        if !t.account.is_empty() {
            said.push_str(&format!(
                "{ON_ACCOUNT}{}",
                self.settings.name_of(&t.account)
            ));
            if t.picked {
                said.push_str(&format!(", {}", self.why_picked(&t.account, bus::now())));
            }
        }
        said.push('.');
        said.push_str(&task_issues::said(t));
        said
    }

    /// What the agent of the task `id` is told beside its task.
    pub(super) fn task_rules(&self, id: &str) -> String {
        let task = self.tasks.list.iter().find(|t| t.id == id);
        rules(task.unwrap_or(&Task::default()))
    }

    /// The account a task runs on, as the user calls it: that of its agent, which may have moved.
    pub(super) fn account_of_task(&self, t: &Task) -> Option<String> {
        let tab = t.agent.as_ref().and_then(|tab| self.layout.tabs.get(tab));
        let account = tab.map_or(&t.account, |tab| &tab.account);
        (!account.is_empty()).then(|| self.settings.name_of(account))
    }

    /// The list for sessions, open tasks first.
    pub(super) fn list_tasks(&self, p: &Value) -> Result<Value, String> {
        let order = |t: &Task| match t.state.as_str() {
            NEEDS_YOU => 0,
            WORKING => 1,
            _ => 2,
        };
        let mut shown: Vec<&Task> = self
            .tasks
            .list
            .iter()
            .filter(|t| super::task_say::Narrow::of(p).fits(&t.id, &t.title, &t.project, &t.state))
            .collect();
        shown.sort_by(|a, b| {
            order(a)
                .cmp(&order(b))
                .then(b.changed.total_cmp(&a.changed))
        });
        shown.truncate(50);
        let now = bus::now();
        let tasks: Vec<Value> = shown
            .into_iter()
            .map(|t| {
                json!({"id": t.id, "title": t.title, "project": t.short_project(),
                    "repository": t.project, "state": t.state, "task": t.text,
                    "question": t.question, "result": t.result, "last_answer": t.last_answer,
                    "pull_request": t.pull_request, "issues": t.issues,
                    "autopilot": t.autopilot, "by": t.by,
                    "provider": if t.provider.is_empty() { "claude" } else { &t.provider },
                    "model": t.model,
                    "account": self.account_of_task(t),
                    "effort": t.effort, "follows": t.follows, "note": t.note, "error": t.error,
                    "agent": t.agent, "closed": t.closed, "branch": t.branch,
                    "worktree": t.worktree, "skills": t.skills, "mcp": t.mcp,
                    "minutes_ago": ((now - t.changed) / 60.0).max(0.0) as u64})
            })
            .collect();
        Ok(json!({"tasks": tasks}))
    }

    /// The open task of the agent that asks, and its index.
    pub(super) fn own_task(&self, client: u64, p: &Value) -> Result<(usize, String), String> {
        let tab = self
            .caller(client, p["pane"].as_str().unwrap_or(""))
            .ok_or("Only the agent of a task hands it in.")?;
        self.tasks
            .list
            .iter()
            .rposition(|t| {
                t.agent.as_deref() == Some(tab.as_str())
                    && matches!(t.state.as_str(), WORKING | NEEDS_YOU)
            })
            .map(|i| (i, tab))
            .ok_or_else(|| "You have no open task to hand in or ask about.".to_string())
    }

    /// An agent hands in its task once: with changes only together with an open pull request.
    fn finish_task(&mut self, client: u64, request: Value) {
        let p = request["params"].clone();
        let checked = self.own_task(client, &p).and_then(|(i, _)| {
            let summary = text(&p["summary"], 2_000);
            if summary.is_empty() {
                return Err("Write a summary of at most five sentences.".into());
            }
            if sentences(&summary) > SENTENCES {
                return Err(format!(
                    "The summary has {} sentences; write at most {SENTENCES}.",
                    sentences(&summary)
                ));
            }
            let outcome = Outcome {
                summary,
                decided: text(&p["decided"], 4_000),
                verified: text(&p["verified"], 4_000),
            };
            Ok((self.tasks.list[i].clone(), outcome))
        });
        let (task, outcome) = match checked {
            Ok(found) => found,
            Err(e) => return self.answer(client, request, Err(e)),
        };
        if task.helping.is_some() {
            return self.finish_helper(client, request, task, outcome);
        }
        let (Some(folder), Some(branch)) = (task.worktree.clone(), task.branch.clone()) else {
            let done = self.hand_in(&task.id, outcome, None, false);
            return self.answer(client, request, done);
        };
        let tx = self.tx.clone();
        self.runtime.spawn_blocking(move || {
            let stand = github::pull_requests(&task.project, &folder, &branch)
                .map(|list| github::stand(list, |_| true, |_| true).0);
            let known = stand.clone().ok();
            let (pr, waits) = match stand {
                Ok(Stand::Open { pr, .. }) => (Some(pr), true),
                Ok(Stand::Over { pr, .. }) => (Some(pr), false),
                Ok(Stand::Missing) => (None, false),
                Err(_) => (None, github::repository(&task.project).is_some()),
            };
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                let done = core.hand_in(&task.id, outcome, pr, waits);
                if let (Some(tab), Some(stand)) = (&task.agent, known) {
                    core.note_pull_request(tab, &stand);
                }
                core.answer(client, request, done);
            })));
        });
    }

    pub(super) fn hand_in(
        &mut self,
        id: &str,
        outcome: Outcome,
        pr: Option<Value>,
        waits: bool,
    ) -> Result<Value, String> {
        let t = self
            .task_mut(id)
            .filter(|t| matches!(t.state.as_str(), WORKING | NEEDS_YOU))
            .ok_or("This task is no longer open.")?;
        t.state = DONE.into();
        t.unread = pr.is_none() && t.helping.is_none();
        t.pull_request = pr;
        t.waits = waits;
        t.result = Some(outcome);
        t.question = None;
        t.changed = bus::now();
        self.save_tasks();
        Ok(json!("Handed in, the task is done. End your turn now."))
    }

    /// An agent asks the user one question; its task needs the user until the next turn.
    pub(super) fn ask_user(&mut self, client: u64, p: &Value) -> Result<Value, String> {
        let (i, _) = self.own_task(client, p)?;
        if self.tasks.list[i].helping.is_some() {
            return Err("A helper cannot ask the user: say what stops you in your result.".into());
        }
        let question = text(&p["question"], 1_000);
        if question.is_empty() {
            return Err("Ask one question.".into());
        }
        let options: Vec<String> = p["options"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|o| text(o, 200))
            .filter(|o| !o.is_empty())
            .collect();
        if options.len() > 3 {
            return Err("Offer at most three options.".into());
        }
        let asked = Question {
            text: question,
            options,
            kind: "question".into(),
            comment: Some(text(&p["comment"], 300)).filter(|c| !c.is_empty()),
        };
        let said = to_write(&asked);
        let t = &mut self.tasks.list[i];
        t.state = NEEDS_YOU.into();
        t.question = Some(asked);
        t.changed = bus::now();
        self.save_tasks();
        Ok(json!(said))
    }

    /// The turn of a task's agent started or ended: a new turn works on, and one that ended
    /// without a result is reminded once, then the task needs the user.
    pub(super) fn task_turn(&mut self, tab: &str, before: &str, after: &str) {
        let Some(id) = self.task_of(tab).map(|t| t.id.clone()) else {
            return;
        };
        self.keep_conversation(tab);
        let was = matches!(before, "working" | "asking");
        let last = (was && after == "idle")
            .then(|| self.bus.pane(tab)?.transcript)
            .flatten()
            .and_then(|t| crate::agent_cli::last_turn(Path::new(&t)).0);
        let Some(t) = self.task_mut(&id) else { return };
        let now = bus::now();
        if after == "working" && !was && t.state == NEEDS_YOU {
            t.state = WORKING.into();
            t.question = None;
        } else if was && after == "idle" && t.state == WORKING {
            if t.waits_for_helper() {
                return;
            } else if !t.reminded {
                t.reminded = true;
                t.changed = now;
                let remind = if t.helping.is_some() {
                    REMIND_HELPER
                } else {
                    REMIND
                };
                self.save_tasks();
                return self.tell_agent(tab, remind);
            } else {
                t.state = NEEDS_YOU.into();
                t.question = Some(Question {
                    text: "It ended without a result.".into(),
                    kind: "no result".into(),
                    ..Question::default()
                });
                t.last_answer = last;
            }
        } else {
            return;
        }
        t.changed = now;
        self.save_tasks();
    }

    /// A task whose agent was closed before it handed in is stopped.
    pub(super) fn task_agent_gone(&mut self, tab: &str) {
        let now = bus::now();
        let mut changed = false;
        for t in self.tasks.list.iter_mut().filter(|t| {
            t.agent.as_deref() == Some(tab) && matches!(t.state.as_str(), WORKING | NEEDS_YOU)
        }) {
            t.state = STOPPED.into();
            t.note = Some(match super::rework::wants_answer(t) {
                true => {
                    "Its agent was closed before you answered. With your answer a new one goes on."
                        .into()
                }
                false => "Its agent was closed before it handed in.".into(),
            });
            t.changed = now;
            changed = true;
        }
        if changed {
            self.save_tasks();
        }
    }
}

impl Core {
    pub(super) fn tell_agent(&mut self, to: &str, text: &str) {
        let message = Message {
            from: "shellrunner".into(),
            from_account: String::new(),
            from_folder: String::new(),
            text: text.into(),
            at: bus::now(),
            workspace: Some("shellrunner".into()),
            computer: None,
        };
        let _ = self.bus.send(to, &message);
    }
}

/// Drops the oldest finished tasks beyond `KEPT`. The record of a taken terminal stays as long as
/// its tab, as only it says that the workspace is the user's.
fn drop_old(list: &mut Vec<Task>, has_tab: impl Fn(&str) -> bool) {
    let over = list.len().saturating_sub(KEPT);
    let mut dropped = 0;
    list.retain(|t| {
        let taken = t.made_workspace && t.agent.as_deref().is_some_and(&has_tab);
        let old = dropped < over && !taken && !t.open() && !t.waits_for_merge() && t.tidy == 0;
        dropped += usize::from(old);
        !old
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasks_left_to_the_pull_request_watcher_are_done() {
        let asked = |kind: &str| Question {
            text: "?".into(),
            kind: kind.into(),
            ..Question::default()
        };
        let mut book = Book::default();
        for (state, kind) in [
            (CHECKING, None),
            (NEEDS_YOU, Some("pull request")),
            (NEEDS_YOU, Some("gh")),
            (NEEDS_YOU, Some("question")),
            (WORKING, None),
        ] {
            book.list.push(Task {
                state: state.into(),
                question: kind.map(asked),
                ..Task::default()
            });
        }
        let states: Vec<String> = Book::migrated(book)
            .list
            .into_iter()
            .map(|t| t.state)
            .collect();
        assert_eq!(states, [DONE, DONE, DONE, NEEDS_YOU, WORKING]);
    }

    #[test]
    fn a_question_is_written_out_with_its_options() {
        let mut q = Question {
            text: "Work or home inbox?".into(),
            options: vec!["work".into(), "home".into()],
            ..Question::default()
        };
        assert!(to_write(&q).contains("\n\nWork or home inbox?\n1. work\n2. home\n\n"));
        q.options.clear();
        assert!(to_write(&q).contains("\n\nWork or home inbox?\n\n"));
    }

    #[test]
    fn a_branch_is_named_after_the_title_and_the_task() {
        assert_eq!(branch_of("Snooze mails!", "T12"), "task/snooze-mails-t12");
        assert_eq!(branch_of("ÄÖÜ", "T1"), "task/t1");
        assert_eq!(
            branch_of("a very long title that goes on and on and on", "T3"),
            "task/a-very-long-title-that-goes-on-t3"
        );
    }

    #[test]
    fn only_a_very_long_title_is_cut_and_stays_findable() {
        for length in [40, 41, 54, 100] {
            let title = "x".repeat(length);
            assert_eq!(short_title(&title, TITLE), title);
        }
        let long = "Die Übersicht zeigt jetzt alle Größen an und prüft ".repeat(3);
        let long = long.trim();
        assert!(long.chars().count() > 150);
        let kept = short_title(long, TITLE);
        assert!(
            kept.chars().count() <= TITLE && kept.ends_with('…'),
            "{kept}"
        );
        assert!(long.starts_with(kept.trim_end_matches('…')), "{kept}");
        assert_eq!(
            long[kept.len() - '…'.len_utf8()..].chars().next(),
            Some(' ')
        );
        assert!(names(long, &kept) && names(&kept, &kept));
        assert!(names(&short_title(&kept, 60), &kept));
        assert!(
            names("die übersicht…", &kept) && !names("Die Übersicht", &kept) && !names("…", &kept)
        );
        for letter in ["👨‍👩‍👧‍👦", "🇩🇪", "👍🏽", "a\u{308}"] {
            let kept = short_title(&letter.repeat(150), TITLE);
            let start = kept.trim_end_matches('…');
            assert!(
                start.len().is_multiple_of(letter.len()) && !start.is_empty(),
                "{kept}"
            );
            assert!(kept.chars().count() <= TITLE);
        }
    }

    #[test]
    fn sentences_are_counted_at_their_end() {
        assert_eq!(sentences("One. Two! Three? Four.\nFive."), 5);
        assert_eq!(sentences("It works in 0.7.0 now"), 1);
        assert_eq!(sentences("A. B. C. D. E. F."), 6);
        assert_eq!(sentences("Wait..."), 1);
    }

    #[test]
    fn a_terminal_the_user_made_a_workspace_is_not_closed_with_its_task() {
        let task = |state: &str, closed: bool, made_workspace: bool| Task {
            state: state.into(),
            closed,
            made_workspace,
            ..Task::default()
        };
        assert!(task(DONE, false, false).agent_to_close());
        assert!(task(STOPPED, false, false).agent_to_close());
        assert!(!task(DONE, false, true).agent_to_close());
        assert!(!task(DONE, true, false).agent_to_close());
        assert!(!task(WORKING, false, false).agent_to_close());
        let waits = Task {
            waits: true,
            ..task(DONE, false, false)
        };
        assert!(!waits.agent_to_close() && waits.waits_for_merge());
        let taken = Task {
            waits: true,
            ..task(DONE, false, true)
        };
        assert!(!taken.waits_for_merge());
    }

    #[test]
    fn the_record_of_a_taken_terminal_stays_as_long_as_its_tab() {
        let task = |id: usize, tab: &str| Task {
            id: format!("T{id}"),
            state: DONE.into(),
            agent: Some(tab.into()),
            made_workspace: true,
            ..Task::default()
        };
        let mut list = vec![task(0, "open"), task(1, "gone")];
        list.extend((2..KEPT + 1).map(|id| task(id, "open")));
        drop_old(&mut list, |tab| tab == "open");
        assert_eq!(list.len(), KEPT);
        assert_eq!((list[0].id.as_str(), list[1].id.as_str()), ("T0", "T2"));
    }

    #[test]
    fn a_task_waits_for_its_helper_until_it_has_answered() {
        let task = |state: &str| Task {
            helper: Some(Sent {
                state: state.into(),
                ..Sent::default()
            }),
            ..Task::default()
        };
        assert!(task("starting").waits_for_helper());
        assert!(task("working").waits_for_helper());
        for over in ["done", "failed", "lost"] {
            assert!(!task(over).waits_for_helper(), "{over}");
        }
        assert!(!Task::default().waits_for_helper());
    }
}
