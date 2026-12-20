//! Work across computers: a task handed to another computer, and the one helper that a task agent
//! starts there for a part of its task. A helper is a task of that computer; its result is sent
//! back once and wakes the agent that started it.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

use super::approvals::text;
use super::tasks::{Asker, Outcome, Task, DONE, NEEDS_YOU, STOPPED, WORKING};
use super::{Core, Msg};
use crate::bus;
use crate::levels::{BUILD, READ};

pub(super) const HELPER: &str = "helper";
pub(super) const HELPER_MODEL: &str = "sonnet";
pub(super) const HELPER_EFFORT: &str = "medium";

/// Starts the answer of a computer that knows no such helper, which no retry changes.
const NO_HELPER: &str = "No helper";

const STARTING: &str = "starting";
const FAILED: &str = "failed";
const LOST: &str = "lost";

/// How long the computer of a helper may be out of reach before its agent is told.
const LOST_AFTER: f64 = 600.0;
/// How long a helper's result is tried to be sent before it is given up.
const SEND_FOR: f64 = 6.0 * 3600.0;
/// How long a helper may work before its agent is told that no result is expected.
const WORKS_FOR: f64 = 8.0 * 3600.0;
/// How long the other computer may take to take a helper or a task.
const ANSWER_WITHIN: Duration = Duration::from_secs(25);

/// The helper that a task agent started on another computer.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Sent {
    /// What the user calls that computer.
    pub computer: String,
    /// Its id in the group.
    pub peer: String,
    /// The helper's task there.
    pub task: String,
    /// `starting`, `working`, `done`, `failed` or `lost`.
    pub state: String,
    pub branch: String,
    pub at: f64,
    /// Since when its computer is out of reach, not kept across a restart.
    #[serde(skip)]
    pub unreachable_since: Option<f64>,
}

impl Sent {
    pub(super) fn open(&self) -> bool {
        matches!(self.state.as_str(), STARTING | WORKING)
    }
}

/// The part of a task that a task agent of another computer handed to this one.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Helping {
    /// The computer the agent runs on, by its id in the group.
    pub peer: String,
    pub computer: String,
    /// The task of that agent there.
    pub task: String,
    /// Whether the result reached that computer.
    pub delivered: bool,
    /// When its result was last sent, not kept across a restart.
    #[serde(skip)]
    pub last_try: f64,
}

/// What `start_helper` needs once the task agent and its task are checked.
struct Plan {
    id: String,
    title: String,
    project: String,
    folder: String,
    branch: String,
    work: String,
    level: u8,
    name: String,
    peer: String,
    link: crate::peers::Handle,
}

/// The level a helper gets: never more than the task it helps, as its computer says it; one that
/// says none gives none.
fn helper_level(p: &Value) -> u8 {
    let build = p["level"].as_u64() == Some(BUILD.into());
    if build {
        BUILD
    } else {
        READ
    }
}

fn valid_branch(branch: &str) -> bool {
    !branch.is_empty()
        && branch.len() <= 200
        && !branch.starts_with(['-', '/'])
        && !branch.contains("..")
        && branch
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '/'))
}

/// What the agent that started a helper is told when the helper is over.
fn wake_text(sent: &Sent, state: &str, p: &Value) -> String {
    let said = |key: &str| text(&p[key], 4_000);
    let (computer, branch) = (&sent.computer, &sent.branch);
    match state {
        DONE => format!(
            "[shellrunner] Your helper on {computer} handed its part back. Result: {} Decided: {} \
             Checked: {} It worked on {branch}: run `git pull` in your worktree to get what it \
             pushed. Go on with your task.",
            said("summary"),
            said("decided"),
            said("verified"),
        ),
        _ => format!(
            "[shellrunner] Your helper on {computer} could not finish: {} Go on without it, or \
             ask the user with ask_user. Anything it pushed to {branch} is on origin.",
            said("summary"),
        ),
    }
}

impl Core {
    /// The id of the computer of the group that the user calls `name`.
    pub(super) fn peer_named(&self, name: &str) -> Option<String> {
        let group = &self.devices.group;
        group
            .members
            .iter()
            .filter(|m| m.id != group.me && m.computer())
            .map(|m| m.id.clone())
            .find(|id| self.member_name(id).eq_ignore_ascii_case(name.trim()))
    }

    /// The other computers by name, for a message that says which ones there are.
    fn computer_names(&self) -> String {
        let group = &self.devices.group;
        let names: Vec<String> = group
            .members
            .iter()
            .filter(|m| m.id != group.me && m.computer())
            .map(|m| self.member_name(&m.id))
            .collect();
        match names.is_empty() {
            true => "There is no other computer in the group.".into(),
            false => format!("The other computers are {}.", names.join(", ")),
        }
    }

    /// The link to the computer `name`, or why there is none.
    pub(super) fn link_to(&self, name: &str) -> Result<(String, crate::peers::Handle), String> {
        if name.eq_ignore_ascii_case(&self.computer_name()) {
            return Err("That is this computer.".into());
        }
        let peer = self
            .peer_named(name)
            .ok_or_else(|| format!("There is no computer {name:?}. {}", self.computer_names()))?;
        self.online_links()
            .into_iter()
            .find(|(id, _)| *id == peer)
            .ok_or_else(|| {
                let why = self
                    .peers
                    .get(&peer)
                    .and_then(|p| p.error())
                    .map(|e| format!(" ({e})"))
                    .unwrap_or_default();
                format!("{name} is not reachable right now{why}.")
            })
    }

    /// The computer of the group behind `client`, by its id and the name the user gave it.
    fn computer_behind(&self, client: u64) -> Result<(String, String), String> {
        if !self.is_computer(client) {
            return Err("Only computers of the group may ask".into());
        }
        let id = self
            .clients
            .get(&client)
            .and_then(|c| c.device.clone())
            .ok_or("Unknown computer")?;
        let name = self.member_name(&id);
        Ok((id, name))
    }

    /// The same for a computer whose agents may ask something of this one.
    fn sender_of(&self, client: u64) -> Result<(String, String), String> {
        self.lets_in(client)?;
        self.computer_behind(client)
    }

    /// Hands a task to the other computer `target`, which hands it out there like any other.
    pub(super) fn forward_task(&mut self, client: u64, request: Value, target: &str) {
        let p = request["params"].clone();
        let sent = self
            .who_asks(client, &p, "start_task")
            .and_then(|asker| Ok((asker, self.link_to(target)?)));
        let (asker, (peer, link)) = match sent {
            Ok(found) => found,
            Err(e) => return self.answer(client, request, Err(e)),
        };
        let mut args = p["args"].clone();
        args["computer"] = json!("");
        if let Ok((_, project)) = self.find_project(args["project"].as_str().unwrap_or("")) {
            args["project"] = json!(project);
        }
        let here = self.computer_name();
        let by = format!("{} on {here}", asker.by);
        let level = self.own_level(&asker.from);
        let answer = link.request(
            "peer.task",
            json!({"args": args, "from": asker.from, "by": by, "yes": asker.user,
                "level": level}),
        );
        let (tx, name) = (self.tx.clone(), self.member_name(&peer));
        self.runtime.spawn(async move {
            let result = tokio::time::timeout(ANSWER_WITHIN, answer)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_else(|| Err(format!("{name} did not answer")))
                .map_err(|e| format!("{name}: {e}"));
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.answer(client, request, result);
            })));
        });
    }

    /// A task of another computer's user, handed out here as that computer's host found it.
    pub(super) fn task_for_peer(&mut self, client: u64, mut request: Value) {
        let params = request["params"].clone();
        let sender = self.sender_of(client).and_then(|(id, _)| {
            let from = text(&params["from"], 80);
            if !bus::valid_id(&from) && from != "claude-desktop" {
                return Err("No sender".to_string());
            }
            Ok(Asker {
                from: format!("@{id}/{from}"),
                by: text(&params["by"], 200).replace('\n', " "),
                user: params["yes"] == true,
            })
        });
        let asker = match sender {
            Ok(asker) => asker,
            Err(e) => return self.answer(client, request, Err(e)),
        };
        let mut args = params["args"].clone();
        args["computer"] = json!("");
        request["params"] = json!({"args": args});
        let cap = params["level"]
            .as_u64()
            .filter(|n| (1..=2).contains(n))
            .map(|n| n as u8);
        self.start_task_as(client, request, Some(asker), cap);
    }

    /// The helper the agent of a task starts on another computer.
    pub(super) fn start_helper(&mut self, client: u64, request: Value) {
        let p = request["params"].clone();
        let plan = self
            .own_task_index(client, &p)
            .and_then(|i| self.plan_helper(i, &p));
        let plan = match plan {
            Ok(plan) => plan,
            Err(e) => return self.answer(client, request, Err(e)),
        };
        let Plan {
            id,
            title,
            project,
            folder,
            branch,
            work,
            level,
            name,
            peer,
            link,
        } = plan;
        if let Some(t) = self.task_mut(&id) {
            t.helper = Some(Sent {
                computer: name.clone(),
                peer: peer.clone(),
                state: STARTING.into(),
                branch: branch.clone(),
                at: bus::now(),
                ..Sent::default()
            });
        }
        self.save_tasks();
        let (tx, here) = (self.tx.clone(), self.computer_name());
        let params = json!({"task": id, "title": title, "project": project, "branch": branch,
            "work": work, "from": here, "level": level});
        self.runtime.spawn(async move {
            let (dir, name_of) = (folder.clone(), branch.clone());
            let pushed =
                tokio::task::spawn_blocking(move || crate::worktree::pushed(&dir, &name_of))
                    .await
                    .unwrap_or_else(|_| Err("git did not answer.".into()));
            let started = match pushed {
                Ok(()) => tokio::time::timeout(ANSWER_WITHIN, link.request("peer.helper", params))
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or_else(|| Err(format!("{name} did not answer"))),
                Err(e) => Err(e),
            };
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                let answer = core.helper_started(&id, &name, started);
                core.answer(client, request, answer);
            })));
        });
    }

    fn own_task_index(&self, client: u64, p: &Value) -> Result<usize, String> {
        self.own_task(client, p).map(|(i, _)| i)
    }

    /// Checks that a task may have a helper on `p["computer"]`, and which one.
    fn plan_helper(&self, i: usize, p: &Value) -> Result<Plan, String> {
        let t = &self.tasks.list[i];
        if t.helping.is_some() {
            return Err("A helper cannot start helpers.".into());
        }
        if t.level < BUILD {
            return Err(
                "Your task may only read, and a helper changes its branch, so no helper is \
                        started."
                    .into(),
            );
        }
        if t.state != WORKING {
            return Err("Your task is not working, so no helper is started.".into());
        }
        if let Some(h) = t.helper.as_ref().filter(|h| h.open()) {
            return Err(format!(
                "Your helper on {} has not handed back yet. Only one helper at a time: end your \
                 turn, its result wakes you once.",
                h.computer
            ));
        }
        let (Some(folder), Some(branch)) = (t.worktree.clone(), t.branch.clone()) else {
            return Err("Only a task with its own branch can have a helper.".into());
        };
        let name = text(&p["computer"], 80);
        let work = text(&p["task"], 20_000);
        if name.is_empty() || work.is_empty() {
            return Err("Say the computer and, in task, what the helper should do.".into());
        }
        let (peer, link) = self.link_to(&name).map_err(|e| {
            format!("{e} Nothing was started. Go on without it, or ask the user with ask_user.")
        })?;
        Ok(Plan {
            id: t.id.clone(),
            title: t.title.clone(),
            project: t.project.clone(),
            folder,
            branch,
            work,
            level: t.level,
            name: self.member_name(&peer),
            peer,
            link,
        })
    }

    /// The other computer answered; the task agent hears whether its helper works.
    fn helper_started(
        &mut self,
        id: &str,
        name: &str,
        started: Result<Value, String>,
    ) -> Result<Value, String> {
        let task = self.tasks.list.iter().position(|t| t.id == id);
        let Some(i) = task else {
            return Err("Your task is gone.".into());
        };
        let project = self.tasks.list[i].project.clone();
        let sent = self.tasks.list[i].helper.as_mut();
        match (started, sent) {
            (Ok(started), Some(sent)) => {
                sent.task = text(&started["id"], 40);
                sent.state = WORKING.into();
                let branch = sent.branch.clone();
                self.save_tasks();
                self.record(
                    "rule",
                    "",
                    &project,
                    &format!("{id} started a helper on {name}"),
                );
                Ok(json!(format!(
                    "Your helper works on {branch} on {name}. Its result wakes you once; end your \
                     turn now, or go on with a part that does not touch {branch}."
                )))
            }
            (Err(e), _) => {
                if let Some(t) = self.task_mut(id) {
                    t.helper = None;
                }
                self.save_tasks();
                Err(format!(
                    "{name}: {e} Nothing was started. Go on without the helper, or ask the user \
                     with ask_user."
                ))
            }
            (Ok(_), None) => Err("Your task is gone.".into()),
        }
    }

    /// The part of a task that another computer's agent hands to this one: becomes a task here.
    pub(super) fn helper_for_peer(&mut self, client: u64, request: Value) {
        let p = request["params"].clone();
        let made = self
            .sender_of(client)
            .and_then(|(peer, name)| self.hand_out_helper(&p, peer, name));
        match made {
            Ok(id) => {
                self.answer(client, request, Ok(json!({"id": id})));
                self.launch_task(&id, None);
            }
            Err(e) => self.answer(client, request, Err(e)),
        }
    }

    fn hand_out_helper(&mut self, p: &Value, peer: String, name: String) -> Result<String, String> {
        let origin = text(&p["task"], 40);
        let branch = text(&p["branch"], 200);
        let work = text(&p["work"], 20_000);
        if origin.is_empty() || work.is_empty() || !valid_branch(&branch) {
            return Err("A helper needs the task it helps, its branch and what to do.".into());
        }
        let busy = |t: &Task| {
            t.open()
                && t.helping
                    .as_ref()
                    .is_some_and(|h| h.peer == peer && h.task == origin)
        };
        if self.tasks.list.iter().any(busy) {
            return Err(format!(
                "A helper for that task runs on {} already.",
                self.computer_name()
            ));
        }
        let (folder, project) = self.find_project(&text(&p["project"], 200))?;
        let title: String = format!("Helps: {}", text(&p["title"], 80))
            .chars()
            .take(40)
            .collect();
        self.tasks.next += 1;
        let id = format!("T{}", self.tasks.next);
        let now = bus::now();
        let mut task = Task {
            id: id.clone(),
            title,
            text: work,
            kind: HELPER.into(),
            project,
            folder,
            computer: self.computer_name(),
            state: WORKING.into(),
            level: helper_level(p),
            branch: Some(branch),
            by: format!("agent of task {origin} on {name}"),
            from: format!("@{peer}/{origin}"),
            model: HELPER_MODEL.into(),
            effort: Some(HELPER_EFFORT.into()),
            helping: Some(Helping {
                peer,
                computer: name,
                task: origin,
                ..Helping::default()
            }),
            at: now,
            changed: now,
            ..Task::default()
        };
        let (params, message) = self.start_params(&task);
        match self.plan_start(&params, message, Some(&task.from)) {
            Ok(start) => task.level = start.level.min(task.level),
            Err(e) => {
                self.tasks.next -= 1;
                return Err(e);
            }
        }
        let what = format!(
            "{id} handed out as a helper of {}",
            task.helping.as_ref().map_or("", |h| h.task.as_str())
        );
        let project = task.project.clone();
        self.tasks.list.push(task);
        self.save_tasks();
        self.record("rule", "", &project, &what);
        Ok(id)
    }

    /// A helper hands its part back once everything is pushed to the branch; the result goes to
    /// the agent that started it.
    pub(super) fn finish_helper(
        &mut self,
        client: u64,
        request: Value,
        task: Task,
        outcome: Outcome,
    ) {
        let (Some(folder), Some(branch)) = (task.worktree.clone(), task.branch.clone()) else {
            return self.answer(client, request, Err("Your task has no worktree.".into()));
        };
        let tx = self.tx.clone();
        self.runtime.spawn_blocking(move || {
            let pushed = crate::worktree::pushed(&folder, &branch);
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                let done = match pushed {
                    Err(e) => Err(format!(
                        "{e} Push your work to {branch} with `git push`, then call finish_task again."
                    )),
                    Ok(()) => core.hand_in(&task.id, outcome, None, None),
                };
                let handed = done.is_ok();
                core.answer(client, request, done);
                if handed {
                    core.deliver_helper_results();
                }
            })));
        });
    }

    /// Whether the agent in `tab` is a helper of a task of another computer.
    pub(super) fn is_helper(&self, tab: &str) -> bool {
        !tab.is_empty()
            && self
                .tasks
                .list
                .iter()
                .any(|t| t.helping.is_some() && t.agent.as_deref() == Some(tab))
    }

    /// Sends the results of helpers that are over, until the computer they belong to has them.
    pub(super) fn deliver_helper_results(&mut self) {
        let now = bus::now();
        let due: Vec<(String, String, Helping, Value)> = self
            .tasks
            .list
            .iter()
            .filter_map(|t| {
                let h = t.helping.as_ref().filter(|h| !h.delivered)?;
                let (state, summary) = outcome_of(t)?;
                (now - h.last_try >= 4.0).then(|| (t.id.clone(), state, h.clone(), summary))
            })
            .collect();
        for (id, state, helping, body) in due {
            let given_up = self
                .tasks
                .list
                .iter()
                .find(|t| t.id == id)
                .is_some_and(|t| now - t.changed > SEND_FOR);
            let Some(t) = self.task_mut(&id) else {
                continue;
            };
            let Some(h) = t.helping.as_mut() else {
                continue;
            };
            h.last_try = now;
            if given_up {
                h.delivered = true;
                self.save_tasks();
                continue;
            }
            let Some((_, link)) = self
                .online_links()
                .into_iter()
                .find(|(peer, _)| *peer == helping.peer)
            else {
                continue;
            };
            let mut sent = body;
            sent["task"] = json!(helping.task);
            sent["helper"] = json!(id);
            sent["state"] = json!(state);
            let answer = link.request("peer.helper_result", sent);
            let tx = self.tx.clone();
            self.runtime.spawn(async move {
                let reached = tokio::time::timeout(ANSWER_WITHIN, answer)
                    .await
                    .ok()
                    .and_then(Result::ok);
                let known = match &reached {
                    Some(Ok(_)) => true,
                    Some(Err(e)) => e.starts_with(NO_HELPER),
                    None => false,
                };
                let _ = tx.send(Msg::Run(Box::new(move |core| {
                    if known {
                        core.helper_result_arrived(&id);
                    }
                })));
            });
        }
    }

    /// The computer of the agent has the result (or says it has no use for it).
    fn helper_result_arrived(&mut self, id: &str) {
        if let Some(h) = self.task_mut(id).and_then(|t| t.helping.as_mut()) {
            h.delivered = true;
            self.save_tasks();
        }
    }

    /// A helper's result reaches the agent that started it, once.
    pub(super) fn helper_result_from_peer(
        &mut self,
        client: u64,
        p: &Value,
    ) -> Result<Value, String> {
        let (peer, _) = self.computer_behind(client)?;
        let (id, helper) = (text(&p["task"], 40), text(&p["helper"], 40));
        let known = |t: &Task| {
            t.id == id
                && t.helper
                    .as_ref()
                    .is_some_and(|h| h.peer == peer && h.task == helper)
        };
        let Some(i) = self.tasks.list.iter().position(known) else {
            return Err(format!("{NO_HELPER} of that task is known here."));
        };
        let sent = self.tasks.list[i].helper.clone().unwrap_or_default();
        if !sent.open() {
            return Ok(json!({"again": true}));
        }
        let state = match p["state"].as_str() {
            Some("done") => DONE,
            _ => FAILED,
        };
        let message = wake_text(&sent, state, p);
        let task = &mut self.tasks.list[i];
        if let Some(h) = task.helper.as_mut() {
            h.state = state.into();
        }
        let tab = task.agent.clone().filter(|_| task.open() && !task.closed);
        let project = task.project.clone();
        self.save_tasks();
        self.record(
            "rule",
            "",
            &project,
            &format!("{id}: the helper on {} is over ({state})", sent.computer),
        );
        if let Some(tab) = tab {
            self.tell_agent(&tab, &message);
        }
        Ok(json!({"ok": true}))
    }

    /// A task agent hears once that the computer of its helper stays out of reach.
    pub(super) fn watch_helpers(&mut self) {
        let now = bus::now();
        let online: Vec<String> = self.online_links().into_iter().map(|(id, _)| id).collect();
        let mut wake = Vec::new();
        let mut changed = false;
        for t in &mut self.tasks.list {
            let Some(h) = t.helper.as_mut().filter(|h| h.open()) else {
                continue;
            };
            let gone = match online.contains(&h.peer) {
                true => {
                    h.unreachable_since = None;
                    false
                }
                false => now - *h.unreachable_since.get_or_insert(now) >= LOST_AFTER,
            };
            let said = if h.state != WORKING {
                continue;
            } else if gone {
                format!(
                    "{} has not been reachable for {} minutes, so the result of your helper \
                     there may not come.",
                    h.computer,
                    LOST_AFTER as u64 / 60
                )
            } else if now - h.at >= WORKS_FOR {
                format!(
                    "Your helper on {} has worked for {} hours without handing back.",
                    h.computer,
                    WORKS_FOR as u64 / 3600
                )
            } else {
                continue;
            };
            h.state = LOST.into();
            changed = true;
            let said = format!(
                "[shellrunner] {said} Go on without it, or ask the user with ask_user. Anything \
                 it pushed to {} is on origin.",
                h.branch
            );
            if t.open() && !t.closed {
                wake.extend(t.agent.clone().map(|tab| (tab, said)));
            }
        }
        if !changed {
            return;
        }
        self.save_tasks();
        for (tab, said) in wake {
            self.tell_agent(&tab, &said);
        }
    }
}

/// What a helper's task came to, for its computer's agent: the state and the words, once it is over.
fn outcome_of(t: &Task) -> Option<(String, Value)> {
    match t.state.as_str() {
        DONE => {
            let r = t.result.as_ref()?;
            Some((
                DONE.into(),
                json!({"summary": r.summary, "decided": r.decided, "verified": r.verified}),
            ))
        }
        STOPPED => {
            let why = t
                .error
                .clone()
                .or_else(|| t.note.clone())
                .unwrap_or_else(|| "It was stopped.".into());
            Some((FAILED.into(), json!({"summary": why})))
        }
        NEEDS_YOU if t.question.as_ref().is_some_and(|q| q.kind == "no result") => {
            let last = t.last_answer.clone().unwrap_or_default();
            Some((
                FAILED.into(),
                json!({"summary": format!("It ended without a result. Its last answer: {last}")}),
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(state: &str) -> Task {
        Task {
            state: state.into(),
            helping: Some(Helping::default()),
            ..Task::default()
        }
    }

    #[test]
    fn a_branch_name_must_be_plain() {
        for ok in ["task/snooze-mails-t3", "feat/a.b_c", "main"] {
            assert!(valid_branch(ok), "{ok}");
        }
        for bad in ["", "-x", "/x", "a..b", "a b", "a;b", "a$(b)", "é"] {
            assert!(!valid_branch(bad), "{bad}");
        }
        assert!(!valid_branch(&"a".repeat(201)));
    }

    #[test]
    fn a_helper_gets_the_level_of_its_task_at_most() {
        for (said, level) in [
            (json!({"level": 2}), BUILD),
            (json!({"level": 1}), READ),
            (json!({"level": 3}), READ),
            (json!({"level": "2"}), READ),
            (json!({}), READ),
        ] {
            assert_eq!(helper_level(&said), level, "{said}");
        }
    }

    #[test]
    fn a_helper_is_over_when_it_handed_back_was_stopped_or_ended_without_a_result() {
        assert!(outcome_of(&task(WORKING)).is_none());
        assert!(outcome_of(&task(NEEDS_YOU)).is_none());
        assert!(outcome_of(&task(DONE)).is_none());

        let mut done = task(DONE);
        done.result = Some(super::super::tasks::Outcome {
            summary: "It builds.".into(),
            decided: "Debug".into(),
            verified: "swift test".into(),
            ..Default::default()
        });
        let (state, body) = outcome_of(&done).unwrap();
        assert_eq!(state, DONE);
        assert_eq!(body["summary"], "It builds.");
        assert_eq!(body["verified"], "swift test");

        let mut stopped = task(STOPPED);
        stopped.error = Some("origin could not be fetched".into());
        let (state, body) = outcome_of(&stopped).unwrap();
        assert_eq!(state, FAILED);
        assert!(body["summary"].as_str().unwrap().contains("fetched"));

        let mut silent = task(NEEDS_YOU);
        silent.question = Some(super::super::tasks::Question {
            kind: "no result".into(),
            ..Default::default()
        });
        silent.last_answer = Some("I got stuck".into());
        let (state, body) = outcome_of(&silent).unwrap();
        assert_eq!(state, FAILED);
        assert!(body["summary"].as_str().unwrap().contains("I got stuck"));
    }

    #[test]
    fn the_agent_is_told_what_came_back_and_how_to_get_it() {
        let sent = Sent {
            computer: "MacBook".into(),
            branch: "task/x-t3".into(),
            ..Sent::default()
        };
        let said = wake_text(
            &sent,
            DONE,
            &json!({"summary": "Tests pass.", "decided": "Debug build", "verified": "swift test"}),
        );
        for part in [
            "MacBook",
            "Tests pass.",
            "Debug build",
            "swift test",
            "git pull",
        ] {
            assert!(said.contains(part), "{part}: {said}");
        }
        let said = wake_text(
            &sent,
            FAILED,
            &json!({"summary": "It ended without a result."}),
        );
        for part in [
            "could not finish",
            "without a result",
            "ask_user",
            "task/x-t3",
        ] {
            assert!(said.contains(part), "{part}: {said}");
        }
    }

    #[test]
    fn only_a_starting_or_working_helper_is_open() {
        let sent = |state: &str| Sent {
            state: state.into(),
            ..Sent::default()
        };
        assert!(sent(STARTING).open() && sent(WORKING).open());
        assert!(!sent(DONE).open() && !sent(FAILED).open() && !sent(LOST).open());
    }
}
