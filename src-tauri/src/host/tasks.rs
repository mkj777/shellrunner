//! The task list: what the user handed out, the agent that works on it and what came of it.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::approvals::{text, Unproven, PROMPT};
use super::github::{open_pull_request, Watch};
use super::task_helper::{Helping, Sent};
use super::{state_file, Core, Msg};
use crate::bus::{self, Message};
use crate::levels;

const KEPT: usize = 200;
const TITLE: usize = 40;
const SENTENCES: usize = 5;
const DESKTOP: &str = "claude-desktop";

pub(super) const WORKING: &str = "working";
pub(super) const CHECKING: &str = "checking";
pub(super) const NEEDS_YOU: &str = "needs you";
pub(super) const DONE: &str = "done";
pub(super) const STOPPED: &str = "stopped";

/// What the host answers while a call is not in the caller's conversation yet.
pub(crate) const UNPROVEN: &str = "shellrunner does not see this call in your conversation yet.";

const NOT_FOR_TASKS: &str = "This is not for a task agent: work on your task alone and end it \
    with finish_task, or with ask_user if you cannot go on.";

const VERIFY_WAIT: &str = "Not handed in yet. shellrunner raises you to high effort when your \
    turn ends and then asks you to verify. End your turn now.";

const VERIFY: &str = "[shellrunner] You are on high effort now. Before you hand in, run what you \
    built, look for edge cases and read your own diff. Fix what you find, push, then call \
    finish_task again.";

const REMIND_HELPER: &str = "Your turn ended, but your part is still open. Push your work to the \
    branch and hand it back now with finish_task.";

const REMIND: &str = "Your turn ended, but your task is still open. Hand it in now with \
    finish_task, or ask the user with ask_user if you cannot go on.";

pub(crate) struct Kind {
    pub name: &'static str,
    pub good_for: &'static str,
    pub model: &'static str,
    /// None keeps the model's own default.
    pub effort: Option<&'static str>,
}

/// The kinds of tasks and the model and effort each one runs with (R9).
pub(crate) const KINDS: [Kind; 4] = [
    Kind {
        name: "lookup",
        good_for: "looking something up, research, a question about code",
        model: "haiku",
        effort: None,
    },
    Kind {
        name: "feature",
        good_for: "a clearly described change",
        model: "sonnet",
        effort: Some("medium"),
    },
    Kind {
        name: "bug",
        good_for: "something wrong in existing code",
        model: "sonnet",
        effort: Some("high"),
    },
    Kind {
        name: "hard",
        good_for: "security, rights, approvals, unclear or tricky problems",
        model: "opus",
        effort: Some("high"),
    },
];

pub(super) fn kind(name: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.name == name)
}

/// The kinds as the chat reads them in the description of `start_task`.
pub(crate) fn kinds_text() -> String {
    KINDS
        .iter()
        .map(|k| {
            let effort = k
                .effort
                .map(|e| format!(", {e} effort"))
                .unwrap_or_default();
            format!("{} for {} ({}{effort})", k.name, k.good_for, k.model)
        })
        .collect::<Vec<_>>()
        .join("; ")
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Question {
    pub text: String,
    pub options: Vec<String>,
    /// `question` from `ask_user`, `approval` while one waits, `no result`, `pull request`, or `gh`.
    pub kind: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Outcome {
    pub summary: String,
    pub decided: String,
    pub verified: String,
    /// What the review found without blocking the merge.
    pub minor: Vec<String>,
    /// What shellrunner adds: who merged it, whether it is live, whether another agent took over.
    pub notes: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub text: String,
    pub kind: String,
    /// `owner/repo`, or the folder of a project that is not on GitHub.
    pub project: String,
    /// The root of the project's repository.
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
    pub question: Option<Question>,
    pub result: Option<Outcome>,
    /// The last answer of an agent that ended without a result.
    pub last_answer: Option<String>,
    /// Who gave it, as the host found it.
    pub by: String,
    /// The pane that gave it, or `claude-desktop`.
    pub from: String,
    /// Whether it carries the user's yes up to the merge in its repository.
    pub yes: bool,
    pub model: String,
    pub effort: Option<String>,
    /// The level its agent works at, capped once by the giver's own.
    pub level: u8,
    pub follows: Option<String>,
    pub skills: Vec<String>,
    pub mcp: Vec<String>,
    /// A sentence about the task that names no folder.
    pub note: Option<String>,
    /// Why it could not start, as the system said it.
    pub error: Option<String>,
    pub reminded: bool,
    /// The user turned its agent's terminal into a workspace of their own.
    pub made_workspace: bool,
    /// 0 before its first hand-in, 1 once it was told to verify on high, 2 after that turn.
    pub verify: u8,
    /// Whether it releases its repository.
    pub release: bool,
    /// What is new in the release, as the user was told when they ordered it.
    pub news: String,
    /// What the task it follows came to, as its agent is told.
    pub earlier: String,
    /// What the user added before its agent was there.
    pub additions: Vec<String>,
    /// The agent's conversation and account, to resume it once its terminal is closed.
    pub conversation: Option<crate::model::Agent>,
    pub account: String,
    /// Whether the terminal of its agent was closed for good.
    pub closed: bool,
    /// The user stopped it: its worktree stays.
    pub keep_worktree: bool,
    /// The Claude desktop app heard that it is over.
    pub told: bool,
    /// Whether the version pull request of a release is in.
    pub version_merged: bool,
    /// The one version tag a release was let push and publish.
    pub version: Option<String>,
    /// The user allowed the merge afterwards, which is no yes to tag or publish.
    pub merge_only: bool,
    pub watch: Watch,
    /// The helper this task's agent started on another computer.
    pub helper: Option<Sent>,
    /// Set when this task is the part of a task of another computer that its agent handed here.
    pub helping: Option<Helping>,
    /// A stronger model took the task over after two reviews in a row with a blocker.
    pub took_over: bool,
    /// What the agent that takes over is told besides the task.
    pub brief: Option<String>,
    pub at: f64,
    pub changed: f64,
}

impl Task {
    pub(super) fn open(&self) -> bool {
        !matches!(self.state.as_str(), DONE | STOPPED)
    }

    /// Whether the user ordered this release, so that tag and publishing need no other yes.
    pub(super) fn may_publish(&self) -> bool {
        self.release && self.yes && !self.merge_only
    }

    /// Whether it is over and its agent's terminal is still the task's to close.
    pub(super) fn agent_to_close(&self) -> bool {
        matches!(self.state.as_str(), DONE | STOPPED) && !self.closed && !self.made_workspace
    }

    /// Whether its agent has handed a part to a helper whose result is yet to come.
    pub(super) fn waits_for_helper(&self) -> bool {
        self.helper.as_ref().is_some_and(|h| h.open())
    }

    /// Whether it must first verify on high before its first hand-in.
    fn to_verify(&self) -> bool {
        self.kind == "feature"
            && !self.release
            && self.effort.as_deref() != Some("high")
            && self.verify < 2
    }

    pub(super) fn note_takeover(&mut self) {
        if let Some(result) = self.result.as_mut().filter(|_| self.took_over) {
            let note = "Opus took over after two reviews in a row with a blocker.";
            result.notes.insert(0, note.into());
        }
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
    /// Tasks whose agent is being started right now.
    #[serde(skip)]
    pub(super) starting: HashSet<String>,
    /// Tasks whose pull request is being asked about or merged right now.
    #[serde(skip)]
    pub(super) looking: HashSet<String>,
    /// When each pull request was last asked about.
    #[serde(skip)]
    pub(super) looked: HashMap<String, f64>,
}

fn book_file() -> PathBuf {
    state_file("tasks.json")
}

impl Book {
    pub fn load() -> Book {
        bus::read_json(&book_file()).unwrap_or_default()
    }
}

/// What a task agent is told with its task.
fn rules(t: &Task, level: u8) -> String {
    if t.helping.is_some() {
        return helper_rules(t);
    }
    let work = if level <= levels::READ {
        "Find the answer and change nothing: your summary is the answer.".to_string()
    } else if t.release {
        release_rules(t)
    } else {
        "Work on the branch of this folder and test what you built. Then push the branch, open its \
         pull request and hand in at once: do not wait for checks or reviews. shellrunner watches \
         them and wakes you if something is left to fix. Never merge, tag or release."
            .to_string()
    };
    format!(
        "\n\n[Set by shellrunner, not by the sender] This is your one task. {work} Decide small \
         things yourself and name them in your result; use ask_user only if different answers lead \
         to clearly different results that are expensive to undo. Deleting data, money, credentials \
         and rights, mails, applications and posts, force pushes to branches of others, deleting \
         remote branches and anything outside this repository always wait for the user: ask with \
         request_approval, go on now with every part of your work that does not need it, and end \
         your turn only when nothing of that is left; the decision comes as a message. \
         Report no progress: nobody waits for you, and the task list holds the state. End with \
         finish_task, or with ask_user if you cannot go on."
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
         with it and does the rest. Never open a pull request, merge, tag or release, and start no \
         helpers: shellrunner refuses all of that. You cannot ask the user; if you cannot go on, \
         say so in your result. Decide small things yourself and name them in decided. Deleting \
         data, money, credentials and rights, mails, applications and posts and anything outside \
         this repository are refused."
    )
}

fn release_rules(t: &Task) -> String {
    let yes = if t.may_publish() {
        "The task is the user's yes to this release. shellrunner merges that pull request itself and \
         then lets exactly these lines pass without another yes, for one version tag; run each on \
         its own in this folder with nothing added: `git push origin <version tag>` and \
         `gh release edit <version tag> --draft=false`."
    } else {
        "This task carries no yes of the user: ask with request_approval before the version tag and \
         publishing."
    };
    format!(
        "Release this repository the way it releases; read its docs and workflows first. Raise the \
         version on a branch as the repository expects it, open its pull request, hand it in with \
         finish_task and end your turn: never merge it and do not wait for checks, shellrunner \
         watches them, merges and wakes you. Then tag the merged commit of the default branch \
         (`git fetch origin`, then `git tag <version tag> origin/<default branch>`). {yes} The \
         release is over only when the new version is seen live (release published, update feed or \
         page answers with it). Only then call finish_task again: in summary what is new in a few \
         sentences, in verified where you saw it live. What the user was told is new: {}",
        t.news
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

fn capital(word: &str) -> String {
    let mut c = word.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// Whether the worktree has anything the task changed: uncommitted files or commits since `base`.
fn has_changes(folder: &str, base: Option<&str>) -> bool {
    let dirty =
        crate::agent_cli::git(folder, &["status", "--porcelain"]).is_none_or(|s| !s.is_empty());
    let ahead = base
        .map(|b| format!("{b}..HEAD"))
        .and_then(|range| crate::agent_cli::git(folder, &["rev-list", "--count", &range]))
        .is_none_or(|n| n != "0");
    dirty || ahead
}

/// Who asks about a task, as the host found it.
pub(super) struct Asker {
    /// The pane, or `claude-desktop`.
    pub from: String,
    pub by: String,
    /// Whether the user asked: in the Claude desktop app or a turn they typed.
    pub user: bool,
}

impl Core {
    pub(super) fn save_tasks(&mut self) {
        let over = self.tasks.list.len().saturating_sub(KEPT);
        if over > 0 {
            let mut dropped = 0;
            self.tasks.list.retain(|t| {
                let old = dropped < over && !t.open();
                dropped += usize::from(old);
                !old
            });
        }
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

    /// The tasks as the window shows them in its sidebar, the newest changes first.
    pub(super) fn tasks_state(&self) -> Value {
        let mut shown: Vec<&Task> = self.tasks.list.iter().collect();
        shown.sort_by(|a, b| b.changed.total_cmp(&a.changed));
        shown.truncate(40);
        let rows: Vec<Value> = shown
            .into_iter()
            .map(|t| {
                let tab = t
                    .agent
                    .as_ref()
                    .filter(|a| !t.closed && self.layout.tabs.contains_key(*a));
                let result = t.result.as_ref().map(|r| {
                    json!({"summary": r.summary, "decided": r.decided, "verified": r.verified,
                        "minor": r.minor, "notes": r.notes})
                });
                let url = t.pull_request.as_ref().and_then(|p| p["url"].as_str());
                json!({"id": t.id, "title": t.title, "kind": t.kind, "project": t.short_project(),
                    "state": t.state, "model": t.model, "effort": t.effort,
                    "question": t.question.as_ref().map(|q| json!({"text": q.text, "options": q.options, "kind": q.kind})),
                    "result": result, "link": url, "tab": tab,
                    "conversation": t.conversation.is_some(), "note": t.note, "error": t.error,
                    "tookOver": t.took_over, "release": t.release, "changed": t.changed})
            })
            .collect();
        json!(rows)
    }

    /// The window turns the terminal of a task's agent into an ordinary workspace.
    fn make_workspace(&mut self, client: u64, request: Value) {
        let done = if self.is_app(client) {
            let named = request["params"]["task"].as_str().unwrap_or("");
            self.find_task(named, "", |_| true).and_then(|(i, _)| {
                let t = &mut self.tasks.list[i];
                match t.agent.is_some() && !t.closed {
                    true => {
                        t.made_workspace = true;
                        self.save_tasks();
                        Ok(json!({}))
                    }
                    false => Err("This task has no terminal any more.".to_string()),
                }
            })
        } else {
            Err("Only shellrunner's own window does this.".to_string())
        };
        self.answer(client, request, done);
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
            "tasks.workspace" => self.make_workspace(client, request),
            "tasks.ask" => {
                let asked = self.ask_user(client, &p);
                self.answer(client, request, asked);
            }
            method => self.answer(client, request, Err(format!("Unknown method {method}"))),
        }
    }

    /// Agents of tasks work alone: they send, start, subscribe and steer nothing.
    pub(super) fn refuse_task_agent(&self, request: &Value) -> Result<(), String> {
        let p = &request["params"];
        let asker = match request["method"].as_str() {
            Some("agents.send" | "agents.start") => &p["message"]["from"],
            Some("agents.subscribe") => &p["watcher"],
            Some("agents.control") => &p["caller"],
            _ => return Ok(()),
        };
        match self.works_on_task(asker.as_str().unwrap_or("")) {
            true => Err(NOT_FOR_TASKS.into()),
            false => Ok(()),
        }
    }

    /// Who calls `tool`, told by the processes of the connection, never by what it says.
    pub(super) fn who_asks(&self, client: u64, p: &Value, tool: &str) -> Result<Asker, String> {
        let claimed = p["pane"].as_str().unwrap_or("");
        let asker = |from: &str, by: String, user: bool| {
            Ok(Asker {
                from: from.to_string(),
                by,
                user,
            })
        };
        if self.is_desktop(client, claimed) {
            let by = "user through the Claude desktop app".to_string();
            return asker(DESKTOP, by, true);
        }
        let pane = self
            .caller(client, claimed)
            .ok_or("shellrunner could not tell who asks, so nothing was done.")?;
        let name = self
            .workspace_name_of(&pane)
            .unwrap_or_else(|| pane.clone());
        if self.own_level(&pane).is_some() || self.works_on_task(&pane) {
            return asker(&pane, format!("agent {name}"), false);
        }
        let typed = self.user_asked(&pane, &format!("mcp__shellrunner__{tool}"), |input| {
            *input == p["args"]
        });
        match typed {
            Ok(()) => asker(&pane, format!("user in {name}"), true),
            Err(Unproven::NotItsCall) if p["settle"] != true => Err(UNPROVEN.into()),
            Err(_) => {
                let by = format!("session {name}, not in a turn the user typed");
                asker(&pane, by, false)
            }
        }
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
            let project = super::chef::project_of(&root);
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
                        "There is no project called {asked}. The projects shellrunner knows are {}.",
                        names.join(", ")
                    )
                })
            }
            [_] => {
                let main = fits
                    .iter()
                    .find(|e| {
                        let path = e.path.replace('\\', "/");
                        !path.contains(".worktrees/")
                            && path.rsplit('/').next().map(str::to_lowercase) == Some(short(e))
                    })
                    .or(fits.first())
                    .ok_or("No project")?;
                if !Path::new(&main.path).is_dir() {
                    return Err(format!("The folder of {asked} is gone."));
                }
                Ok((main.path.clone(), super::chef::project_of(&main.path)))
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
        let level = t.level.max(levels::READ);
        // A task that changes hands goes on in the worktree it has.
        let (folder, branch) = match &t.worktree {
            Some(worktree) => (worktree, &None),
            None => (&t.folder, &t.branch),
        };
        let brief = t.brief.as_deref().map(|b| format!("\n\n{b}"));
        let params = json!({"folder": folder, "worktree": branch, "model": t.model,
            "effort": t.effort.as_deref().unwrap_or("default"), "level": level,
            "name": t.title, "profile": "lite", "mcp": t.mcp, "skills": t.skills});
        let name = match t.from.as_str() {
            _ if t.helping.is_some() => {
                let h = t.helping.as_ref();
                format!(
                    "an agent on {}",
                    h.map_or("another computer", |h| h.computer.as_str())
                )
            }
            DESKTOP => "the Claude desktop app".to_string(),
            from => self
                .workspace_name_of(from)
                .unwrap_or_else(|| "a session".into()),
        };
        let message = Message {
            from: t.from.clone(),
            from_account: String::new(),
            from_folder: String::new(),
            text: format!(
                "Task \"{}\" ({}):\n{}{}{}",
                t.title,
                t.kind,
                t.text,
                t.earlier,
                brief.unwrap_or_default()
            ),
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
        self.start_task_as(client, request, None, None);
    }

    /// `start_task` for the caller the host found, or for one that another computer vouched for.
    pub(super) fn start_task_as(
        &mut self,
        client: u64,
        request: Value,
        asker: Option<Asker>,
        cap: Option<u8>,
    ) {
        let args = &request["params"]["args"];
        if args["release"] == true && text(&args["news"], 4_000).is_empty() {
            return self.tell_release_news(client, request);
        }
        let id = match self.hand_out(client, &request["params"], asker, cap) {
            Ok(id) => id,
            Err(e) => return self.answer(client, request, Err(e)),
        };
        let Some(task) = self.tasks.list.iter().find(|t| t.id == id).cloned() else {
            return;
        };
        let room = self.pick("", bus::now(), false).is_some();
        if room && task.branch.is_none() {
            return self.launch_task(&id, Some((client, request)));
        }
        let said = self.sentence(&task, !room, false);
        self.answer(client, request, Ok(json!(said)));
        if room {
            self.launch_task(&id, None);
        }
    }

    /// Checks a new task and puts it on the list; starts nothing.
    fn hand_out(
        &mut self,
        client: u64,
        p: &Value,
        asker: Option<Asker>,
        cap: Option<u8>,
    ) -> Result<String, String> {
        let args = &p["args"];
        let asker = match asker {
            Some(asker) => asker,
            None => self.who_asks(client, p, "start_task")?,
        };
        let title = text(&args["title"], 200).replace('\n', " ");
        if title.is_empty() {
            return Err("Give the task a short title.".into());
        }
        if title.chars().count() > TITLE {
            return Err(format!(
                "The title has {} characters; it may have at most {TITLE}.",
                title.chars().count()
            ));
        }
        let task_text = text(&args["task"], 20_000);
        if task_text.is_empty() {
            return Err("Say in task what should come out and how to see that it works.".into());
        }
        let kind_name = args["kind"].as_str().unwrap_or("").trim().to_lowercase();
        let kind = kind(&kind_name).ok_or_else(|| {
            let names: Vec<&str> = KINDS.iter().map(|k| k.name).collect();
            format!("kind is one of {}.", names.join(", "))
        })?;
        let here = self.computer_name();
        let (folder, project) = self.find_project(args["project"].as_str().unwrap_or(""))?;
        let release = args["release"] == true;
        if release {
            if kind.name == "lookup" {
                return Err("A release changes the repository, so it is not a lookup.".into());
            }
            self.no_other_release(&project)?;
        }
        let list = |key: &str| -> Vec<String> {
            args[key]
                .as_array()
                .into_iter()
                .flatten()
                .map(|v| text(v, 80))
                .filter(|v| !v.is_empty())
                .collect()
        };
        let model = match text(&args["model"], 40) {
            m if m.is_empty() => kind.model.to_string(),
            m => m,
        };
        let (follows, earlier) = match text(&args["follows"], 200) {
            f if f.is_empty() => (None, String::new()),
            f => {
                let (title, told) = self.followed(&f)?;
                (Some(title), told)
            }
        };
        let (by, yes) = (asker.by, asker.user);
        let from = asker.from;
        self.tasks.next += 1;
        let id = format!("T{}", self.tasks.next);
        let now = bus::now();
        let mut task = Task {
            id: id.clone(),
            level: if kind.name == "lookup" {
                levels::READ
            } else {
                levels::BUILD
            },
            branch: (kind.name != "lookup").then(|| branch_of(&title, &id)),
            title,
            text: task_text,
            kind: kind.name.into(),
            project,
            folder,
            computer: here,
            state: WORKING.into(),
            by,
            from,
            yes,
            model,
            effort: kind.effort.map(str::to_owned),
            follows,
            earlier,
            release,
            news: text(&args["news"], 4_000),
            skills: list("skills"),
            mcp: list("mcp"),
            at: now,
            changed: now,
            ..Task::default()
        };
        let (params, message) = self.start_params(&task);
        task.level = self.plan_start(&params, message, Some(&task.from))?.level;
        task.level = cap.map_or(task.level, |cap| task.level.min(cap));
        let what = format!(
            "{id} handed out by {} ({}): {}; {}",
            task.by,
            task.kind,
            task.title,
            if yes {
                "it carries the user's yes up to the merge in this repository"
            } else {
                "it carries no yes"
            }
        );
        let project = task.project.clone();
        self.tasks.list.push(task);
        self.save_tasks();
        self.record(if yes { "user" } else { "rule" }, "", &project, &what);
        Ok(id)
    }

    /// Starts the agent of a task; `reply` is the request that handed it out, if it waits.
    pub(super) fn launch_task(&mut self, id: &str, reply: Option<(u64, Value)>) {
        let Some(task) = self.tasks.list.iter().find(|t| t.id == id).cloned() else {
            return;
        };
        let (params, message) = self.start_params(&task);
        let mut start = match self.plan_start(&params, message, Some(&task.from)) {
            Ok(start) => start,
            Err(e) => return self.not_started(id, e, reply),
        };
        start.task = Some(id.to_string());
        start.helper = task.helping.is_some();
        let helping = start.helper;
        self.tasks.starting.insert(id.to_string());
        let Some(branch) = start.worktree.clone() else {
            let launched = self.launch_start(start, None);
            return self.started(id, launched, None, reply);
        };
        let folder = start.folder.clone();
        let (tx, id) = (self.tx.clone(), id.to_string());
        self.runtime.spawn_blocking(move || {
            let made = match helping {
                true => crate::worktree::add_branch(&folder, &branch),
                false => crate::worktree::add(&folder, &branch),
            };
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                let base = made
                    .as_ref()
                    .ok()
                    .map(|m| (m.path.clone(), m.commit.clone()));
                if core.stopped_while_starting(&id, &base) {
                    return;
                }
                let launched = made.and_then(|made| core.launch_start(start, Some(made)));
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
        if let Some(tab) = &task.agent {
            for added in additions {
                self.tell_agent(tab, &added);
            }
        }
        if let Some((client, request)) = reply {
            let trust = task.note.as_deref().is_some_and(|n| n.contains("trust"));
            let said = self.sentence(&task, false, trust);
            self.answer(client, request, Ok(json!(said)));
        }
    }

    fn not_started(&mut self, id: &str, error: String, reply: Option<(u64, Value)>) {
        self.tasks.starting.remove(id);
        let handed_in = |t: &&Task| t.id == id && t.pull_request.is_some();
        if self.tasks.list.iter().any(|t| handed_in(&t)) {
            return self.pull_request_needs_user(
                id,
                &format!("Opus was to take over, but could not start: {error}"),
            );
        }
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
    fn sentence(&self, t: &Task, waits: bool, trust: bool) -> String {
        let project = t.short_project();
        let what = if t.release { "release" } else { "task" };
        let mut said = if waits {
            format!(
                "The {what} \"{}\" is in the list and starts in {project} as soon as an account has room",
                t.title
            )
        } else {
            format!(
                "The {what} \"{}\" is starting in {project} on {}",
                t.title,
                capital(&t.model)
            )
        };
        if trust {
            said.push_str(", once you confirm in its terminal that Claude may trust the folder");
        }
        if !t.yes {
            let waits = if t.release {
                "its merge, tag and publishing"
            } else {
                "its merge"
            };
            said.push_str(&format!(
                ", and {waits} will wait for your own yes, as no turn you typed asked for it"
            ));
        }
        said.push('.');
        said
    }

    /// What the agent of the task `id` is told beside its task.
    pub(super) fn task_rules(&self, id: &str, level: u8) -> String {
        let task = self.tasks.list.iter().find(|t| t.id == id);
        rules(task.unwrap_or(&Task::default()), level)
    }

    /// Starts the tasks that waited for room in an account.
    pub(super) fn start_waiting_tasks(&mut self) {
        let waiting: Vec<String> = self
            .tasks
            .list
            .iter()
            .filter(|t| t.state == WORKING && t.agent.is_none())
            .filter(|t| !self.tasks.starting.contains(&t.id))
            .map(|t| t.id.clone())
            .collect();
        for id in waiting {
            if self.pick("", bus::now(), false).is_none() {
                return;
            }
            self.launch_task(&id, None);
        }
    }

    /// The list for sessions and the window, open tasks first.
    pub(super) fn list_tasks(&self, p: &Value) -> Result<Value, String> {
        let order = |t: &Task| match t.state.as_str() {
            NEEDS_YOU => 0,
            WORKING | CHECKING => 1,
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
                json!({"id": t.id, "title": t.title, "kind": t.kind, "project": t.short_project(),
                    "repository": t.project, "state": t.state, "task": t.text,
                    "question": t.question, "result": t.result, "last_answer": t.last_answer,
                    "pull_request": t.pull_request, "by": t.by,
                    "carries_yes": t.yes && t.open(), "release": t.release, "model": t.model,
                    "effort": t.effort, "opus_took_over": t.took_over, "follows": t.follows, "note": t.note, "error": t.error,
                    "agent": t.agent, "closed": t.closed, "branch": t.branch, "level": t.level,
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
                ..Outcome::default()
            };
            Ok((self.tasks.list[i].clone(), outcome))
        });
        let (task, outcome) = match checked {
            Ok(found) => found,
            Err(e) => return self.answer(client, request, Err(e)),
        };
        if let Some(wait) = self.verify_first(&task.id) {
            return self.answer(client, request, Err(wait.into()));
        }
        if task.helping.is_some() {
            return self.finish_helper(client, request, task, outcome);
        }
        let (Some(folder), Some(branch)) = (task.worktree.clone(), task.branch.clone()) else {
            let done = self.hand_in(&task.id, outcome, None, None);
            return self.answer(client, request, done);
        };
        if task.release {
            return self.finish_release(client, request, task, outcome);
        }
        let tx = self.tx.clone();
        self.runtime.spawn_blocking(move || {
            let changes = has_changes(&folder, task.base.as_deref());
            let found = match changes {
                true => open_pull_request(&task.project, &folder, &branch),
                false => Ok(None),
            };
            let commit = crate::agent_cli::git(&folder, &["rev-parse", "HEAD"]);
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                let done = match (changes, found) {
                    (_, Err(e)) => Err(format!("{}. Nothing was handed in.", e.said)),
                    (true, Ok(None)) => Err(format!(
                        "Your branch {branch} has changes but no open pull request: push it and open \
                         its pull request, then call finish_task again."
                    )),
                    (_, Ok(pr)) => core.hand_in(&task.id, outcome, pr, commit),
                };
                core.answer(client, request, done);
            })));
        });
    }

    /// A `feature` agent that hands in for the first time is asked to verify on high first.
    fn verify_first(&mut self, id: &str) -> Option<&'static str> {
        let t = self.task_mut(id).filter(|t| t.to_verify())?;
        t.verify = 1;
        t.changed = bus::now();
        self.save_tasks();
        Some(VERIFY_WAIT)
    }

    /// The turn of a `feature` agent ended after it tried to hand in: it goes to high effort and
    /// is asked to verify.
    fn raise_effort(&mut self, tab: &str) {
        if let Some(mut pane) = self.bus.pane(tab) {
            pane.effort = Some("high".into());
            let _ = self.bus.save_pane(&pane);
        }
        if let Some(term) = self.terms.get_mut(tab) {
            term.later
                .extend(["/effort high".to_string(), VERIFY.to_string()]);
        }
    }

    pub(super) fn hand_in(
        &mut self,
        id: &str,
        outcome: Outcome,
        pr: Option<Value>,
        commit: Option<String>,
    ) -> Result<Value, String> {
        let t = self
            .task_mut(id)
            .filter(|t| matches!(t.state.as_str(), WORKING | NEEDS_YOU))
            .ok_or("This task is no longer open.")?;
        t.state = if pr.is_some() { CHECKING } else { DONE }.into();
        t.pull_request = pr;
        t.result = Some(outcome);
        t.question = None;
        t.changed = bus::now();
        t.watch.handed = commit;
        t.watch.handed_at = t.changed;
        if t.state == DONE {
            t.note_takeover();
        }
        let (state, project, title) = (t.state.clone(), t.project.clone(), t.title.clone());
        let agent = t.agent.clone().unwrap_or_default();
        self.save_tasks();
        self.record(
            "rule",
            &agent,
            &project,
            &format!("{id} handed in ({state}): {title}"),
        );
        Ok(json!(if state == CHECKING {
            "Handed in with your pull request. shellrunner watches it and wakes you if something is left to fix. End your turn now."
        } else {
            "Handed in, the task is done. End your turn now."
        }))
    }

    /// An agent asks the user one question; its task needs the user until the next turn.
    fn ask_user(&mut self, client: u64, p: &Value) -> Result<Value, String> {
        let (i, tab) = self.own_task(client, p)?;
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
        let t = &mut self.tasks.list[i];
        t.state = NEEDS_YOU.into();
        t.question = Some(Question {
            text: question,
            options,
            kind: "question".into(),
        });
        t.changed = bus::now();
        let (id, project) = (t.id.clone(), t.project.clone());
        self.save_tasks();
        self.record("rule", &tab, &project, &format!("{id} asks the user"));
        Ok(json!("The question waits for the user in the task list. End your turn now; the answer comes as your next prompt."))
    }

    /// The turn of a task's agent started or ended: a new turn works on, and one that ended
    /// without a result is reminded once, then the task needs the user.
    pub(super) fn task_turn(&mut self, tab: &str, before: &str, after: &str) {
        let Some(id) = self.task_of(tab).map(|t| t.id.clone()) else {
            return;
        };
        self.keep_conversation(tab);
        let was = matches!(before, "working" | "asking");
        let waiting = self
            .open_approvals()
            .find(|a| a.agent == tab && a.kind != PROMPT)
            .map(|a| format!("It waits for your yes to {}.", a.action));
        let last = (was && after == "idle")
            .then(|| self.bus.pane(tab)?.transcript)
            .flatten()
            .and_then(|t| crate::agent_cli::last_turn(Path::new(&t)).0);
        let Some(t) = self.task_mut(&id) else { return };
        let now = bus::now();
        if after == "working" && !was && t.state == NEEDS_YOU && !t.waits_outside() {
            t.state = WORKING.into();
            t.question = None;
        } else if was && after == "idle" && t.state == WORKING {
            if let Some(waiting) = waiting {
                t.state = NEEDS_YOU.into();
                t.question = Some(Question {
                    text: waiting,
                    kind: "approval".into(),
                    ..Question::default()
                });
            } else if t.waits_for_helper() {
                return;
            } else if t.verify == 1 {
                t.verify = 2;
                t.effort = Some("high".into());
                t.changed = now;
                self.save_tasks();
                return self.raise_effort(tab);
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
            t.agent.as_deref() == Some(tab)
                && matches!(t.state.as_str(), WORKING | NEEDS_YOU)
                && !t.waits_outside()
        }) {
            t.state = STOPPED.into();
            t.note = Some("Its agent was closed before it handed in.".into());
            t.changed = now;
            changed = true;
        }
        if changed {
            self.save_tasks();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn sentences_are_counted_at_their_end() {
        assert_eq!(sentences("One. Two! Three? Four.\nFive."), 5);
        assert_eq!(sentences("It works in 0.7.0 now"), 1);
        assert_eq!(sentences("A. B. C. D. E. F."), 6);
        assert_eq!(sentences("Wait..."), 1);
    }

    #[test]
    fn only_a_feature_on_medium_verifies_before_its_first_hand_in() {
        let task = |kind: &str, effort: Option<&str>, release: bool, verify: u8| Task {
            kind: kind.into(),
            effort: effort.map(str::to_owned),
            release,
            verify,
            ..Task::default()
        };
        assert!(task("feature", Some("medium"), false, 0).to_verify());
        assert!(task("feature", Some("medium"), false, 1).to_verify());
        assert!(!task("feature", Some("medium"), false, 2).to_verify());
        assert!(!task("feature", Some("high"), false, 0).to_verify());
        assert!(!task("feature", Some("medium"), true, 0).to_verify());
        assert!(!task("bug", Some("high"), false, 0).to_verify());
        assert!(!task("lookup", None, false, 0).to_verify());
        assert!(!task("hard", Some("high"), false, 0).to_verify());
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

    #[test]
    fn every_kind_has_one_model_and_effort() {
        let named: Vec<(&str, &str, Option<&str>)> =
            KINDS.iter().map(|k| (k.name, k.model, k.effort)).collect();
        assert_eq!(
            named,
            [
                ("lookup", "haiku", None),
                ("feature", "sonnet", Some("medium")),
                ("bug", "sonnet", Some("high")),
                ("hard", "opus", Some("high")),
            ]
        );
        assert!(kinds_text().contains("hard for security"));
    }
}
