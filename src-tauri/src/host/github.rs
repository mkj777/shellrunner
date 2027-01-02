//! The pull requests of an agent's branch, asked through `gh`.

use serde_json::{json, Value};
use std::collections::{btree_map::Entry, BTreeMap, BTreeSet, HashMap};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use super::checks::{Red, Report};
use super::conflicts::Open;
use crate::model::{Checks, PullRequest};
use crate::worked::Head;

const ANSWERS_WITHIN: Duration = Duration::from_secs(30);
/// How many branches go into one question; GitHub counts up to that many as a single point.
const AT_ONCE: usize = 90;
/// How many open pull requests of a branch are asked about their checks; forks may have one too.
const OPEN: usize = 3;

/// Why `gh` gave no answer.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Trouble {
    pub said: String,
    /// Only the user can change it: `gh` is missing or not signed in.
    pub lasting: bool,
}

impl Trouble {
    fn lasting(said: &str) -> Trouble {
        Trouble {
            said: said.into(),
            lasting: true,
        }
    }

    pub(super) fn passing(said: impl Into<String>) -> Trouble {
        Trouble {
            said: said.into(),
            lasting: false,
        }
    }
}

/// The GitHub CLI; test builds may name a stand-in.
pub(super) fn gh() -> Command {
    let fake = cfg!(debug_assertions)
        .then(|| std::env::var("SHELLRUNNER_GH").ok())
        .flatten();
    let mut cmd = crate::proc::command(fake.as_deref().unwrap_or("gh"));
    cmd.env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1");
    cmd
}

/// What `gh` prints, if it ends in time and succeeds.
pub(super) fn output(cmd: Command, within: Duration) -> Result<String, Trouble> {
    let (status, out, err) = finished(cmd, within)?;
    match status.success() {
        true => Ok(out),
        false => Err(trouble_of(status, &err)),
    }
}

/// How `gh` ended and what it printed, if it ends in time.
fn finished(mut cmd: Command, within: Duration) -> Result<(ExitStatus, String, String), Trouble> {
    use std::io::Read;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Trouble::lasting("gh is not installed"),
            _ => Trouble::passing(format!("gh could not start: {e}")),
        })?;
    // Read while it runs: a long answer would fill the pipe and stop it.
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut all = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut all);
            }
            String::from_utf8_lossy(&all).trim().to_string()
        })
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as _));
    let err = read(child.stderr.take().map(|p| Box::new(p) as _));
    let until = Instant::now() + within;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Trouble::passing("gh did not answer in time"));
            }
        }
    };
    let text = |of: std::thread::JoinHandle<String>| of.join().unwrap_or_default();
    Ok((status, text(out), text(err)))
}

fn trouble_of(status: ExitStatus, said: &str) -> Trouble {
    let signed_out = ["gh auth login", "HTTP 401", "Bad credentials"]
        .iter()
        .any(|s| said.contains(s));
    if status.code() == Some(4) || signed_out {
        return Trouble::lasting("gh is not signed in");
    }
    Trouble::passing(format!(
        "gh failed: {}",
        said.chars().take(300).collect::<String>()
    ))
}

/// Owner and name of a project that is a GitHub repository.
pub(super) fn repository(project: &str) -> Option<(&str, &str)> {
    let valid = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    project
        .split_once('/')
        .filter(|(owner, name)| valid(owner) && valid(name))
}

/// A branch or the number of a pull request, by the `owner/repo` it is in.
pub(super) type Branch = (String, Head);
/// The pull requests of each branch.
pub(super) type Lists = HashMap<Branch, Vec<Value>>;

/// What GitHub said to one question.
#[derive(Default)]
pub(super) struct Answers {
    pub lists: Lists,
    /// All open pull requests of the repositories that were asked for them.
    pub open: HashMap<String, Vec<Open>>,
    pub quota: Option<Quota>,
}

/// What is left of the questions GitHub answers in an hour, to shellrunner and all agents together.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Quota {
    pub left: f64,
    pub limit: f64,
    /// When it is full again, in seconds.
    pub resets: f64,
}

const NEWEST: &str = "orderBy:{field:CREATED_AT,direction:DESC}";
/// The checks of the newest commit, and the workflows that run for it: a job that waits for another
/// has no check yet, but its workflow is not done.
const CHECKS: &str = "fragment c on PullRequest{mergeable baseRefName baseRef{target{oid}} commits(last:1){nodes{commit{oid checkSuites(first:20){nodes{databaseId createdAt status conclusion workflowRun{event workflow{name}}}} statusCheckRollup{contexts(first:100){nodes{__typename ...on CheckRun{name status conclusion startedAt completedAt detailsUrl checkSuite{databaseId workflowRun{workflow{name}}}} ...on StatusContext{context state createdAt targetUrl}}}}}}}}";
/// The workflows of the commits before the newest one too: a review or fixer of one of them may
/// still be at work. Asked only of pull requests with something to fix, as it costs more.
const EARLIER: &str = "fragment e on PullRequest{earlier:commits(last:5){nodes{commit{oid checkSuites(first:20){nodes{status workflowRun{workflow{name}}}}}}}}";

/// All open pull requests of a repository with what they change, as conflicts are solved in turn. Asked
/// only while one has a conflict; fifty of them count as a single point.
const LINE: &str = "line:pullRequests(states:OPEN,first:50,orderBy:{field:UPDATED_AT,direction:DESC}){nodes{number url isDraft mergeable headRefOid baseRefName labels(first:20){nodes{name}} files(first:100){nodes{path}}}}";

/// One question about the pull requests of all `branches`, each with the number of its place, and
/// about all open ones of the repositories in `lines`.
fn question(branches: &[Branch], back: &BTreeSet<Branch>, lines: &BTreeSet<String>) -> String {
    let mut projects: Vec<(&str, Vec<String>)> = Vec::new();
    for (i, (project, head)) in branches.iter().enumerate() {
        let back = back.contains(&branches[i]);
        let more = if back { " ...e" } else { "" };
        let part = match head {
            // Checks only for the open ones: asked for all twenty, a question would cost far more.
            Head::Branch(branch) => format!(
                "b{i}:pullRequests(headRefName:{branch},first:20,{NEWEST}){{nodes{{...p}}}} o{i}:pullRequests(headRefName:{branch},states:OPEN,first:{OPEN},{NEWEST}){{nodes{{number ...c{more}}}}}",
                branch = json!(branch)
            ),
            Head::Number(number) => {
                format!("b{i}:pullRequest(number:{number}){{...p ...c{more}}}")
            }
        };
        match projects.iter_mut().find(|(known, _)| known == project) {
            Some((_, parts)) => parts.push(part),
            None => projects.push((project, vec![part])),
        }
    }
    let asked = projects
        .iter()
        .enumerate()
        .filter_map(|(i, (project, parts))| {
            let (owner, name) = repository(project)?;
            let mut parts = parts.join(" ");
            if lines.contains(*project) {
                parts = format!("{parts} {LINE}");
            }
            Some(format!(
                "r{i}:repository(owner:{},name:{}){{defaultBranchRef{{name}} {parts}}}",
                json!(owner),
                json!(name)
            ))
        });
    let asked = asked.collect::<Vec<_>>().join(" ");
    let earlier = match asked.contains(" ...e}") {
        true => format!(" {EARLIER}"),
        false => String::new(),
    };
    format!(
        "query{{rateLimit{{limit remaining resetAt}} {asked}}} fragment p on PullRequest{{number url state isDraft headRefOid isCrossRepository closedAt}} {CHECKS}{earlier}"
    )
}

/// The pull requests by branch in an answer to `question`. A repository GitHub does not show to
/// this user has none in it. The default branch counts as none: nobody works on a pull request
/// there.
fn answered(answer: &Value, branches: &[Branch]) -> Lists {
    let repositories = answer["data"].as_object();
    let lists = branches.iter().enumerate().filter_map(|(i, branch)| {
        let key = format!("b{i}");
        let mut of = repositories?.values().filter(|r| r.get(&key).is_some());
        let repository = of.next()?;
        let default = repository["defaultBranchRef"]["name"].as_str();
        let list = match (&repository[&key], &branch.1) {
            (_, Head::Branch(name)) if default == Some(name) => Vec::new(),
            (Value::Null, Head::Number(_)) => Vec::new(),
            (found, _) => match found["nodes"].as_array() {
                Some(nodes) => with_checks(own(nodes.clone()), &repository[format!("o{i}")]),
                None => vec![found.get("number").map(|_| found.clone())?],
            },
        };
        Some((branch.clone(), list))
    });
    lists.collect()
}

/// Copies the checks of the open pull requests, asked apart, to those in `list`.
/// Sorts behind every time, as a run that has not started is the newest.
const NOT_STARTED: &str = "~";
/// Seconds after its start in which a check fails that did not compile or broke a rule of a linter;
/// the slow test suites take longer.
const EARLY: f64 = 120.0;
/// How the jobs of mkj777/claude-review start, some of which push.
const REVIEW: &str = "review / ";
/// Its job that waits for all checks and pushes no fix.
const MERGE: &str = "review / merge";

#[derive(Clone, Copy, PartialEq)]
enum Checked {
    Pending,
    Green,
    Red,
}

fn with_checks(mut list: Vec<Value>, open: &Value) -> Vec<Value> {
    for pr in &mut list {
        let mut found = open["nodes"].as_array().into_iter().flatten();
        let Some(found) = found.find(|o| o["number"] == pr["number"]) else {
            continue;
        };
        for key in ["commits", "earlier", "mergeable", "baseRefName", "baseRef"] {
            if let Some(value) = found.get(key) {
                pr[key] = value.clone();
            }
        }
    }
    list
}

/// The latest run of each check of the newest commit, and the workflows that still run for it.
struct Evaluated {
    /// The checks that were cancelled and have no other result.
    cancelled: BTreeSet<String>,
    latest: BTreeMap<(String, String), Latest>,
    open: BTreeSet<String>,
    unstarted: BTreeSet<String>,
}

struct Latest {
    at: String,
    now: Checked,
    link: String,
    /// It failed within `EARLY`.
    early: bool,
}

fn nodes(of: &Value) -> impl Iterator<Item = &Value> {
    of["nodes"].as_array().into_iter().flatten()
}

fn workflow_of(suite: &Value) -> Option<String> {
    Some(
        suite["workflowRun"]["workflow"]["name"]
            .as_str()?
            .to_string(),
    )
}

/// The workflows of a commit that are not done. A suite of an app without a workflow may stay
/// queued for ever.
fn open_workflows(commit: &Value) -> impl Iterator<Item = String> + '_ {
    nodes(&commit["checkSuites"])
        .filter(|s| s["status"] != "COMPLETED")
        .filter_map(workflow_of)
}

fn is_result(check: &Value) -> bool {
    check["status"] == "COMPLETED"
        && !matches!(
            check["conclusion"].as_str(),
            Some("SKIPPED" | "NEUTRAL" | "CANCELLED")
        )
}

/// The name of a job without its matrix: one cancelled before it started is called
/// `rust (${{ matrix.os }})`, or just `rust`, and not `rust (macos-latest)`.
fn job(check: &Value) -> &str {
    let name = check["name"].as_str().unwrap_or_default();
    name.split(" (").next().unwrap_or(name)
}

/// The checks of `commit` without what a run of a workflow left behind that another run of it
/// replaced: everything red once a newer run is on its way. Of a cancelled run, a cancelled check
/// is replaced if another run has a result for its job, or skipped it as a matrix it never
/// expanded; what failed because of a cancelled check, if another run has a result for one of them.
fn standing(commit: &Value) -> Vec<&Value> {
    let suites: Vec<&Value> = nodes(&commit["checkSuites"])
        .filter(|s| s["databaseId"].is_u64() && workflow_of(s).is_some())
        .collect();
    let checks: Vec<&Value> = nodes(&commit["statusCheckRollup"]["contexts"]).collect();
    let of = |suite: &Value| {
        let id = suite["databaseId"].clone();
        let checks = checks.iter().copied();
        checks.filter(move |c| c["checkSuite"]["databaseId"] == id)
    };
    let age = |s: &Value| {
        let at = s["createdAt"].as_str().unwrap_or_default().to_string();
        (at, s["databaseId"].as_u64())
    };
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let left_behind = |check: &Value| {
        let id = &check["checkSuite"]["databaseId"];
        let Some(suite) = suites.iter().find(|s| s["databaseId"] == *id) else {
            return false;
        };
        let red = check["status"] == "COMPLETED"
            && !matches!(
                check["conclusion"].as_str(),
                Some("SUCCESS" | "SKIPPED" | "NEUTRAL")
            );
        let others = suites
            .iter()
            .filter(|s| s["databaseId"] != *id && s["workflowRun"] == suite["workflowRun"]);
        if !red || suite["status"] != "COMPLETED" {
            return false;
        }
        if others
            .clone()
            .any(|s| s["status"] != "COMPLETED" && age(s) > age(suite))
        {
            return true;
        }
        let cancelled = || of(suite).filter(|c| c["conclusion"] == "CANCELLED");
        let since = cancelled().map(|c| text(&c["completedAt"])).min();
        let after = since.is_some_and(|at| text(&check["startedAt"]) >= at);
        if suite["conclusion"] != "CANCELLED" {
            return false;
        }
        let mut others = others.filter(|s| s["conclusion"] != "CANCELLED");
        let unexpanded = |c: &Value| c["name"].as_str().is_some_and(|n| n.contains("${{"));
        let made_up = |c: &Value, r: &Value| {
            let skipped = r["conclusion"] == "SKIPPED" && (unexpanded(c) || unexpanded(r));
            job(c) == job(r) && (is_result(r) || skipped)
        };
        match check["conclusion"] == "CANCELLED" {
            true => others.any(|s| of(s).any(|r| made_up(check, r))),
            false => {
                after
                    && others.any(|s| {
                        of(s).any(|r| is_result(r) && cancelled().any(|c| job(c) == job(r)))
                    })
            }
        }
    };
    let kept = checks.iter().copied().filter(|c| !left_behind(c));
    kept.collect()
}

/// Of several runs of a check the latest counts, skipped ones not at all.
fn evaluated(pr: &Value) -> Evaluated {
    let commit = &pr["commits"]["nodes"][0]["commit"];
    let skipped = |c: &Value| matches!(c["conclusion"].as_str(), Some("SKIPPED" | "NEUTRAL"));
    let open: BTreeSet<String> = open_workflows(commit).collect();
    let mut latest: BTreeMap<(String, String), Latest> = BTreeMap::new();
    let mut cancelled_ones = BTreeSet::new();
    for check in standing(commit) {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let run = check["__typename"] == "CheckRun";
        let pending = match run {
            true => check["status"] != "COMPLETED",
            false => matches!(check["state"].as_str(), Some("PENDING" | "EXPECTED")),
        };
        let workflow = text(&check["checkSuite"]["workflowRun"]["workflow"]["name"]);
        let cancelled = check["conclusion"] == "CANCELLED";
        // A run that is cancelled for a new one leaves results behind before the new one has all its checks.
        let replaced = cancelled && open.contains(&workflow);
        if !pending && (skipped(check) || replaced) {
            continue;
        }
        let (name, mut at, green, link) = match run {
            true => (
                text(&check["name"]),
                text(&check["startedAt"]),
                check["conclusion"] == "SUCCESS",
                text(&check["detailsUrl"]),
            ),
            false => (
                text(&check["context"]),
                text(&check["createdAt"]),
                check["state"] == "SUCCESS",
                text(&check["targetUrl"]),
            ),
        };
        if pending && at.is_empty() {
            at = NOT_STARTED.into();
        }
        let now = match (pending, green) {
            (true, _) => Checked::Pending,
            (_, true) => Checked::Green,
            _ => Checked::Red,
        };
        let key = (workflow, name);
        if cancelled {
            cancelled_ones.insert(key);
            continue;
        }
        let time = |key: &str| check[key].as_str().and_then(crate::limits::unix_time);
        let took = time("completedAt").zip(time("startedAt"));
        let early = !pending
            && check["conclusion"] == "FAILURE"
            && took.is_some_and(|(end, start)| end - start <= EARLY);
        let new = Latest {
            at,
            now,
            link,
            early,
        };
        match latest.entry(key) {
            Entry::Vacant(e) => {
                e.insert(new);
            }
            Entry::Occupied(mut e) if new.at >= e.get().at => {
                e.insert(new);
            }
            Entry::Occupied(_) => {}
        }
    }
    let unstarted = nodes(&commit["checkSuites"])
        .filter(|s| s["conclusion"] == "STARTUP_FAILURE")
        .filter_map(workflow_of)
        .collect();
    let cancelled = cancelled_ones.into_iter();
    let cancelled = cancelled.filter(|key| !latest.contains_key(key));
    Evaluated {
        cancelled: cancelled.map(|(_, name)| name).collect(),
        latest,
        open,
        unstarted,
    }
}

impl Evaluated {
    fn is(&self, state: Checked) -> impl Iterator<Item = (&String, &Latest)> {
        let of = self.latest.iter().filter(move |(_, l)| l.now == state);
        of.map(|((_, name), l)| (name, l))
    }

    fn running(&self) -> bool {
        !self.open.is_empty() || self.is(Checked::Pending).next().is_some()
    }

    /// Whether a check failed early and nothing else runs that may push a fix.
    fn early(&self) -> bool {
        let mut failed = self.latest.iter();
        let failed: BTreeSet<&String> = failed
            .by_ref()
            .filter(|((_, name), l)| l.early && !name.starts_with(REVIEW))
            .map(|((workflow, _), _)| workflow)
            .collect();
        let only_merges = |workflow: &String| {
            let pending = self.latest.iter();
            let mut pending = pending
                .filter(|((of, _), l)| of == workflow && l.now == Checked::Pending)
                .map(|((_, name), _)| name == MERGE)
                .peekable();
            pending.peek().is_some() && pending.all(|merge| merge)
        };
        let may_run = |workflow: &String| {
            !workflow.is_empty() && failed.contains(workflow) || only_merges(workflow)
        };
        let pending = self.latest.iter();
        let pending = pending.filter(|(_, l)| l.now == Checked::Pending);
        let mut running = self.open.iter().chain(pending.map(|((of, _), _)| of));
        !failed.is_empty() && running.all(may_run)
    }
}

/// Where the checks of the newest commit of a pull request stand; none without any that ran, or if some were
/// cancelled and none failed. A red one counts before those still running.
fn checks_of(of: &Evaluated) -> Option<Checks> {
    let red = of.is(Checked::Red).map(|(name, _)| name.clone());
    let failed: BTreeSet<String> = red.chain(of.unstarted.iter().cloned()).collect();
    if !failed.is_empty() {
        let failed = failed.into_iter().collect();
        return Some(Checks::Failed { failed });
    }
    match (
        of.running(),
        of.latest.is_empty() || !of.cancelled.is_empty(),
    ) {
        (true, _) => Some(Checks::Running),
        (false, false) => Some(Checks::Passed),
        (false, true) => None,
    }
}

/// None while GitHub does not know.
fn conflict_of(pr: &Value) -> Option<bool> {
    match pr["mergeable"].as_str() {
        Some("CONFLICTING") => Some(true),
        Some("MERGEABLE") => Some(false),
        _ => None,
    }
}

fn is_auto_merge(pr: &Value) -> bool {
    nodes(&pr["labels"]).any(|l| l["name"] == "auto-merge")
}

/// The open pull requests in the answer to `question` of each repository in `lines` that a branch
/// is in; none of one that GitHub did not list.
fn lines_in(
    answer: &Value,
    branches: &[Branch],
    lines: &BTreeSet<String>,
) -> HashMap<String, Vec<Open>> {
    let open = |pr: &Value| {
        let text = |key: &str| pr[key].as_str().unwrap_or_default().to_string();
        let files = nodes(&pr["files"]).filter_map(|f| f["path"].as_str());
        Some(Open {
            number: pr["number"].as_u64()?,
            url: pr["url"].as_str()?.to_string(),
            draft: pr["isDraft"] == true,
            auto_merge: is_auto_merge(pr),
            head: text("headRefOid"),
            base: text("baseRefName"),
            conflict: conflict_of(pr),
            files: files.map(str::to_string).collect(),
        })
    };
    let of = lines.iter().filter_map(|project| {
        let place = branches.iter().position(|(p, _)| p == project)?;
        let key = format!("b{place}");
        let mut found = answer["data"].as_object()?.values();
        let repository = found.find(|r| r.get(&key).is_some())?;
        let list = nodes(&repository["line"]).filter_map(open).collect();
        Some((project.clone(), list))
    });
    of.collect()
}

/// What the newest commit of an open pull request needs from its agent.
pub(super) fn report(list: &[Value]) -> Option<Report> {
    let pr = list.iter().find(|pr| pr["state"] == "OPEN")?;
    let commit = &pr["commits"]["nodes"][0]["commit"];
    let of = evaluated(pr);
    let mut red: Vec<Red> = of
        .is(Checked::Red)
        .map(|(name, l)| Red {
            name: name.clone(),
            link: l.link.clone(),
        })
        .collect();
    red.extend(of.unstarted.iter().map(|name| Red {
        name: name.clone(),
        link: String::new(),
    }));
    let busy_before = pr.get("earlier").map(|earlier| {
        nodes(earlier)
            .filter(|n| n["commit"]["oid"] != commit["oid"])
            .any(|n| open_workflows(&n["commit"]).next().is_some())
    });
    Some(Report {
        number: pr["number"].as_u64()?,
        url: pr["url"].as_str()?.to_string(),
        draft: pr["isDraft"] == true,
        head: commit["oid"].as_str()?.to_string(),
        base: pr["baseRefName"].as_str().unwrap_or_default().to_string(),
        base_head: pr["baseRef"]["target"]["oid"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        passed: checks_of(&of) == Some(Checks::Passed),
        running: of.running(),
        early: of.early(),
        red,
        conflict: conflict_of(pr),
        turn: None,
        busy_before,
    })
}

pub(super) fn quota_of(answer: &Value) -> Option<Quota> {
    let said = &answer["data"]["rateLimit"];
    Some(Quota {
        left: said["remaining"].as_f64()?,
        limit: said["limit"].as_f64()?,
        resets: crate::limits::unix_time(said["resetAt"].as_str()?)?,
    })
}

/// What GitHub answers to one question.
pub(super) fn graphql(query: &str) -> Result<Value, Trouble> {
    let mut cmd = gh();
    cmd.args(["api", "graphql", "--hostname", "github.com", "-f"])
        .arg(format!("query={query}"));
    let (status, out, err) = finished(cmd, ANSWERS_WITHIN)?;
    // `gh` fails when GitHub left out a single repository, and still prints the others.
    let answer = serde_json::from_str::<Value>(&out)
        .ok()
        .filter(|a| a["data"].is_object());
    answer.ok_or_else(|| match status.success() {
        true => Trouble::passing("gh gave no answer"),
        false => trouble_of(status, &err),
    })
}

/// A change over the REST interface; the fields go in a file.
pub(super) fn rest(method: &str, path: &str, fields: &Value) -> Result<String, Trouble> {
    let mut cmd = gh();
    cmd.args(["api", "--hostname", "github.com", "-X", method, path]);
    if fields.is_null() {
        return output(cmd, ANSWERS_WITHIN);
    }
    let file = std::env::temp_dir().join(format!("shellrunner-{}.json", crate::bus::unique()));
    std::fs::write(&file, fields.to_string())
        .map_err(|e| Trouble::passing(format!("The change could not be written down: {e}")))?;
    cmd.arg("--input").arg(&file);
    let said = output(cmd, ANSWERS_WITHIN);
    let _ = std::fs::remove_file(&file);
    said
}

/// The pull requests of all `branches`, asked together, and all open ones of the repositories in
/// `lines`.
pub(super) fn pull_requests_of(
    branches: &[Branch],
    back: &BTreeSet<Branch>,
    lines: &BTreeSet<String>,
) -> Result<Answers, Trouble> {
    let mut all = Answers::default();
    let mut lines = lines.clone();
    for some in branches.chunks(AT_ONCE) {
        let answer = graphql(&question(some, back, &lines))?;
        all.lists.extend(answered(&answer, some));
        all.open.extend(lines_in(&answer, some, &lines));
        lines.retain(|project| !all.open.contains_key(project));
        all.quota = quota_of(&answer).or(all.quota);
    }
    Ok(all)
}

/// An open pull request of the user, in a repository they may write to.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Mine {
    pub number: u64,
    pub url: String,
    pub title: String,
    pub project: String,
    pub draft: bool,
    /// It has the label `auto-merge`.
    pub auto_merge: bool,
    /// GitHub refuses to merge it for a conflict.
    pub conflict: bool,
    pub running: bool,
    pub red: bool,
    /// When its newest commit was made.
    pub pushed: Option<f64>,
    /// Why mkj777/claude-review will not merge it, and since when.
    pub stopped: Option<(String, f64)>,
    /// Its newest commit.
    pub head: String,
    pub branch: String,
    /// It comes from a copy of the repository.
    pub fork: bool,
    pub added: u64,
    pub removed: u64,
    pub updated: Option<f64>,
}

const MINE: &str = "query{rateLimit{limit remaining resetAt} search(query:\"is:pr is:open author:@me archived:false sort:updated-desc\",type:ISSUE,first:100){nodes{...on PullRequest{number url title isDraft mergeable headRefOid headRefName isCrossRepository additions deletions updatedAt repository{nameWithOwner viewerPermission} labels(first:20){nodes{name}} comments(last:10){nodes{createdAt body author{login}}} commits(last:1){nodes{commit{committedDate statusCheckRollup{state}}}}}}}}";
/// How the line for programs starts in a comment of mkj777/claude-review.
const MERGE_STATE: &str = "<!-- claude-review-merge ";

fn mine_of(pr: &Value) -> Option<Mine> {
    let writes = pr["repository"]["viewerPermission"].as_str();
    if !matches!(writes, Some("ADMIN" | "MAINTAIN" | "WRITE")) {
        return None;
    }
    let commit = &pr["commits"]["nodes"][0]["commit"];
    let time = |v: &Value| v.as_str().and_then(crate::limits::unix_time);
    let state = commit["statusCheckRollup"]["state"].as_str();
    let said = nodes(&pr["comments"])
        .filter(|c| c["author"]["login"] == "github-actions")
        .filter_map(|c| {
            let (text, state) = c["body"].as_str()?.rsplit_once(MERGE_STATE)?;
            let state = state.split("-->").next()?.trim();
            let state: Value = serde_json::from_str(state).ok()?;
            Some((state, text, time(&c["createdAt"])?))
        })
        .last();
    let stopped = said
        .filter(|(state, ..)| state["state"] == "stopped")
        .map(|(_, text, at)| (super::tasks::text(&json!(text), 300), at));
    Some(Mine {
        number: pr["number"].as_u64()?,
        url: pr["url"].as_str()?.to_string(),
        title: super::tasks::text(&pr["title"], 200),
        project: pr["repository"]["nameWithOwner"].as_str()?.to_string(),
        draft: pr["isDraft"] == true,
        auto_merge: is_auto_merge(pr),
        conflict: pr["mergeable"] == "CONFLICTING",
        running: matches!(state, Some("PENDING" | "EXPECTED")),
        red: matches!(state, Some("FAILURE" | "ERROR")),
        pushed: time(&commit["committedDate"]),
        stopped,
        head: pr["headRefOid"].as_str().unwrap_or("").to_string(),
        branch: pr["headRefName"].as_str().unwrap_or("").to_string(),
        fork: pr["isCrossRepository"] == true,
        added: pr["additions"].as_u64().unwrap_or(0),
        removed: pr["deletions"].as_u64().unwrap_or(0),
        updated: time(&pr["updatedAt"]),
    })
}

/// The open pull requests of the user in all repositories, and what is left of the quota.
pub(super) fn mine() -> Result<(Vec<Mine>, Option<Quota>), Trouble> {
    let mut cmd = gh();
    cmd.args(["api", "--hostname", "github.com", "graphql", "-f"])
        .arg(format!("query={MINE}"));
    let (status, out, err) = finished(cmd, ANSWERS_WITHIN)?;
    // `gh` fails when GitHub left out a single repository, and still prints the others.
    let answer = serde_json::from_str::<Value>(&out)
        .ok()
        .filter(|a| a["data"]["search"]["nodes"].is_array());
    let Some(answer) = answer else {
        return Err(match status.success() {
            true => Trouble::passing("GitHub gave no list"),
            false => trouble_of(status, &err),
        });
    };
    Ok((
        nodes(&answer["data"]["search"])
            .filter_map(mine_of)
            .collect(),
        quota_of(&answer),
    ))
}

/// The pull requests that do not come from a fork, which may have a branch of the same name.
fn own(mut list: Vec<Value>) -> Vec<Value> {
    list.retain(|pr| pr["isCrossRepository"] != true);
    list
}

/// What became of the pull requests of a branch.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Stand {
    /// There is none.
    Missing,
    Open {
        pr: Value,
        draft: bool,
        checks: Option<Checks>,
        cancelled: Vec<String>,
    },
    Over {
        pr: Value,
        merged: bool,
    },
}

impl Stand {
    /// The pull request as the row of its agent shows it.
    pub(super) fn shown(&self) -> Option<PullRequest> {
        let none = Vec::new;
        let (pr, draft, over, checks, cancelled) = match self {
            Stand::Missing => return None,
            Stand::Open {
                pr,
                draft,
                checks,
                cancelled,
            } => (pr, *draft, None, checks.clone(), cancelled.clone()),
            Stand::Over { pr, merged: true } => (pr, false, Some("merged"), None, none()),
            Stand::Over { pr, .. } => (pr, false, Some("closed"), None, none()),
        };
        Some(PullRequest {
            number: pr["number"].as_u64()?,
            url: pr["url"].as_str()?.to_string(),
            draft,
            over: over.map(Into::into),
            checks,
            cancelled,
        })
    }
}

/// The pull requests of `branch` in the project's own repository, the newest first.
pub(super) fn pull_requests(
    project: &str,
    folder: &str,
    branch: &str,
) -> Result<Vec<Value>, Trouble> {
    let mut cmd = gh();
    cmd.current_dir(folder)
        .args(["pr", "list", "--head", branch, "--state", "all"])
        .args(["--limit", "20", "--json"])
        .arg("number,url,state,isDraft,headRefOid,isCrossRepository,closedAt");
    if repository(project).is_some() {
        cmd.args(["--repo", project]);
    }
    let found = output(cmd, ANSWERS_WITHIN)?;
    let list = serde_json::from_str(&found).map_err(|_| Trouble::passing("gh gave no list"))?;
    Ok(own(list))
}

pub(super) fn stand_of(list: &[Value]) -> Stand {
    let named = |pr: &Value| json!({"number": pr["number"], "url": pr["url"]});
    let with = |state: &str| list.iter().find(|pr| pr["state"] == state);
    if let Some(pr) = with("OPEN") {
        let of = evaluated(pr);
        return Stand::Open {
            pr: named(pr),
            draft: pr["isDraft"] == true,
            checks: checks_of(&of),
            cancelled: of.cancelled.into_iter().collect(),
        };
    }
    match with("MERGED").or(with("CLOSED")) {
        Some(pr) => Stand::Over {
            pr: named(pr),
            merged: pr["state"] == "MERGED",
        },
        None => Stand::Missing,
    }
}

/// Where the pull requests stand, and whether the one that is over lacks some of the work. One that
/// has all of it, as `covers` says, is chosen before one that does not.
fn chosen(list: Vec<Value>, covers: impl Fn(&Value) -> bool) -> (Stand, bool) {
    let (with_all, others): (Vec<Value>, Vec<Value>) = list
        .into_iter()
        .partition(|pr| pr["state"] == "OPEN" || covers(pr));
    match stand_of(&with_all) {
        Stand::Missing => {
            let stand = stand_of(&others);
            let ahead = stand != Stand::Missing;
            (stand, ahead)
        }
        stand => (stand, false),
    }
}

/// What became of the pull requests in `list`, and whether there is work that came after. One
/// that is over is left out unless `counts`.
pub(super) fn stand(
    mut list: Vec<Value>,
    counts: impl Fn(&Value) -> bool,
    covers: impl Fn(&Value) -> bool,
) -> (Stand, bool) {
    list.retain(|pr| pr["state"] == "OPEN" || counts(pr));
    chosen(list, covers)
}

/// The heads of the pull requests of `branch` that are over, which GitHub keeps for good, also of a
/// deleted branch; none if it could not be asked.
pub(super) fn kept_heads(project: &str, folder: &str, branch: &str) -> Option<Vec<String>> {
    let list = match pull_requests(project, folder, branch) {
        Ok(list) => list,
        Err(_) if repository(project).is_some() => return None,
        Err(_) => Vec::new(),
    };
    Some(heads_over(&list))
}

/// The heads of the merged pull requests in `list`, and of those closed without a merge unless
/// another one is open.
fn heads_over(list: &[Value]) -> Vec<String> {
    let open = list.iter().any(|pr| pr["state"] == "OPEN");
    list.iter()
        .filter(|pr| pr["state"] == "MERGED" || (pr["state"] == "CLOSED" && !open))
        .filter_map(|pr| pr["headRefOid"].as_str().map(str::to_owned))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pull_request_of_the_user_says_why_it_is_not_merged() {
        let pr = |labels: Value, comments: Value, may: &str| {
            json!({"number": 7, "url": "u7", "title": "Faster", "isDraft": false,
                "repository": {"nameWithOwner": "o/app", "viewerPermission": may},
                "labels": {"nodes": labels}, "comments": {"nodes": comments},
                "commits": {"nodes": [{"commit": {"committedDate": "2026-12-29T10:00:00Z",
                    "statusCheckRollup": {"state": "SUCCESS"}}}]}})
        };
        let said = |login: &str, state: &str| {
            json!({"author": {"login": login}, "createdAt": "2026-12-29T11:00:00Z",
                "body": format!("A finding is open.\n\n<!-- claude-review-merge {{\"state\":\"{state}\"}} -->")})
        };
        let stopped = said("github-actions", "stopped");
        let m = mine_of(&pr(json!([]), json!([stopped]), "ADMIN")).unwrap();
        assert_eq!(m.stopped.unwrap().0, "A finding is open.");
        assert!(!m.auto_merge && !m.draft && !m.running && !m.red && m.pushed.is_some());
        let later = json!([stopped, said("github-actions", "waiting")]);
        let label = json!([{"name": "auto-merge"}]);
        let m = mine_of(&pr(label, later, "WRITE")).unwrap();
        assert!(m.auto_merge && m.stopped.is_none());
        let other = mine_of(&pr(
            json!([]),
            json!([said("somebody", "stopped")]),
            "ADMIN",
        ));
        assert_eq!(other.unwrap().stopped, None);
        assert_eq!(mine_of(&pr(json!([]), json!([]), "READ")), None);
    }

    #[test]
    fn all_open_ones_are_asked_for_only_in_a_repository_with_a_conflict() {
        let branch = |project: &str| (project.to_string(), Head::Branch("x".into()));
        let branches = [branch("o/other"), branch("o/app")];
        let lines = BTreeSet::from(["o/app".to_string()]);
        let asked = question(&branches, &BTreeSet::new(), &lines);
        assert_eq!(asked.matches("line:pullRequests").count(), 1);
        assert!(asked.find("line:").unwrap() > asked.find("\"app\"").unwrap());

        let pr = json!({"number": 7, "url": "u7", "isDraft": false, "mergeable": "UNKNOWN",
            "headRefOid": "abc", "baseRefName": "main",
            "labels": {"nodes": [{"name": "auto-merge"}]},
            "files": {"nodes": [{"path": "src/a.rs"}]}});
        let answer = json!({"data": {"r0": {"b0": {"nodes": []}},
            "r1": {"b1": {"nodes": []}, "line": {"nodes": [pr]}}}});
        let open = lines_in(&answer, &branches, &lines);
        let expected = Open {
            number: 7,
            url: "u7".into(),
            auto_merge: true,
            head: "abc".into(),
            base: "main".into(),
            files: BTreeSet::from(["src/a.rs".to_string()]),
            ..Open::default()
        };
        assert_eq!(open, HashMap::from([("o/app".to_string(), vec![expected])]));
        let silent = json!({"data": {"r1": {"b1": {"nodes": []}, "line": null}}});
        let none = HashMap::from([("o/app".to_string(), Vec::new())]);
        assert_eq!(lines_in(&silent, &branches, &lines), none);
    }

    #[test]
    fn a_discarded_pull_request_counts_unless_another_is_open() {
        let pr = |state: &str| json!({"state": state, "headRefOid": state});
        let (open, merged, closed) = (pr("OPEN"), pr("MERGED"), pr("CLOSED"));
        assert_eq!(
            heads_over(&[merged.clone(), closed.clone()]),
            ["MERGED", "CLOSED"]
        );
        assert_eq!(heads_over(&[open.clone(), merged, closed]), ["MERGED"]);
        assert!(heads_over(&[open]).is_empty());
    }

    #[test]
    fn a_row_shows_whether_its_pull_request_is_a_draft_or_over() {
        let pr = json!({"number": 7, "url": "u"});
        let shown = |draft: bool, over: Option<&str>| {
            Some(PullRequest {
                number: 7,
                url: "u".into(),
                draft,
                over: over.map(Into::into),
                checks: None,
                cancelled: Vec::new(),
            })
        };
        for draft in [true, false] {
            let pr = pr.clone();
            let open = Stand::Open {
                pr,
                draft,
                checks: None,
                cancelled: Vec::new(),
            };
            assert_eq!(open.shown(), shown(draft, None));
        }
        for (merged, over) in [(true, "merged"), (false, "closed")] {
            let pr = pr.clone();
            assert_eq!(Stand::Over { pr, merged }.shown(), shown(false, Some(over)));
        }
        assert_eq!(Stand::Missing.shown(), None);
    }

    #[test]
    fn all_branches_are_asked_about_in_one_question() {
        let of = |project: &str, branch: &str| (project.to_string(), Head::Branch(branch.into()));
        let branches = [
            of("o/one", "a"),
            of("o/two", "say \"hi\""),
            of("o/one", "c"),
            of("o/hidden", "d"),
            ("o/one".to_string(), Head::Number(9)),
            of("o/one", "main"),
        ];
        let asked = question(&branches, &BTreeSet::new(), &BTreeSet::new());
        assert!(!asked.contains("earlier:"));
        let back: BTreeSet<Branch> = [branches[0].clone(), branches[4].clone()].into();
        let more = question(&branches, &back, &BTreeSet::new());
        assert_eq!(more.matches("...e}").count(), 2);
        assert!(more.contains("fragment e on PullRequest{earlier:"));
        assert_eq!(asked.matches(":repository(").count(), 3);
        assert_eq!(asked.matches(":pullRequests(").count(), 10);
        assert_eq!(asked.matches("states:OPEN").count(), 5);
        assert!(asked.contains(r#"b1:pullRequests(headRefName:"say \"hi\"","#));
        assert!(asked.contains("b4:pullRequest(number:9){"));
        assert!(!asked.contains('\n'));

        let pr = |n: u32, fork: bool| json!({"number": n, "isCrossRepository": fork});
        let answer = json!({"data": {
            "rateLimit": {"limit": 5000, "remaining": 4000, "resetAt": "1970-01-01T00:01:00Z"},
            "r0": {"defaultBranchRef": {"name": "main"}, "b0": {"nodes": [pr(1, true), pr(2, false)]},
                "b2": {"nodes": []}, "b4": pr(9, true), "b5": {"nodes": [pr(8, false)]}},
            "r1": {"b1": {"nodes": [pr(3, false)]}},
            "r2": null,
        }, "errors": [{"type": "NOT_FOUND"}]});
        let found = answered(&answer, &branches);
        assert_eq!(found[&branches[0]], [pr(2, false)]);
        assert_eq!(found[&branches[1]], [pr(3, false)]);
        assert!(found[&branches[2]].is_empty());
        assert!(!found.contains_key(&branches[3]));
        assert_eq!(found[&branches[4]], [pr(9, true)]);
        assert!(found[&branches[5]].is_empty(), "the default branch");
        let quota = quota_of(&answer).unwrap();
        assert_eq!(
            (quota.left, quota.limit, quota.resets),
            (4000.0, 5000.0, 60.0)
        );
    }

    fn run(name: &str, status: &str, conclusion: &str, at: &str) -> Value {
        json!({"__typename": "CheckRun", "name": name, "status": status, "conclusion": conclusion,
            "startedAt": at, "checkSuite": {"workflowRun": {"workflow": {"name": "CI"}}}})
    }

    fn done(name: &str, conclusion: &str, at: &str) -> Value {
        run(name, "COMPLETED", conclusion, at)
    }

    fn of(suites: &[(&str, &str)], checks: Vec<Value>) -> Option<Checks> {
        let suites: Vec<Value> = suites
            .iter()
            .map(|(status, conclusion)| {
                json!({"status": status, "conclusion": conclusion,
                    "workflowRun": {"workflow": {"name": "CI"}}})
            })
            .collect();
        checks_of(&evaluated(&json!({"commits": {"nodes": [{"commit": {
            "checkSuites": {"nodes": suites},
            "statusCheckRollup": {"contexts": {"nodes": checks}},
        }}]}})))
    }

    #[test]
    fn checks_run_pass_fail_or_say_nothing() {
        let over = [("COMPLETED", "SUCCESS")];
        let green = done("test", "SUCCESS", "2");
        let failed = |name: &str| {
            Some(Checks::Failed {
                failed: vec![name.into()],
            })
        };
        assert_eq!(checks_of(&evaluated(&json!({"number": 1}))), None);
        assert_eq!(of(&[], vec![]), None);
        assert_eq!(of(&over, vec![done("review", "SKIPPED", "1")]), None);
        assert_eq!(of(&over, vec![green.clone()]), Some(Checks::Passed));
        for status in ["QUEUED", "IN_PROGRESS", "WAITING", "PENDING"] {
            let open = run("lint", status, "", "");
            assert_eq!(of(&over, vec![green.clone(), open]), Some(Checks::Running));
        }
        let status = |state: &str| json!({"__typename": "StatusContext", "context": "deploy", "state": state, "createdAt": "1"});
        assert_eq!(of(&[], vec![status("PENDING")]), Some(Checks::Running));
        assert_eq!(of(&[], vec![status("SUCCESS")]), Some(Checks::Passed));
        assert_eq!(of(&[], vec![status("ERROR")]), failed("deploy"));
        for conclusion in ["FAILURE", "TIMED_OUT", "ACTION_REQUIRED"] {
            let red = done("lint", conclusion, "1");
            assert_eq!(of(&over, vec![green.clone(), red]), failed("lint"));
        }
        let cancelled = done("ios", "CANCELLED", "1");
        assert_eq!(of(&over, vec![green, cancelled]), None);
        let still = run("e2e", "IN_PROGRESS", "", "");
        assert_eq!(
            of(&over, vec![done("lint", "FAILURE", "1"), still]),
            failed("lint")
        );
        assert_eq!(
            of(&[("COMPLETED", "STARTUP_FAILURE")], vec![]),
            failed("CI")
        );
    }

    #[test]
    fn the_latest_run_of_a_check_counts_and_skipped_ones_do_not() {
        let over = [("COMPLETED", "SUCCESS")];
        let checks = vec![
            done("test", "SUCCESS", "2"),
            done("test", "CANCELLED", "1"),
            done("lint", "FAILURE", "1"),
            done("lint", "SUCCESS", "3"),
            done("docs", "SKIPPED", "3"),
        ];
        assert_eq!(of(&over, checks), Some(Checks::Passed));
        let checks = vec![done("test", "FAILURE", "1"), done("test", "SKIPPED", "2")];
        assert!(matches!(of(&over, checks), Some(Checks::Failed { .. })));
        for (status, at) in [("QUEUED", ""), ("IN_PROGRESS", "2")] {
            let checks = vec![run("test", status, "", at), done("test", "FAILURE", "1")];
            assert_eq!(of(&over, checks), Some(Checks::Running));
        }
        let cancelled = vec![done("test", "CANCELLED", "1")];
        let again = [("COMPLETED", "CANCELLED"), ("QUEUED", "")];
        assert_eq!(of(&again, cancelled), Some(Checks::Running));
    }

    /// Runs of the workflow `CI` on one commit, as GitHub answered for pull requests of this
    /// repository: conclusion of the run, then name, conclusion, start and end of its jobs.
    type Run<'a> = (&'a str, &'a [(&'a str, &'a str, u32, u32)]);

    fn of_runs(runs: &[Run]) -> (Option<Checks>, Vec<String>, usize) {
        let at = |secs: u32| format!("2026-12-21T23:{:02}:{:02}Z", secs / 60, secs % 60);
        let ci = json!({"event": "pull_request", "workflow": {"name": "CI"}});
        let status = |conclusion: &str| match conclusion {
            "" => "IN_PROGRESS",
            _ => "COMPLETED",
        };
        let (mut suites, mut checks) = (Vec::new(), Vec::new());
        for (id, (conclusion, jobs)) in runs.iter().enumerate() {
            suites.push(json!({"databaseId": id, "createdAt": at(id as u32),
                "status": status(conclusion), "conclusion": conclusion, "workflowRun": ci}));
            for (name, conclusion, start, end) in *jobs {
                let mut check = run(name, status(conclusion), conclusion, &at(*start));
                check["completedAt"] = json!(at(*end));
                check["checkSuite"]["databaseId"] = json!(id);
                checks.push(check);
            }
        }
        let pr = json!({"number": 7, "url": "u", "state": "OPEN", "isDraft": false,
            "commits": {"nodes": [{"commit": {"oid": "abc", "checkSuites": {"nodes": suites},
                "statusCheckRollup": {"contexts": {"nodes": checks}}}}]}});
        let red = report(std::slice::from_ref(&pr)).unwrap().red.len();
        let shown = stand_of(&[pr]).shown().unwrap();
        (shown.checks, shown.cancelled, red)
    }

    /// #122, red for over an hour until the next push: cancelled before its matrix was known.
    const CUT_OFF: Run = (
        "CANCELLED",
        &[
            ("plan", "CANCELLED", 0, 8),
            ("check", "CANCELLED", 9, 8),
            ("rust (${{ matrix.os }})", "CANCELLED", 9, 8),
            ("full (${{ matrix.os }})", "CANCELLED", 9, 8),
            ("check (macos-latest)", "FAILURE", 14, 16),
        ],
    );
    const THROUGH: Run = (
        "SUCCESS",
        &[
            ("plan", "SUCCESS", 24, 28),
            ("check (windows-latest)", "SUCCESS", 30, 210),
            ("rust (windows-latest)", "SUCCESS", 30, 456),
            ("full (${{ matrix.os }})", "SKIPPED", 30, 30),
            ("check (macos-latest)", "SUCCESS", 460, 464),
        ],
    );

    #[test]
    fn a_cancelled_run_leaves_nothing_red_once_another_one_went_through() {
        let passed = (Some(Checks::Passed), vec![], 0);
        assert_eq!(of_runs(&[CUT_OFF, THROUGH]), passed);
        // #217: a label cancelled a second run after the first was green.
        let again: Run = (
            "CANCELLED",
            &[
                ("rust (windows-latest)", "CANCELLED", 500, 520),
                ("check (macos-latest)", "FAILURE", 526, 529),
            ],
        );
        assert_eq!(of_runs(&[THROUGH, again]), passed);
    }

    #[test]
    fn a_newer_run_of_a_workflow_replaces_what_is_red_at_once() {
        // #199 and #202: the last job, which sums up the others, starts minutes later.
        let started: Run = ("", &[("rust (windows-latest)", "", 600, 0)]);
        let failed: Run = ("FAILURE", &[("check (macos-latest)", "FAILURE", 460, 464)]);
        let running = (Some(Checks::Running), vec![], 0);
        assert_eq!(of_runs(&[CUT_OFF, started]), running);
        assert_eq!(of_runs(&[failed, started]), running);
        let red = |found: (Option<Checks>, Vec<String>, usize)| {
            matches!(found.0, Some(Checks::Failed { .. })) && found.2 == 1
        };
        assert!(
            red(of_runs(&[started, failed])),
            "an older run says nothing"
        );
    }

    #[test]
    fn a_failure_stays_red_and_a_check_nobody_ran_again_is_named() {
        // #192: a job ran into its time limit, and the one that sums up failed.
        let out_of_time: Run = (
            "CANCELLED",
            &[
                ("e2e", "CANCELLED", 0, 900),
                ("check (macos-latest)", "FAILURE", 904, 906),
            ],
        );
        let failed = Some(Checks::Failed {
            failed: vec!["check (macos-latest)".into()],
        });
        assert_eq!(of_runs(&[out_of_time]), (failed, vec!["e2e".into()], 1));
        let real: Run = (
            "CANCELLED",
            &[
                ("lint", "FAILURE", 470, 480),
                ("rust (windows-latest)", "CANCELLED", 470, 500),
            ],
        );
        assert_eq!(of_runs(&[THROUGH, real]).2, 1, "it failed by itself");
        // A review that was cancelled is not made up for by a run that only looked at a label.
        let review: Run = ("CANCELLED", &[("review", "CANCELLED", 0, 9)]);
        let label: Run = (
            "SUCCESS",
            &[("start", "SUCCESS", 20, 22), ("review", "SKIPPED", 23, 23)],
        );
        let named = (None, vec!["review".to_string()], 0);
        assert_eq!(of_runs(&[review, label]), named);
        let both: Run = (
            "CANCELLED",
            &[("start", "CANCELLED", 0, 9), ("review", "CANCELLED", 9, 9)],
        );
        assert_eq!(of_runs(&[both, label]), named);
    }

    #[test]
    fn a_failed_check_is_named_once() {
        let of_docs = |mut check: Value| {
            check["checkSuite"]["workflowRun"]["workflow"]["name"] = json!("Docs");
            check
        };
        let checks = vec![
            done("test", "FAILURE", "1"),
            of_docs(done("lint", "FAILURE", "1")),
            of_docs(done("test", "FAILURE", "1")),
        ];
        let failed = vec!["lint".into(), "test".into()];
        assert_eq!(of(&[], checks), Some(Checks::Failed { failed }));
    }

    #[test]
    fn a_job_that_waits_for_another_keeps_the_checks_running() {
        let checks = vec![done("review", "SUCCESS", "1")];
        assert_eq!(of(&[("IN_PROGRESS", "")], checks), Some(Checks::Running));
        let suite = json!({"status": "QUEUED", "conclusion": null, "workflowRun": null});
        let pr = json!({"commits": {"nodes": [{"commit": {"checkSuites": {"nodes": [suite]},
            "statusCheckRollup": null}}]}});
        assert_eq!(checks_of(&evaluated(&pr)), None);
    }

    #[test]
    fn a_report_leaves_out_cancelled_checks_and_sees_an_earlier_workflow() {
        let pr = |checks: Vec<Value>, earlier: &str| {
            let mut pr = json!({"number": 7, "url": "u", "state": "OPEN", "isDraft": false,
                "mergeable": "CONFLICTING", "baseRefName": "main",
                "commits": {"nodes": [{"commit": {"oid": "abc", "checkSuites": {"nodes": []},
                    "statusCheckRollup": {"contexts": {"nodes": checks}}}}]}});
            if !earlier.is_empty() {
                pr["earlier"] = json!({"nodes": [{"commit": {"checkSuites": {"nodes": [
                    {"status": earlier, "workflowRun": {"workflow": {"name": "Review"}}}]}}}]});
            }
            pr
        };
        let mut lint = done("lint", "FAILURE", "1");
        lint["detailsUrl"] = json!("https://github.com/o/r/actions/runs/1/job/2");
        let cancelled = done("e2e", "CANCELLED", "1");
        let found = report(&[pr(vec![lint, cancelled.clone()], "")]).unwrap();
        assert_eq!(found.red.len(), 1);
        assert_eq!(found.red[0].name, "lint");
        assert!(found.red[0].link.ends_with("/job/2"));
        assert_eq!(found.conflict, Some(true));
        assert_eq!((found.busy_before, found.running), (None, false));
        for (status, busy) in [("IN_PROGRESS", true), ("COMPLETED", false)] {
            let found = report(&[pr(vec![cancelled.clone()], status)]).unwrap();
            assert!(found.red.is_empty());
            assert_eq!(found.busy_before, Some(busy));
        }
        let mut newest = pr(vec![cancelled], "IN_PROGRESS");
        newest["earlier"]["nodes"][0]["commit"]["oid"] = json!("abc");
        assert_eq!(report(&[newest]).unwrap().busy_before, Some(false));
        assert!(report(&[json!({"state": "MERGED"})]).is_none());
    }

    #[test]
    fn a_failure_is_early_if_it_came_fast_and_no_fixer_may_run() {
        let check = |workflow: &str, name: &str, secs: Option<u32>| {
            let mut check = run(name, "IN_PROGRESS", "", "2026-12-28T17:00:00Z");
            if let Some(secs) = secs {
                check["status"] = json!("COMPLETED");
                check["conclusion"] = json!("FAILURE");
                let end = format!("2026-12-28T17:{:02}:{:02}Z", secs / 60, secs % 60);
                check["completedAt"] = json!(end);
            }
            check["checkSuite"]["workflowRun"]["workflow"]["name"] = json!(workflow);
            check
        };
        let early = |checks: Vec<Value>, open: &[&str]| {
            let suites = open.iter().map(
                |w| json!({"status": "IN_PROGRESS", "workflowRun": {"workflow": {"name": w}}}),
            );
            let pr = json!({"number": 7, "url": "u", "state": "OPEN",
                "commits": {"nodes": [{"commit": {"oid": "abc",
                    "checkSuites": {"nodes": suites.collect::<Vec<_>>()},
                    "statusCheckRollup": {"contexts": {"nodes": checks}}}}]}});
            report(&[pr]).unwrap().early
        };
        let lint = || check("CI", "rust", Some(76));
        let e2e = || check("CI", "e2e", None);
        assert!(early(vec![lint(), e2e()], &["CI"]));
        assert!(!early(vec![check("CI", "rust", Some(200)), e2e()], &["CI"]));
        let with = |name: &str| vec![lint(), e2e(), check("Review", name, None)];
        assert!(early(with("review / merge"), &["CI", "Review"]));
        assert!(!early(with("review / fix / fix"), &["CI", "Review"]));
        assert!(!early(vec![lint(), e2e()], &["CI", "Review"]));
        let tested = check("Review", "review / test / test", Some(60));
        assert!(!early(vec![tested, e2e()], &["CI", "Review"]));
        let app = json!({"__typename": "StatusContext", "context": "pre-commit.ci",
            "state": "PENDING", "createdAt": "2026-12-28T17:00:00Z"});
        assert!(!early(vec![lint(), app], &["CI"]));
    }

    #[test]
    fn the_checks_of_an_open_pull_request_of_a_branch_go_to_it() {
        let list = vec![json!({"number": 2}), json!({"number": 1})];
        let open = json!({"nodes": [{"number": 2, "commits": {"nodes": []}}]});
        let found = with_checks(list, &open);
        assert!(found[0].get("commits").is_some());
        assert!(found[1].get("commits").is_none());
    }

    #[test]
    fn a_pull_request_with_all_the_work_is_chosen_before_one_without() {
        let pr = |n: u32, state: &str| json!({"number": n, "url": "u", "state": state});
        let over = |n: u32, merged: bool| Stand::Over {
            pr: json!({"number": n, "url": "u"}),
            merged,
        };
        let list = vec![pr(2, "CLOSED"), pr(1, "MERGED")];
        assert_eq!(
            chosen(list.clone(), |pr| pr["number"] == 2),
            (over(2, false), false)
        );
        assert_eq!(chosen(list, |_| false), (over(1, true), true));
    }

    #[test]
    fn a_branch_waits_as_long_as_one_of_its_pull_requests_is_open() {
        let pr = |n: u32, state: &str| json!({"number": n, "url": "u", "state": state, "isDraft": n == 9});
        let named = |n: u32| json!({"number": n, "url": "u"});
        assert_eq!(stand_of(&[]), Stand::Missing);
        assert_eq!(
            stand_of(&[pr(3, "CLOSED"), pr(2, "OPEN"), pr(1, "MERGED")]),
            Stand::Open {
                pr: named(2),
                draft: false,
                checks: None,
                cancelled: Vec::new()
            }
        );
        assert_eq!(
            stand_of(&[pr(9, "OPEN")]),
            Stand::Open {
                pr: named(9),
                draft: true,
                checks: None,
                cancelled: Vec::new()
            }
        );
        assert_eq!(
            stand_of(&[pr(3, "CLOSED"), pr(1, "MERGED")]),
            Stand::Over {
                pr: named(1),
                merged: true
            }
        );
        assert_eq!(
            stand_of(&[pr(3, "CLOSED")]),
            Stand::Over {
                pr: named(3),
                merged: false
            }
        );
    }
}
