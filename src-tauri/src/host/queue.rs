//! The open issues with the label `start`: GitHub is asked for them once a minute, and the oldest one
//! that nothing holds up gets an agent, once, on one computer of the group.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Duration;
use tokio::sync::oneshot::Receiver;

use super::github::{self, Quota, Trouble};
use super::pull_requests::{pause, retry};
use super::task_issues::Issues;
use super::tasks::{Asker, Task, STOPPED, WORKING};
use super::{Core, Msg};
use crate::bus;
use crate::guide::{Own, Pick};
use crate::limits::unix_time;
use crate::model::DESKTOP;

/// Who gave a task that started by itself.
pub(super) const BY: &str = "the label start";
/// The most tasks the user can let run at once.
pub(super) const MOST: u64 = 20;
/// The task of the model overview whose model an issue without a label gets.
const BUILD: &str = "build";
/// How many issues GitHub is asked for at once, the oldest first, and how often for more; its search
/// lists no more than 1000.
const ASKED: usize = 50;
const PAGES: usize = 20;
/// Seconds a computer with a smaller id has to find an issue stuck too, before this one tells it.
const LEFT: f64 = 150.0;
const COULD_NOT: &str = "It could not start and is tried again: ";
/// How many repositories of others are asked about too.
const OF_OTHERS: usize = 20;
const PEERS_WITHIN: Duration = Duration::from_secs(5);
/// Seconds an issue is left to the computer that said it starts it.
const PROMISED: f64 = 300.0;
/// Seconds until an issue is tried again whose agent could not start; doubled each time.
const AGAIN: f64 = 300.0;
const AGAIN_AT_MOST: f64 = 3600.0;
/// How many started issues are kept, and how many of them other computers are told.
const KEPT: usize = 1000;
const TOLD: usize = 200;

type Answer = Receiver<Result<Value, String>>;

/// When an agent was last started for an issue, and by which computer of the group.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Begun {
    pub at: f64,
    /// Its id in the group; empty for this one.
    pub by: String,
}

impl Begun {
    pub(super) fn here(at: f64) -> Begun {
        Begun {
            at,
            by: String::new(),
        }
    }
}

pub(super) fn key(repo: &str, number: u64) -> String {
    format!("{}#{number}", repo.to_lowercase())
}

/// The label that starts an issue. A test on real repositories names its own, so that it never takes
/// the user's issues.
pub(super) fn label() -> String {
    let own = cfg!(debug_assertions).then(|| std::env::var("SHELLRUNNER_START_LABEL").ok());
    own.flatten().unwrap_or_else(|| "start".into())
}

/// An open issue with the label, as GitHub told it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Issue {
    repo: String,
    number: u64,
    title: String,
    url: String,
    /// When the label was last set.
    since: f64,
    /// Why it does not come from the user's own account.
    foreign: Option<String>,
    /// The open issues it waits for.
    blocked: Option<String>,
    /// Whether an open pull request closes it.
    has_pr: bool,
    /// When a pull request for it was last merged or closed.
    over: f64,
    labels: Vec<String>,
}

impl Issue {
    fn key(&self) -> String {
        key(&self.repo, self.number)
    }

    fn short(&self) -> &str {
        self.repo.rsplit('/').next().unwrap_or(&self.repo)
    }

    /// The values of the labels `<kind>:…`.
    fn labelled(&self, kind: &str) -> Vec<String> {
        let value = |l: &String| {
            let (of, value) = l.split_once(':')?;
            let fits = of.trim().eq_ignore_ascii_case(kind);
            fits.then(|| value.trim().to_string())
        };
        self.labels.iter().filter_map(value).collect()
    }
}

/// Why an issue does not start.
#[derive(Clone, Debug, PartialEq)]
enum Held {
    /// It is being worked on, so it waits for nothing.
    Taken,
    /// It passes by itself.
    Waits(String),
    /// Only the user can change it.
    Stuck(String),
}

/// What another computer of the group last said about its issues.
#[derive(Default)]
struct Other {
    name: String,
    /// Whether issues start there by themselves.
    on: bool,
    knows: Vec<String>,
    busy: Vec<String>,
    waiting: HashMap<String, String>,
    /// The issues only the user can change, as it sees them.
    stuck: Vec<String>,
}

#[derive(Default)]
pub(super) struct Queue {
    at: f64,
    asking: bool,
    failed: i32,
    /// GitHub is asked less often, as its quota runs out.
    slow: bool,
    /// The user's account on GitHub.
    login: String,
    found: Option<Vec<Issue>>,
    /// Why GitHub could not be asked.
    error: Option<String>,
    others: HashMap<String, Other>,
    /// The issue the other computers are being asked about.
    claiming: Option<String>,
    /// Issues another computer said it starts, by whom and until when.
    promised: HashMap<String, (String, f64)>,
    /// Issues whose agent could not start: why, when to try again and how often it was tried.
    unable: HashMap<String, (String, f64, i32)>,
    /// What else came in between in this round.
    skipped: HashMap<String, String>,
    /// What the user was told about each issue.
    told: HashMap<String, String>,
    /// Since when a stuck issue waits for another computer to tell it.
    left: HashMap<String, f64>,
    running: usize,
    shown: Value,
}

impl Queue {
    pub(super) fn shown(&self) -> &Value {
        &self.shown
    }
}

fn question(label: &str, others: &[String], after: Option<&str>) -> String {
    let others: String = others.iter().map(|r| format!(" repo:{r}")).collect();
    let search = format!(
        "is:issue is:open archived:false label:{} user:@me{others} sort:created-asc",
        json!(label)
    );
    let after = after.map_or_else(String::new, |a| format!(",after:{}", json!(a)));
    format!(
        "query{{rateLimit{{limit remaining resetAt}} viewer{{login}} search(query:{},type:ISSUE,first:{ASKED}{after}){{pageInfo{{hasNextPage endCursor}} nodes{{...on Issue{{number title url author{{login}} editor{{login}} userContentEdits(first:100){{pageInfo{{hasNextPage}} nodes{{editor{{login}}}}}} renames:timelineItems(last:100,itemTypes:[RENAMED_TITLE_EVENT]){{pageInfo{{hasPreviousPage}} nodes{{...on RenamedTitleEvent{{actor{{login}}}}}}}} repository{{nameWithOwner}} labels(first:50){{nodes{{name}}}} issueDependenciesSummary{{blockedBy}} blockedBy(first:20){{nodes{{number state repository{{nameWithOwner}}}}}} closedByPullRequestsReferences(first:20,includeClosedPrs:true){{nodes{{state closedAt}}}} timelineItems(last:100,itemTypes:[LABELED_EVENT]){{nodes{{...on LabeledEvent{{createdAt actor{{login}} label{{name}}}}}}}}}}}}}}}}",
        json!(search)
    )
}

fn nodes(of: &Value) -> impl Iterator<Item = &Value> {
    of["nodes"].as_array().into_iter().flatten()
}

/// The answers to all pages of the search, as one.
fn every_page(
    mut ask: impl FnMut(Option<&str>) -> Result<Value, Trouble>,
) -> Result<Value, Trouble> {
    let mut answer = ask(None)?;
    let mut page = answer["data"]["search"]["pageInfo"].clone();
    for _ in 1..PAGES {
        let after = page["endCursor"].as_str();
        let (true, Some(after)) = (page["hasNextPage"] == true, after) else {
            break;
        };
        let mut next = ask(Some(after))?;
        let more = next["data"]["search"]["nodes"].as_array_mut();
        let all = answer["data"]["search"]["nodes"].as_array_mut();
        let (Some(more), Some(all)) = (more, all) else {
            return Err(Trouble::passing("GitHub did not list the issues"));
        };
        all.append(more);
        answer["data"]["rateLimit"] = next["data"]["rateLimit"].take();
        page = next["data"]["search"]["pageInfo"].take();
    }
    Ok(answer)
}

/// The user's account and the issues in an answer to `question`.
fn answered(answer: &Value, label: &str) -> Result<(String, Vec<Issue>), Trouble> {
    let data = &answer["data"];
    let login = data["viewer"]["login"].as_str();
    let (Some(login), true) = (login, data["search"]["nodes"].is_array()) else {
        return Err(Trouble::passing("GitHub did not list the issues"));
    };
    let found = nodes(&data["search"]).filter_map(|n| issue(n, label, login));
    Ok((login.to_string(), found.collect()))
}

fn issue(node: &Value, label: &str, me: &str) -> Option<Issue> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let is_me = |of: &Value| {
        let login = of["login"].as_str();
        login.is_some_and(|l| l.eq_ignore_ascii_case(me))
    };
    let who = |of: &Value| of["login"].as_str().unwrap_or("somebody").to_string();
    let repo = node["repository"]["nameWithOwner"].as_str()?.to_string();
    let set = nodes(&node["timelineItems"])
        .filter(|e| {
            let name = e["label"]["name"].as_str();
            name.is_some_and(|n| n.eq_ignore_ascii_case(label))
        })
        .last();
    let since = set.and_then(|e| unix_time(e["createdAt"].as_str()?));
    let (edits, renames) = (&node["userContentEdits"], &node["renames"]);
    let edited = nodes(edits).map(|e| &e["editor"]);
    let other = edited
        .chain(nodes(renames).map(|e| &e["actor"]))
        .find(|of| !is_me(of));
    let unseen =
        edits["pageInfo"]["hasNextPage"] == true || renames["pageInfo"]["hasPreviousPage"] == true;
    let foreign = if !is_me(&node["author"]) {
        Some(format!("Written by {}, not by you.", who(&node["author"])))
    } else if !node["editor"].is_null() && !is_me(&node["editor"]) {
        Some(format!("Changed by {}, not by you.", who(&node["editor"])))
    } else if let Some(other) = other {
        Some(format!("Changed by {}, not by you.", who(other)))
    } else if unseen {
        Some("Changed too often to see by whom.".into())
    } else {
        match set {
            Some(e) if is_me(&e["actor"]) => None,
            Some(e) => Some(format!(
                "The label {label} was set by {}, not by you.",
                who(&e["actor"])
            )),
            None => Some(format!("GitHub does not say who set the label {label}.")),
        }
    };
    let open = nodes(&node["blockedBy"]).filter(|b| b["state"] == "OPEN");
    let blockers: Vec<String> = open
        .map(|b| {
            let of = text(&b["repository"]["nameWithOwner"]);
            let of = if of.eq_ignore_ascii_case(&repo) {
                ""
            } else {
                &of
            };
            format!("{of}#{}", b["number"])
        })
        .collect();
    // A blocker in a repository the user cannot see is counted, but not listed.
    let blocked = node["issueDependenciesSummary"]["blockedBy"].as_u64();
    let blocked = match (blockers.as_slice(), blocked) {
        ([], None | Some(0)) => None,
        ([], _) => Some("Blocked by another issue.".into()),
        (all, _) => Some(format!("Blocked by {}.", all.join(", "))),
    };
    let prs = || nodes(&node["closedByPullRequestsReferences"]);
    let over = prs().filter_map(|pr| unix_time(pr["closedAt"].as_str()?));
    Some(Issue {
        number: node["number"].as_u64()?,
        title: text(&node["title"]),
        url: text(&node["url"]),
        since: since.unwrap_or(0.0),
        foreign,
        blocked,
        has_pr: prs().any(|pr| pr["state"] == "OPEN"),
        over: over.fold(0.0, f64::max),
        labels: nodes(&node["labels"]).map(|l| text(&l["name"])).collect(),
        repo,
    })
}

/// The issues of a task. One from before tasks knew them, or handed out without them, may name them in
/// its title.
fn issues_of(t: &Task) -> Vec<u64> {
    if !t.issues.is_empty() {
        return t.issues.clone();
    }
    let named = t.title.split('#').skip(1);
    let digits = named.map(|rest| {
        let end = rest.find(|c: char| !c.is_ascii_digit());
        &rest[..end.unwrap_or(rest.len())]
    });
    digits.filter_map(|d| d.parse().ok()).collect()
}

/// What the agent of an issue is told; the rules for tasks with issues come after it.
fn task_text(issue: &Issue) -> String {
    format!(
        "Solve issue #{n} of {repo}: {url}\n\nIf it says that other issues belong to it and are to be \
         solved together with it, solve them in the same pull request too, each with a line \
         `Closes #<number>` of its own; what you are told about the issue counts for them as well. \
         Issues it only refers to are not part of your task.\n\nOpen the draft pull request before \
         you build, with an empty commit: it tells everybody, also the user's other computers, that \
         the issue is being worked on.",
        n = issue.number,
        repo = issue.repo,
        url = issue.url,
    )
}

/// An error of a start as a reason in the list.
fn reason(error: &str) -> String {
    error.replace("Nothing was started.", "").trim().to_string()
}

/// What the computers said until `PEERS_WITHIN` is over, by id.
async fn heard(asked: Vec<(String, Answer)>) -> Vec<(String, Result<Value, String>)> {
    let until = tokio::time::Instant::now() + PEERS_WITHIN;
    let mut said = Vec::new();
    for (id, answer) in asked {
        let answer = tokio::time::timeout_at(until, answer).await;
        let answer = answer.ok().and_then(Result::ok);
        said.push((id, answer.unwrap_or_else(|| Err(String::new()))));
    }
    said
}

impl Core {
    /// Looks for issues that are to start, while the user lets them.
    pub(super) fn watch_queue(&mut self, now: f64) {
        if self.queue.asking {
            return;
        }
        if self.settings.start_issues == 0 {
            if !self.queue.shown.is_null() {
                self.queue = Queue::default();
                self.state_dirty = true;
            }
            return;
        }
        let running = self.running_tasks();
        let freed = running < std::mem::replace(&mut self.queue.running, running);
        if now < self.queue.at && !(freed && self.queue.failed == 0 && !self.queue.slow) {
            return;
        }
        if self.queue.found.is_none() {
            self.forget_half_started();
        }
        self.queue.asking = true;
        let (tx, label) = (self.tx.clone(), label());
        let (searched, others) = (label.clone(), self.repositories_of_others());
        let asked = self.ask_queues(json!({}));
        self.runtime.spawn(async move {
            let mine = tokio::task::spawn_blocking(move || {
                every_page(|after| github::graphql(&question(&searched, &others, after)))
            });
            let others = heard(asked).await;
            let mine = mine.await;
            let mine = mine.unwrap_or_else(|_| Err(Trouble::passing("gh gave no answer")));
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.queue_stands(mine, &label, others, now)
            })));
        });
    }

    /// The tasks that count for the setting: all but those that are over or only wait for the merge.
    fn running_tasks(&self) -> usize {
        self.tasks.list.iter().filter(|t| t.open()).count()
    }

    fn repositories(&self) -> impl Iterator<Item = &str> {
        self.recent.iter().filter_map(|e| e.repo.as_deref())
    }

    /// The known repositories a search for the user's own does not cover.
    fn repositories_of_others(&self) -> Vec<String> {
        if self.queue.login.is_empty() {
            return Vec::new();
        }
        let owner = |r: &str| github::repository(r).map(|(owner, _)| owner.to_lowercase());
        let me = self.queue.login.to_lowercase();
        let others = self
            .repositories()
            .filter(|r| owner(r).is_some_and(|o| o != me));
        others.take(OF_OTHERS).map(str::to_owned).collect()
    }

    /// Tasks the last host put on the list and did not come to start.
    fn forget_half_started(&mut self) {
        let begun = |id: &str| {
            let panes = self.layout.tabs.keys().filter_map(|tab| self.bus.pane(tab));
            panes.into_iter().any(|p| p.task.as_deref() == Some(id))
        };
        let half = self.tasks.list.iter().filter(|t| {
            t.by == BY
                && t.state == WORKING
                && t.agent.is_none()
                && !self.tasks.starting.contains(&t.id)
                && !begun(&t.id)
        });
        let half: Vec<String> = half.map(|t| t.id.clone()).collect();
        for id in half {
            self.issues_not_begun(&id, "");
        }
    }

    /// Asks the other computers what they know, telling them what was started. `more` may name an
    /// issue this one is about to start.
    pub(super) fn ask_queues(&self, more: Value) -> Vec<(String, Answer)> {
        let mut params = json!({"begun": self.begun_for_others()});
        for (name, value) in more.as_object().into_iter().flatten() {
            params[name] = value.clone();
        }
        let links = self.online_links().into_iter();
        links
            .map(|(id, link)| (id, link.request("peer.queue", params.clone())))
            .collect()
    }

    fn begun_for_others(&self) -> Value {
        let me = &self.devices.group.me;
        // An agent that is still starting may fail, and what was told cannot be taken back.
        let starting = self.tasks.list.iter();
        let starting = starting.filter(|t| self.tasks.starting.contains(&t.id));
        let starting: HashSet<String> = starting
            .flat_map(|t| t.issues.iter().map(|n| key(&t.project, *n)))
            .collect();
        let begun = self.tasks.begun.iter();
        let mut newest: Vec<_> = begun.filter(|(key, _)| !starting.contains(*key)).collect();
        newest.sort_by(|a, b| b.1.at.total_cmp(&a.1.at));
        let told = newest.into_iter().take(TOLD).map(|(key, b)| {
            let by = if b.by.is_empty() { me } else { &b.by };
            (key.clone(), json!({"at": b.at, "by": by}))
        });
        Value::Object(told.collect())
    }

    /// Notes what other computers started.
    fn hear_begun(&mut self, said: &Value) {
        let said: BTreeMap<String, Begun> =
            serde_json::from_value(said.clone()).unwrap_or_default();
        let mut changed = false;
        for (key, theirs) in said {
            let own = theirs.by.is_empty() || theirs.by == self.devices.group.me;
            let known = self.tasks.begun.get(&key).map_or(0.0, |b| b.at);
            if !own && theirs.at > known && key.len() < 200 {
                self.tasks.begun.insert(key, theirs);
                changed = true;
            }
        }
        if changed {
            self.keep_newest_begun();
            self.save_tasks();
        }
    }

    fn keep_newest_begun(&mut self) {
        let begun = &mut self.tasks.begun;
        while begun.len() > KEPT {
            let oldest = begun.iter().min_by(|a, b| a.1.at.total_cmp(&b.1.at));
            let Some(oldest) = oldest.map(|(key, _)| key.clone()) else {
                return;
            };
            begun.remove(&oldest);
        }
    }

    /// Takes the answers to the question asked at `asked`.
    fn queue_stands(
        &mut self,
        mine: Result<Value, Trouble>,
        label: &str,
        others: Vec<(String, Result<Value, String>)>,
        asked: f64,
    ) {
        self.queue.others.clear();
        for (id, said) in others {
            let Ok(said) = said else { continue };
            self.hear_begun(&said["begun"]);
            let list = |key: &str| serde_json::from_value(said[key].clone()).unwrap_or_default();
            let other = Other {
                name: self.member_name(&id),
                on: said["on"] == true,
                knows: list("knows"),
                busy: list("busy"),
                waiting: serde_json::from_value(said["waiting"].clone()).unwrap_or_default(),
                stuck: list("stuck"),
            };
            self.queue.others.insert(id, other);
        }
        self.queue.skipped.clear();
        let every = crate::paths::issue_secs();
        let quota: Option<Quota> = mine.as_ref().ok().and_then(github::quota_of);
        match mine.and_then(|answer| answered(&answer, label)) {
            Ok((login, found)) => {
                let wait = pause(quota, every, asked);
                self.queue.at = asked + wait;
                self.queue.slow = wait > every;
                self.queue.failed = 0;
                self.queue.error = None;
                self.queue.login = login;
                self.queue.found = Some(found);
                self.start_next();
            }
            Err(trouble) => {
                self.queue.failed = self.queue.failed.saturating_add(1);
                self.queue.at = bus::now() + retry(&trouble, self.queue.failed, every / 6.0);
                self.queue.error = Some(trouble.said);
                self.queue.asking = false;
                self.show_queue();
            }
        }
    }

    /// When an agent was last started for an issue, by any computer that told.
    fn begun_at(&self, issue: &Issue) -> f64 {
        // A task whose agent could not start stays on the list, but nobody worked on it.
        let failed = |t: &Task| t.state == STOPPED && t.error.is_some() && t.agent.is_none();
        let tasks = self.tasks_with(&issue.repo, issue.number);
        let tasks = tasks.filter(|t| !failed(t)).map(|t| t.at);
        let noted = self.tasks.begun.get(&issue.key()).map(|b| b.at);
        tasks.chain(noted).fold(0.0, f64::max)
    }

    fn tasks_with<'a>(&'a self, repo: &'a str, number: u64) -> impl Iterator<Item = &'a Task> {
        self.tasks
            .list
            .iter()
            .filter(move |t| t.project.eq_ignore_ascii_case(repo) && issues_of(t).contains(&number))
    }

    /// Whether a task here works on an issue or its pull request is open.
    fn works_on(&self, repo: &str, number: u64) -> bool {
        self.tasks_with(repo, number)
            .any(|t| t.open() || t.waits_for_merge())
    }

    /// The folder of a repository, if it is known here.
    pub(super) fn folder_of(&self, repo: &str) -> Option<String> {
        let same = |r: &String| r.eq_ignore_ascii_case(repo);
        let mut known = self
            .recent
            .iter()
            .filter(|e| e.repo.as_ref().is_some_and(same));
        known
            .find(|e| Path::new(&e.path).is_dir())
            .map(|e| e.path.clone())
    }

    /// What holds an issue up; nothing if it may start now.
    fn held(&self, issue: &Issue, now: f64) -> Option<Held> {
        let key = issue.key();
        let others = || self.queue.others.values();
        if issue.has_pr
            || self.works_on(&issue.repo, issue.number)
            || others().any(|o| o.busy.contains(&key))
        {
            return Some(Held::Taken);
        }
        if let Some(foreign) = &issue.foreign {
            return Some(Held::Stuck(foreign.clone()));
        }
        if self.begun_at(issue).max(issue.over) >= issue.since {
            let again =
                "It was started before. To start it once more, take the label off and set it \
                         again.";
            return Some(Held::Waits(again.into()));
        }
        if let Some(blocked) = &issue.blocked {
            return Some(Held::Waits(blocked.clone()));
        }
        if self.folder_of(&issue.repo).is_none() {
            return Some(self.left_to_others(issue));
        }
        let promised = self.queue.promised.get(&key);
        if let Some((by, _)) = promised.filter(|(_, until)| now < *until) {
            return Some(Held::Waits(format!(
                "{} is starting it.",
                self.member_name(by)
            )));
        }
        let unable = self.queue.unable.get(&key);
        if let Some((why, _, _)) = unable.filter(|(_, at, _)| now < *at) {
            return Some(Held::Stuck(format!("{COULD_NOT}{why}")));
        }
        if let Some(why) = self.queue.skipped.get(&key) {
            return Some(Held::Waits(why.clone()));
        }
        if let Err(held) = self.worker_for(issue) {
            return Some(held);
        }
        let most = self.settings.start_issues;
        (self.running_tasks() >= most).then(|| {
            Held::Waits(match most {
                1 => "Another task is still running.".into(),
                most => format!("{most} tasks are running already."),
            })
        })
    }

    /// Why an issue of a repository this computer does not know waits.
    fn left_to_others(&self, issue: &Issue) -> Held {
        let (repo, key) = (issue.repo.to_lowercase(), issue.key());
        let mut knowing: Vec<&Other> = self.queue.others.values().collect();
        knowing.retain(|o| o.knows.contains(&repo));
        knowing.sort_by_key(|o| (!o.on, &o.name));
        match knowing.first() {
            Some(o) if o.on => Held::Waits(match o.waiting.get(&key) {
                Some(why) => format!("{}: {why}", o.name),
                None => format!("{} starts it.", o.name),
            }),
            Some(o) => Held::Stuck(format!(
                "Only {} knows this repository, and issues do not start there.",
                o.name
            )),
            None => Held::Stuck(
                "No computer in reach knows this repository. Open a terminal in its folder once."
                    .into(),
            ),
        }
    }

    /// The program, model and effort the model overview recommends for building, if they can run.
    pub(super) fn for_building(&self) -> (String, String, Option<String>) {
        let own: Option<&Own> = self.settings.own_models.get(BUILD);
        let here = self.accounts_for_agents();
        let choice = self.guide.catalog().first(BUILD, own, &here);
        let choice = choice.filter(|c| c.blocked.is_none());
        let found = choice.and_then(|c| {
            let provider = Some(c.provider.as_str().to_string()).filter(|p| p != "claude");
            Some((
                provider.unwrap_or_default(),
                c.cli.clone()?,
                Some(c.effort.clone()),
            ))
        });
        found.unwrap_or_else(|| (String::new(), "sonnet".into(), Some("medium".into())))
    }

    /// The arguments of `start_task` that say who works on an issue: what its labels name, else what
    /// the model overview recommends for building.
    fn worker_for(&self, issue: &Issue) -> Result<Value, Held> {
        let one = |kind: &str| {
            let mut all = issue.labelled(kind);
            match all.len() {
                0 | 1 => Ok(all.pop()),
                _ => Err(Held::Stuck(format!("It has several labels {kind}:…"))),
            }
        };
        let (model, effort) = (one("model")?, one("effort")?);
        let effort = effort.map(|e| e.to_lowercase());
        let (catalog, here) = (self.guide.catalog(), self.accounts_for_agents());
        let choice = match model {
            Some(label) => {
                let known = catalog.labelled(&label);
                let known = known.filter(|m| m.cli.is_some()).ok_or_else(|| {
                    Held::Stuck(format!(
                        "Its label names the model \"{label}\", which there is not."
                    ))
                })?;
                let pick = Pick {
                    model: known.id.clone(),
                    effort: known.effort.clone(),
                };
                catalog.choice(&pick, &here, false)
            }
            None => {
                let own: Option<&Own> = self.settings.own_models.get(BUILD);
                catalog.first(BUILD, own, &here)
            }
        };
        let none = || Held::Stuck("The model overview recommends no model for building.".into());
        let choice = choice.ok_or_else(none)?;
        if let Some(why) = &choice.blocked {
            return Err(Held::Stuck(format!("{} cannot run: {why}.", choice.name)));
        }
        let has = |e: &String| {
            let model = catalog.model(&choice.model);
            model.is_some_and(|m| m.efforts.contains(e))
        };
        if let Some(wrong) = effort.as_ref().filter(|e| !has(e)) {
            return Err(Held::Stuck(format!(
                "Its label names the effort \"{wrong}\", which {} does not have.",
                choice.name
            )));
        }
        let now = bus::now();
        let provider = choice.provider.as_str();
        if choice.free.is_empty() {
            let work = self.work_accounts(provider).map(|a| a.id.as_str());
            return Err(Held::Waits(format!(
                "No account for {} has room.{}",
                choice.name,
                self.next_room(work, now)
            )));
        }
        let mut args = json!({"provider": provider, "model": choice.cli,
            "effort": effort.unwrap_or(choice.effort)});
        // The account that comes first may be one that lacks the model.
        let of_kind = here.iter().filter(|a| a.kind == provider).count();
        if choice.accounts.len() < of_kind {
            let mut free: Vec<_> = self.work_accounts(provider).collect();
            free.retain(|a| choice.free.contains(&self.settings.name_of(&a.id)));
            let first = free
                .into_iter()
                .min_by(|a, b| self.before(&a.id, &b.id, now));
            args["account"] = json!(first.map(|a| self.settings.name_of(&a.id)));
        }
        Ok(args)
    }

    /// Starts the oldest issue that nothing holds up, and goes on until there is none.
    fn start_next(&mut self) {
        self.queue.claiming = None;
        let now = bus::now();
        self.queue.promised.retain(|_, (_, until)| now < *until);
        self.show_queue();
        let on = self.settings.start_issues > 0;
        let mut found = self.queue.found.iter().flatten().filter(|_| on);
        let Some(issue) = found.find(|i| self.held(i, now).is_none()).cloned() else {
            self.queue.asking = false;
            self.queue.running = self.running_tasks();
            return;
        };
        let key = issue.key();
        self.queue.claiming = Some(key.clone());
        let asked = self.ask_queues(json!({"claim": key, "since": issue.since}));
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let said = heard(asked).await;
            let _ = tx.send(Msg::Run(Box::new(move |core| core.claimed(issue, said))));
        });
    }

    /// Goes on with an issue once every other computer in reach left it to this one.
    fn claimed(&mut self, issue: Issue, said: Vec<(String, Result<Value, String>)>) {
        let refused = said.into_iter().find_map(|(id, said)| {
            let name = self.member_name(&id);
            match said {
                Ok(said) => said["refused"].as_str().map(|why| format!("{name}: {why}")),
                // An earlier version starts nothing by itself; its tasks are asked for after this.
                Err(e) if e.contains(super::UNKNOWN_THERE) => None,
                Err(_) => Some(format!("{name} did not answer.")),
            }
        });
        let folder = self.folder_of(&issue.repo);
        let (None, Some(folder)) = (&refused, folder) else {
            let why = refused.unwrap_or_else(|| "Its folder is gone.".into());
            self.queue.skipped.insert(issue.key(), why);
            return self.start_next();
        };
        let (repo, numbers) = (issue.repo.clone(), vec![issue.number]);
        self.check_issues(folder, repo, numbers, move |core, issues| {
            core.begin(issue, issues)
        });
    }

    fn begin(&mut self, issue: Issue, issues: Result<Issues, String>) {
        let key = issue.key();
        let still = self.queue.claiming.take().as_ref() == Some(&key);
        // The user may have started something meanwhile, or switched this off.
        let free = self.held(&issue, bus::now()).is_none() && self.settings.start_issues > 0;
        if still && free {
            match issues.and_then(|issues| self.hand_out_issue(&issue, issues)) {
                Ok(id) => {
                    self.launch_task(&id, None);
                }
                Err(e) => drop(self.queue.skipped.insert(key, reason(&e))),
            }
        }
        self.start_next();
    }

    fn hand_out_issue(&mut self, issue: &Issue, issues: Issues) -> Result<String, String> {
        let mut args = self.worker_for(issue).map_err(|held| match held {
            Held::Waits(why) | Held::Stuck(why) => why,
            Held::Taken => String::new(),
        })?;
        let folder = self.folder_of(&issue.repo).ok_or("Its folder is gone.")?;
        if !super::rights::project_of(&folder).eq_ignore_ascii_case(&issue.repo) {
            return Err(format!("{folder} is no longer a clone of it."));
        }
        args["title"] = json!(format!("#{} {}", issue.number, issue.title));
        args["task"] = json!(task_text(issue));
        args["project"] = json!(folder);
        let asker = Asker {
            from: DESKTOP.into(),
            by: BY.into(),
            main: false,
        };
        let id = self.hand_out(&json!({ "args": args }), asker, issues)?;
        // The clock here may be behind the one that dated the label.
        let begun = Begun::here(bus::now().max(issue.since));
        self.tasks.begun.insert(issue.key(), begun);
        self.keep_newest_begun();
        self.save_tasks();
        Ok(id)
    }

    /// The agent of a task could not start, so nobody works on its issues. A task that started by
    /// itself goes from the list again and its issue is tried later.
    pub(super) fn issues_not_begun(&mut self, id: &str, error: &str) {
        let Some(at) = self.tasks.list.iter().position(|t| t.id == id) else {
            return;
        };
        let t = &self.tasks.list[at];
        let keys: Vec<String> = t.issues.iter().map(|n| key(&t.project, *n)).collect();
        for key in &keys {
            self.tasks.begun.remove(key);
        }
        if t.by != BY {
            return;
        }
        self.tasks.list.remove(at);
        self.save_tasks();
        for key in keys.into_iter().filter(|_| !error.is_empty()) {
            let times = self.queue.unable.get(&key).map_or(0, |u| u.2);
            let wait = (AGAIN * 2f64.powi(times.min(10))).min(AGAIN_AT_MOST);
            let unable = (reason(error), bus::now() + wait, times + 1);
            self.queue.unable.insert(key, unable);
        }
        self.show_queue();
    }

    /// What another computer of the group asks before it starts an issue, and once a minute.
    pub(super) fn queue_for_peer(&mut self, client: u64, request: Value) {
        let id = match self.computer_behind(client) {
            Ok((id, _)) => id,
            Err(e) => return self.answer(client, request, Err(e)),
        };
        let p = request["params"].clone();
        self.hear_begun(&p["begun"]);
        let since = p["since"].as_f64().unwrap_or(0.0);
        let refused = p["claim"].as_str().and_then(|key| {
            let key = key.to_lowercase();
            self.promise(&id, &key, since, bus::now()).err()
        });
        let busy = self.tasks.list.iter();
        let busy = busy.filter(|t| t.open() || t.waits_for_merge());
        let busy: Vec<String> = busy
            .flat_map(|t| issues_of(t).into_iter().map(|n| key(&t.project, n)))
            .collect();
        let knows: Vec<String> = self.repositories().map(str::to_lowercase).collect();
        let listed = || self.queue.shown["waiting"].as_array().into_iter().flatten();
        let stuck: Vec<String> = listed()
            .filter(|w| w["stuck"] == true)
            .filter_map(|w| Some(key(w["repo"].as_str()?, w["number"].as_u64()?)))
            .collect();
        let waiting = listed();
        let waiting: BTreeMap<String, &Value> = waiting
            .filter_map(|w| {
                let of = key(w["repo"].as_str()?, w["number"].as_u64()?);
                Some((of, &w["why"]))
            })
            .collect();
        let said = json!({"on": self.settings.start_issues > 0, "knows": knows, "busy": busy,
            "begun": self.begun_for_others(), "waiting": waiting, "stuck": stuck, "refused": refused});
        self.answer(client, request, Ok(said));
    }

    /// Leaves an issue to the computer `id`, unless it was started or is being started here. If two
    /// ask each other at once, the one with the smaller id gets it.
    fn promise(&mut self, id: &str, key: &str, since: f64, now: f64) -> Result<(), &'static str> {
        let of = key.rsplit_once('#');
        let of = of.and_then(|(repo, n)| Some((repo, n.parse().ok()?)));
        let (repo, number) = of.ok_or("That is no issue.")?;
        if self.works_on(repo, number) {
            return Err("a task there works on it.");
        }
        let begun = self.tasks.begun.get(key);
        if begun.is_some_and(|b| b.at >= since && b.by != id) {
            return Err("it was started there before.");
        }
        let promised = self.queue.promised.get(key);
        if promised.is_some_and(|(to, until)| to != id && now < *until) {
            return Err("another computer is starting it.");
        }
        if self.queue.claiming.as_deref() == Some(key) {
            if id > self.devices.group.me.as_str() {
                return Err("it is starting there.");
            }
            self.queue.claiming = None;
        }
        let until = now + PROMISED;
        self.queue
            .promised
            .insert(key.into(), (id.to_string(), until));
        Ok(())
    }

    /// Renews what the window shows, and tells the user once what only they can change.
    fn show_queue(&mut self) {
        let now = bus::now();
        let mut waiting = Vec::new();
        let mut stuck = Vec::new();
        for issue in self.queue.found.iter().flatten() {
            let (why, is_stuck) = match self.held(issue, now) {
                Some(Held::Taken) => continue,
                Some(Held::Waits(why)) => (why, false),
                Some(Held::Stuck(why)) => (why, true),
                None => ("It starts now.".into(), false),
            };
            if is_stuck {
                let title = format!("#{} in {} does not start", issue.number, issue.short());
                stuck.push((issue.key(), title, why.clone()));
            }
            waiting.push(
                json!({"repo": issue.repo, "number": issue.number, "title": issue.title,
                "url": issue.url, "why": why, "stuck": is_stuck}),
            );
        }
        let shown = json!({"waiting": waiting, "error": self.queue.error});
        if self.queue.shown != shown {
            self.queue.shown = shown;
            self.state_dirty = true;
        }
        self.tell_stuck(stuck, now);
    }

    /// Tells each stuck issue once while it is on the list; a retry that fails in another way is
    /// not news. A computer with a smaller id that finds it stuck too tells it instead.
    fn tell_stuck(&mut self, stuck: Vec<(String, String, String)>, now: f64) {
        let listed = self.queue.found.iter().flatten().map(Issue::key);
        let listed: HashSet<String> = listed.collect();
        self.queue.told.retain(|key, _| listed.contains(key));
        let held: HashSet<&String> = stuck.iter().map(|(key, _, _)| key).collect();
        self.queue.left.retain(|key, _| held.contains(key));
        for (key, title, why) in &stuck {
            let told = self.queue.told.get(key);
            if told
                .is_some_and(|t| t == why || t.starts_with(COULD_NOT) && why.starts_with(COULD_NOT))
            {
                continue;
            }
            let me = self.devices.group.me.as_str();
            let others = self.queue.others.iter();
            let mut earlier = others.filter(|(id, o)| o.on && id.as_str() < me).peekable();
            if earlier.peek().is_some() {
                if earlier.any(|(_, o)| o.stuck.contains(key)) {
                    self.queue.left.remove(key);
                    continue;
                }
                if now - *self.queue.left.entry(key.clone()).or_insert(now) < LEFT {
                    continue;
                }
            }
            self.notify(None, title, why);
            self.queue.told.insert(key.clone(), why.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::codex_flow::Stage;
    use super::*;
    use crate::limits::{Usage, Window};

    const SET: &str = "2026-12-29T12:00:00Z";
    const LATER: &str = "2026-12-29T13:00:00Z";

    fn at(time: &str) -> f64 {
        unix_time(time).unwrap()
    }

    /// An issue of the user's own that may start, as GitHub tells it.
    fn node() -> Value {
        json!({"number": 12, "title": "Snooze", "url": "https://github.com/me/app/issues/12",
            "author": {"login": "me"}, "editor": null, "repository": {"nameWithOwner": "me/app"},
            "labels": {"nodes": [{"name": "start"}]}, "issueDependenciesSummary": {"blockedBy": 0},
            "blockedBy": {"nodes": []}, "closedByPullRequestsReferences": {"nodes": []},
            "timelineItems": {"nodes": [
                {"createdAt": SET, "actor": {"login": "Me"}, "label": {"name": "start"}},
                {"createdAt": LATER, "actor": {"login": "x"}, "label": {"name": "bug"}}]}})
    }

    fn with(change: impl Fn(&mut Value)) -> Issue {
        let mut node = node();
        change(&mut node);
        issue(&node, "start", "me").unwrap()
    }

    fn labelled(labels: &[&str]) -> Issue {
        let labels: Vec<Value> = labels.iter().map(|l| json!({ "name": l })).collect();
        with(|n| n["labels"]["nodes"] = json!(labels))
    }

    /// A computer that knows `me/app`, with a main account and one to work on.
    fn stage() -> Stage {
        let mut s = Stage::new(&[".claude", ".claude2"]);
        s.core.settings.main_account = ".claude".into();
        s.core.settings.start_issues = 2;
        s.core.devices.group.me = "m".into();
        s.core.recent.push(crate::recent::Entry {
            path: s.root.join("shop").to_string_lossy().into_owned(),
            repo: Some("Me/App".into()),
            ..Default::default()
        });
        s
    }

    fn held(s: &Stage, issue: &Issue) -> Option<Held> {
        s.core.held(issue, bus::now())
    }

    fn why(s: &Stage, issue: &Issue) -> String {
        match held(s, issue) {
            Some(Held::Waits(why) | Held::Stuck(why)) => why,
            other => format!("{other:?}"),
        }
    }

    fn task(state: &str, title: &str, issues: &[u64]) -> Task {
        Task {
            state: state.into(),
            title: title.into(),
            project: "me/app".into(),
            issues: issues.to_vec(),
            ..Task::default()
        }
    }

    #[test]
    fn only_what_comes_from_the_users_own_account_starts() {
        let s = stage();
        assert_eq!(held(&s, &with(|_| {})), None);
        let by = json!({"login": "x"});
        let written = with(|n| n["author"] = by.clone());
        assert_eq!(why(&s, &written), "Written by x, not by you.");
        let changed = with(|n| n["editor"] = by.clone());
        assert_eq!(why(&s, &changed), "Changed by x, not by you.");
        let set = with(|n| n["timelineItems"]["nodes"][0]["actor"] = by.clone());
        assert!(why(&s, &set).contains("set by x"));
        let gone = with(|n| n["author"] = Value::Null);
        assert!(matches!(held(&s, &gone), Some(Held::Stuck(_))));
        let unknown = with(|n| n["timelineItems"]["nodes"] = json!([]));
        assert!(matches!(held(&s, &unknown), Some(Held::Stuck(_))));
    }

    #[test]
    fn a_blocked_issue_waits_and_says_for_which() {
        let s = stage();
        let by = |list: Value, count: u64| {
            with(|n| {
                n["blockedBy"]["nodes"] = list.clone();
                n["issueDependenciesSummary"]["blockedBy"] = json!(count);
            })
        };
        let one = |n: u64, state: &str, repo: &str| json!({"number": n, "state": state, "repository": {"nameWithOwner": repo}});
        let two = by(
            json!([
                one(3, "OPEN", "me/app"),
                one(4, "CLOSED", "me/app"),
                one(5, "OPEN", "me/web")
            ]),
            2,
        );
        assert_eq!(why(&s, &two), "Blocked by #3, me/web#5.");
        assert_eq!(held(&s, &by(json!([one(3, "CLOSED", "me/app")]), 0)), None);
        assert_eq!(why(&s, &by(json!([]), 1)), "Blocked by another issue.");
    }

    #[test]
    fn an_issue_starts_once_until_its_label_is_set_again() {
        let mut s = stage();
        let issue = with(|_| {});
        let pr = |state: &str, closed: Value| {
            let pr = json!([{"state": state, "closedAt": closed}]);
            with(|n| n["closedByPullRequestsReferences"]["nodes"] = pr.clone())
        };
        assert_eq!(held(&s, &pr("OPEN", Value::Null)), Some(Held::Taken));
        let discarded = why(&s, &pr("CLOSED", json!(LATER)));
        assert!(discarded.contains("started before"), "{discarded}");
        assert_eq!(held(&s, &pr("CLOSED", json!("2026-12-28T12:00:00Z"))), None);

        s.core.tasks.begun.insert(issue.key(), Begun::here(at(SET)));
        assert!(why(&s, &issue).contains("started before"));
        let again = with(|n| n["timelineItems"]["nodes"][0]["createdAt"] = json!(LATER));
        assert_eq!(held(&s, &again), None);
    }

    #[test]
    fn a_task_from_before_tasks_knew_issues_is_found_by_its_title() {
        assert_eq!(
            issues_of(&task(WORKING, "#12 and #13: x #y", &[])),
            [12, 13]
        );
        assert_eq!(issues_of(&task(WORKING, "#12 x", &[7])), [7]);
        let mut s = stage();
        s.core.tasks.list.push(task(WORKING, "#12 Snooze", &[]));
        assert_eq!(held(&s, &with(|_| {})), Some(Held::Taken));
        s.core.tasks.list[0].title = "#120 Snooze".into();
        assert_eq!(held(&s, &with(|_| {})), None);
    }

    #[test]
    fn what_only_waits_for_the_merge_takes_no_place() {
        let mut s = stage();
        let waits = |s: &Stage| why(s, &with(|_| {}));
        for state in [WORKING, super::super::tasks::NEEDS_YOU] {
            s.core.tasks.list.push(task(state, "Other", &[7]));
        }
        assert_eq!(waits(&s), "2 tasks are running already.");
        s.core.tasks.list[0].state = super::super::tasks::DONE.into();
        s.core.tasks.list[0].waits = true;
        assert_eq!(waits(&s), "None");
    }

    #[test]
    fn an_issue_waits_for_room_on_a_work_account() {
        let mut s = stage();
        let full = Usage {
            five_hour: Some(Window {
                utilization: Some(100.0),
                resets_at: Some(crate::codex::iso(bus::now() as i64 + 3700)),
            }),
            ..Usage::default()
        };
        s.core.usage.by_account.insert(".claude2".into(), full);
        let said = why(&s, &with(|_| {}));
        assert!(said.contains("Claude 2 has room again in 1 hour"), "{said}");
        s.core.usage.by_account.clear();
        assert_eq!(held(&s, &with(|_| {})), None);
    }

    #[test]
    fn labels_name_the_model_and_without_one_it_is_the_one_for_building() {
        let mut s = stage();
        let of = |s: &Stage, labels: &[&str]| s.core.worker_for(&labelled(labels));
        let build = of(&s, &["start"]).unwrap();
        assert_eq!(
            (&build["model"], &build["effort"]),
            (&json!("opus"), &json!("medium"))
        );
        assert_eq!(of(&s, &["effort:High"]).unwrap()["effort"], "high");
        for label in [
            "model:sonnet-5.6",
            "model:sonnet",
            "model: claude-sonnet-5-6",
        ] {
            assert_eq!(of(&s, &[label]).unwrap()["model"], "sonnet", "{label}");
        }
        let stuck = |labels: &[&str]| match of(&s, labels) {
            Err(Held::Stuck(why)) => why,
            other => panic!("{other:?}"),
        };
        assert!(stuck(&["model:opus-9"]).contains("\"opus-9\""));
        assert!(stuck(&["model:gpt-image"]).contains("which there is not"));
        assert!(stuck(&["effort:huge"]).contains("\"huge\""));
        assert!(stuck(&["model:opus", "model:sonnet"]).contains("several"));
        assert!(stuck(&["model:gpt-6.3-astra"]).contains("No Codex account"));

        let own = Own {
            model: "sonnet-5-6".into(),
            effort: "high".into(),
            ..Own::default()
        };
        s.core.settings.own_models.insert(BUILD.into(), own);
        let build = of(&s, &[]).unwrap();
        assert_eq!(
            (&build["model"], &build["effort"]),
            (&json!("sonnet"), &json!("high"))
        );
    }

    #[test]
    fn a_repository_nobody_knows_is_said_and_one_another_computer_knows_is_left_to_it() {
        let mut s = stage();
        s.core.recent.clear();
        let issue = with(|_| {});
        assert!(why(&s, &issue).contains("No computer in reach"));
        let mac = |on: bool| Other {
            name: "Mac".into(),
            on,
            knows: vec!["me/app".into()],
            waiting: [(issue.key(), "It is full.".to_string())].into(),
            ..Other::default()
        };
        s.core.queue.others.insert("a".into(), mac(false));
        assert!(matches!(held(&s, &issue), Some(Held::Stuck(why)) if why.contains("Only Mac")));
        s.core.queue.others.insert("a".into(), mac(true));
        assert_eq!(why(&s, &issue), "Mac: It is full.");
        let busy = Other {
            busy: vec![issue.key()],
            ..mac(true)
        };
        s.core.queue.others.insert("a".into(), busy);
        assert_eq!(held(&s, &issue), Some(Held::Taken));
    }

    #[test]
    fn of_two_computers_that_ask_at_once_the_first_gets_the_issue() {
        let mut s = stage();
        let (key, since, now) = (with(|_| {}).key(), at(SET), bus::now());
        s.core.queue.claiming = Some(key.clone());
        assert!(s.core.promise("z", &key, since, now).is_err());
        assert_eq!(s.core.queue.claiming.as_ref(), Some(&key));
        assert_eq!(s.core.promise("a", &key, since, now), Ok(()));
        assert_eq!(s.core.queue.claiming, None);
        assert!(why(&s, &with(|_| {})).ends_with("is starting it."));
        assert!(s.core.promise("z", &key, since, now).is_err());
        assert_eq!(
            s.core.promise("z", &key, since, now + PROMISED + 1.0),
            Ok(())
        );

        s.core.queue.promised.clear();
        let theirs = |at: f64, by: &str| json!({&key: {"at": at, "by": by}});
        s.core.hear_begun(&theirs(since + 5.0, "m"));
        assert!(
            s.core.tasks.begun.is_empty(),
            "its own is known better here"
        );
        s.core.hear_begun(&theirs(since + 5.0, "a"));
        assert!(why(&s, &with(|_| {})).contains("started before"));
        assert_eq!(
            s.core.promise("a", &key, since, now),
            Ok(()),
            "it tries again"
        );
        assert!(s.core.promise("z", &key, since, now).is_err());
        assert_eq!(s.core.promise("z", &key, since + 9.0, now + 999.0), Ok(()));
    }

    #[test]
    fn an_agent_that_could_not_start_leaves_its_issue_to_a_later_try() {
        let mut s = stage();
        let issue = with(|_| {});
        for times in 1..=2 {
            let mut t = task(WORKING, "#12 Snooze", &[12]);
            (t.id, t.by) = ("T1".into(), BY.into());
            s.core.tasks.list.push(t);
            s.core
                .tasks
                .begun
                .insert(issue.key(), Begun::here(at(LATER)));
            s.core
                .issues_not_begun("T1", "git failed. Nothing was started.");
            assert!(s.core.tasks.list.is_empty() && s.core.tasks.begun.is_empty());
            assert!(why(&s, &issue).ends_with("git failed."));
            let unable = &s.core.queue.unable[&issue.key()];
            assert_eq!(unable.2, times);
            let wait = unable.1 - bus::now();
            assert!((wait - AGAIN * times as f64).abs() < 5.0, "{wait}");
            assert_eq!(s.core.held(&issue, unable.1 + 1.0), None);
        }
    }

    #[test]
    fn a_text_or_title_somebody_else_changed_at_any_time_does_not_start() {
        let s = stage();
        let edited = with(|n| {
            n["editor"] = json!({"login": "me"});
            n["userContentEdits"] =
                json!({"nodes": [{"editor": {"login": "me"}}, {"editor": {"login": "x"}}]});
        });
        assert_eq!(why(&s, &edited), "Changed by x, not by you.");
        let renamed = with(|n| n["renames"] = json!({"nodes": [{"actor": {"login": "x"}}]}));
        assert_eq!(why(&s, &renamed), "Changed by x, not by you.");
        let many = with(|n| n["userContentEdits"] = json!({"pageInfo": {"hasNextPage": true}}));
        assert!(matches!(held(&s, &many), Some(Held::Stuck(_))));
    }

    #[test]
    fn every_page_of_the_search_is_asked_for() {
        let page = |n: u64, next: bool| {
            json!({"data": {"search": {"nodes": [n],
                "pageInfo": {"hasNextPage": next, "endCursor": format!("c{n}")}}}})
        };
        let all = every_page(|after| {
            Ok(match after {
                None => page(1, true),
                Some("c1") => page(2, false),
                other => panic!("{other:?}"),
            })
        });
        assert_eq!(all.unwrap()["data"]["search"]["nodes"], json!([1, 2]));
    }

    #[test]
    fn a_start_is_told_to_others_only_once_the_agent_runs() {
        let mut s = stage();
        let issue = with(|_| {});
        let mut t = task(WORKING, "#12 Snooze", &[12]);
        t.id = "T1".into();
        s.core.tasks.list.push(t);
        s.core.tasks.starting.insert("T1".into());
        s.core
            .tasks
            .begun
            .insert(issue.key(), Begun::here(at(LATER)));
        assert_eq!(s.core.begun_for_others(), json!({}));
        s.core.tasks.starting.clear();
        assert!(s.core.begun_for_others()[issue.key()].is_object());
    }

    #[test]
    fn a_task_that_never_got_an_agent_did_not_start_its_issue() {
        let mut s = stage();
        let mut t = task(STOPPED, "#12 Snooze", &[12]);
        (t.at, t.error) = (at(LATER), Some("git failed".into()));
        s.core.tasks.list.push(t);
        assert_eq!(held(&s, &with(|_| {})), None);
        s.core.tasks.list[0].error = None;
        assert!(why(&s, &with(|_| {})).contains("started before"));
    }

    #[test]
    fn a_stuck_issue_is_left_only_to_a_computer_that_finds_it_stuck() {
        let mut s = stage();
        let issue = with(|_| {});
        s.core.queue.found = Some(vec![issue.clone()]);
        let stuck = || vec![(issue.key(), "title".to_string(), "why".to_string())];
        let other = |stuck: Vec<String>| Other {
            on: true,
            stuck,
            ..Other::default()
        };
        s.core
            .queue
            .others
            .insert("a".into(), other(vec![issue.key()]));
        s.core.tell_stuck(stuck(), 0.0);
        s.core.tell_stuck(stuck(), LEFT + 1.0);
        assert!(s.core.queue.told.is_empty());
        s.core.queue.others.insert("a".into(), other(Vec::new()));
        s.core.tell_stuck(stuck(), 0.0);
        assert!(s.core.queue.told.is_empty());
        s.core.tell_stuck(stuck(), LEFT + 1.0);
        assert_eq!(s.core.queue.told[&issue.key()], "why");
        s.core.tell_stuck(Vec::new(), LEFT + 2.0);
        assert_eq!(s.core.queue.told.len(), 1, "it is still on the list");
        s.core.queue.found = Some(Vec::new());
        s.core.tell_stuck(Vec::new(), LEFT + 3.0);
        assert!(s.core.queue.told.is_empty());
    }

    #[test]
    fn github_that_gives_no_answer_starts_nothing() {
        let mut s = stage();
        s.core.queue.asking = true;
        let down = Err(Trouble::passing("gh failed: HTTP 502"));
        s.core.queue_stands(down, "start", Vec::new(), bus::now());
        assert!(!s.core.queue.asking && s.core.tasks.list.is_empty());
        assert_eq!(s.core.queue.shown()["error"], "gh failed: HTTP 502");
        assert!(s.core.queue.at > bus::now());
        let half = json!({"data": {"viewer": {"login": "me"}, "search": null}});
        assert!(answered(&half, "start").is_err());
    }
}
