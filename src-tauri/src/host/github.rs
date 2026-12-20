//! What GitHub says about the pull request of a task, asked through `gh`, and what follows from it.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const ANSWERS_WITHIN: Duration = Duration::from_secs(30);
const MERGES_WITHIN: Duration = Duration::from_secs(90);
/// How often an agent may try to get the same thing clean, and a review that did not run is run again.
const ATTEMPTS: u8 = 3;
/// How many reviews in a row may find a blocker before someone else takes over.
const BLOCKED: u8 = 2;
/// Seconds a check may stay unfinished before the user hears of it.
const PENDING_WITHIN: f64 = 7_200.0;
/// Seconds before a review that met a usage limit is run again, by how often it was.
const LIMIT_WAITS: [f64; ATTEMPTS as usize] = [600.0, 3_600.0, 14_400.0];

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

    fn passing(said: impl Into<String>) -> Trouble {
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
pub(super) fn output(mut cmd: Command, within: Duration) -> Result<String, Trouble> {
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
    if status.success() {
        return Ok(out.join().unwrap_or_default());
    }
    let said = err.join().unwrap_or_default();
    let signed_out = ["gh auth login", "HTTP 401", "Bad credentials"]
        .iter()
        .any(|s| said.contains(s));
    if status.code() == Some(4) || signed_out {
        return Err(Trouble::lasting("gh is not signed in"));
    }
    Err(Trouble::passing(format!(
        "gh failed: {}",
        said.chars().take(300).collect::<String>()
    )))
}

/// Owner and name of a project that is a GitHub repository.
fn repository(project: &str) -> Option<(&str, &str)> {
    let valid = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    project
        .split_once('/')
        .filter(|(owner, name)| valid(owner) && valid(name))
}

fn watched(project: &str) -> Result<(&str, &str), Trouble> {
    repository(project).ok_or_else(|| {
        Trouble::lasting("The project is not on GitHub, so shellrunner cannot merge there")
    })
}

/// The open pull request of `branch`, in the project's own repository.
pub(super) fn open_pull_request(
    project: &str,
    folder: &str,
    branch: &str,
) -> Result<Option<Value>, Trouble> {
    let mut cmd = gh();
    cmd.current_dir(folder)
        .args(["pr", "list", "--head", branch, "--state", "open"])
        .args(["--json", "number,url", "--limit", "1"]);
    if repository(project).is_some() {
        cmd.args(["--repo", project]);
    }
    let found = output(cmd, ANSWERS_WITHIN)?;
    let list: Value =
        serde_json::from_str(&found).map_err(|_| Trouble::passing("gh gave no list"))?;
    Ok(list.get(0).cloned())
}

const QUERY: &str = "query($owner:String!,$name:String!,$number:Int!){\
repository(owner:$owner,name:$name){mergeCommitAllowed squashMergeAllowed defaultBranchRef{name} \
pullRequest(number:$number){state isDraft isCrossRepository mergeable headRefName headRefOid baseRefName \
reviews(last:100){nodes{id body author{login __typename} commit{oid}}} \
commits(last:1){nodes{commit{oid \
checkSuites(first:100){pageInfo{hasNextPage} nodes{status conclusion \
workflowRun{databaseId event workflow{name}}}} \
statusCheckRollup{contexts(first:100){pageInfo{hasNextPage} nodes{__typename \
... on CheckRun{name status conclusion detailsUrl \
checkSuite{workflowRun{databaseId event workflow{name}}} annotations(first:10){nodes{title message}}} \
... on StatusContext{context state targetUrl}}}}}}}}}}";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Light {
    Pending,
    Green,
    Red,
}

#[derive(Debug, Clone)]
struct Check {
    /// With its workflow, as jobs of two workflows may share a name.
    name: String,
    light: Light,
    url: String,
    /// The workflow run it belongs to.
    run: Option<u64>,
    /// It is the job of the review.
    review: bool,
    /// Why the review could not run.
    reason: Option<String>,
}

#[derive(Debug, Clone)]
struct Finding {
    id: String,
    blocker: bool,
    place: String,
    text: String,
}

/// One published review, read from the state at the end of its text.
#[derive(Debug, Clone)]
struct Review {
    id: String,
    commit: String,
    /// The blockers that are open after it.
    blockers: Vec<String>,
    blocked: bool,
    findings: Vec<Finding>,
}

/// A pull request as GitHub shows it right now.
#[derive(Debug, Clone)]
pub(super) struct Seen {
    state: String,
    draft: bool,
    foreign: bool,
    branch: String,
    pub base: String,
    default: String,
    pub head: String,
    /// None while GitHub still works it out.
    conflict: Option<bool>,
    checks: Vec<Check>,
    /// More checks than one answer holds.
    cut: bool,
    reviews: Vec<Review>,
    method: &'static str,
}

impl Seen {
    pub fn merged(&self) -> bool {
        self.state == "MERGED"
    }

    /// The minor findings of all its reviews, for the result.
    pub fn minor(&self) -> Vec<String> {
        self.reviews
            .iter()
            .flat_map(|r| &r.findings)
            .filter(|f| !f.blocker)
            .map(|f| format!("{}: {}", f.place, f.text))
            .collect()
    }
}

fn plain(v: &Value, longest: usize) -> String {
    super::approvals::text(v, longest).replace('\n', " ")
}

fn review(node: &Value) -> Option<Review> {
    const START: &str = "<!-- claude-review:";
    let bot = node["author"]["login"] == "github-actions" && node["author"]["__typename"] == "Bot";
    let body = node["body"].as_str().filter(|_| bot)?;
    let marked = &body[body.rfind(START)? + START.len()..];
    let state: Value = serde_json::from_str(marked.split(" -->").next()?).ok()?;
    let commit = node["commit"]["oid"].as_str()?;
    if state["v"] != 1 || state["commit"] != commit {
        return None;
    }
    let findings = state["findings"].as_array()?.iter().map(|f| Finding {
        id: plain(&f["id"], 80),
        blocker: f["severity"] == "blocker",
        place: match f["line"].as_u64() {
            Some(line) => format!("{}:{line}", plain(&f["path"], 300)),
            None => plain(&f["path"], 300),
        },
        text: plain(&f["text"], 400),
    });
    Some(Review {
        id: node["id"].as_str()?.into(),
        commit: commit.into(),
        blockers: state["blockers"]
            .as_array()?
            .iter()
            .map(|b| plain(b, 80))
            .collect(),
        blocked: state["state"] != "passed",
        findings: findings.collect(),
    })
}

const REVIEW: &str = "claude-review";
const REVIEW_WORKFLOW: &str = "Claude Review";

/// The run, event and workflow name a check belongs to, if a workflow made it.
fn workflow(run: &Value) -> Option<(u64, String, String)> {
    Some((
        run["databaseId"].as_u64()?,
        run["event"].as_str().unwrap_or("").into(),
        run["workflow"]["name"].as_str().unwrap_or("").into(),
    ))
}

fn light(status: &Value, conclusion: &Value) -> Light {
    match (status.as_str(), conclusion.as_str()) {
        (Some("COMPLETED"), Some("SUCCESS" | "NEUTRAL" | "SKIPPED")) => Light::Green,
        (Some("COMPLETED"), _) => Light::Red,
        _ => Light::Pending,
    }
}

/// The checks of a commit. Of several runs of one workflow only the newest counts, and a run that
/// is not over keeps the commit pending even while none of its jobs is listed.
fn checks(commit: &Value) -> Vec<Check> {
    let none = Vec::new();
    let suites = commit["checkSuites"]["nodes"].as_array().unwrap_or(&none);
    let contexts = commit["statusCheckRollup"]["contexts"]["nodes"]
        .as_array()
        .unwrap_or(&none);
    let mut newest: HashMap<(String, String), u64> = HashMap::new();
    let runs = suites
        .iter()
        .map(|s| &s["workflowRun"])
        .chain(contexts.iter().map(|c| &c["checkSuite"]["workflowRun"]));
    for (run, event, name) in runs.filter_map(workflow) {
        let known = newest.entry((event, name)).or_default();
        *known = run.max(*known);
    }
    let old = |of: &Option<(u64, String, String)>| {
        of.as_ref()
            .is_some_and(|(run, event, name)| newest[&(event.clone(), name.clone())] != *run)
    };
    let mut found = Vec::new();
    for c in contexts {
        if c["__typename"] == "StatusContext" {
            found.push(Check {
                name: plain(&c["context"], 120),
                light: match c["state"].as_str() {
                    Some("SUCCESS") => Light::Green,
                    Some("FAILURE" | "ERROR") => Light::Red,
                    _ => Light::Pending,
                },
                url: plain(&c["targetUrl"], 300),
                run: None,
                review: false,
                reason: None,
            });
            continue;
        }
        let of = workflow(&c["checkSuite"]["workflowRun"]);
        if old(&of) {
            continue;
        }
        let said = c["annotations"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|a| a["title"] == REVIEW)
            .and_then(|a| a["message"].as_str());
        found.push(Check {
            name: match &of {
                Some((_, _, workflow)) => format!("{workflow} / {}", plain(&c["name"], 120)),
                None => plain(&c["name"], 120),
            },
            light: light(&c["status"], &c["conclusion"]),
            url: plain(&c["detailsUrl"], 300),
            review: said.is_some() || of.as_ref().is_some_and(|w| w.2 == REVIEW_WORKFLOW),
            reason: said
                .and_then(|s| s.split_once("reason="))
                .and_then(|(_, r)| r.split_whitespace().next())
                .map(str::to_owned),
            run: of.map(|w| w.0),
        });
    }
    for s in suites {
        let of = workflow(&s["workflowRun"]);
        if of.is_none() || old(&of) {
            continue;
        }
        let (run, _, name) = of.unwrap_or_default();
        let light = light(&s["status"], &s["conclusion"]);
        let shown = found.iter().any(|c| c.run == Some(run) && c.light == light);
        if light != Light::Green && !shown {
            found.push(Check {
                review: name == REVIEW_WORKFLOW,
                name,
                light,
                url: String::new(),
                run: Some(run),
                reason: None,
            });
        }
    }
    found
}

fn seen(answer: &Value) -> Option<Seen> {
    let repo = &answer["data"]["repository"];
    let pr = &repo["pullRequest"];
    let commit = &pr["commits"]["nodes"][0]["commit"];
    let word = |v: &Value| v.as_str().map(str::to_owned);
    let head = word(&pr["headRefOid"])?;
    let more = |v: &Value| v["pageInfo"]["hasNextPage"] == true;
    Some(Seen {
        state: word(&pr["state"])?,
        draft: pr["isDraft"] == true,
        foreign: pr["isCrossRepository"] != false,
        branch: word(&pr["headRefName"])?,
        base: word(&pr["baseRefName"])?,
        default: word(&repo["defaultBranchRef"]["name"])?,
        conflict: match pr["mergeable"].as_str() {
            Some("MERGEABLE") => Some(false),
            Some("CONFLICTING") => Some(true),
            _ => None,
        },
        checks: if commit["oid"] == head.as_str() {
            checks(commit)
        } else {
            return None;
        },
        cut: more(&commit["checkSuites"]) || more(&commit["statusCheckRollup"]["contexts"]),
        reviews: pr["reviews"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(review)
            .collect(),
        method: if repo["mergeCommitAllowed"] == true {
            "--merge"
        } else if repo["squashMergeAllowed"] == true {
            "--squash"
        } else {
            "--rebase"
        },
        head,
    })
}

/// Asks GitHub for the pull request with its checks and reviews.
pub(super) fn look(project: &str, number: u64) -> Result<Seen, Trouble> {
    let (owner, name) = watched(project)?;
    let mut cmd = gh();
    cmd.args(["api", "graphql", "-f"])
        .arg(format!("query={QUERY}"))
        .args(["-f", &format!("owner={owner}")])
        .args(["-f", &format!("name={name}")])
        .args(["-F", &format!("number={number}")]);
    let answer = output(cmd, ANSWERS_WITHIN)?;
    serde_json::from_str(&answer)
        .ok()
        .as_ref()
        .and_then(seen)
        .ok_or_else(|| Trouble::passing("gh gave an answer shellrunner cannot read"))
}

/// Merges the pull request at exactly the commit that was looked at.
pub(super) fn merge(project: &str, number: u64, seen: &Seen) -> Result<(), Trouble> {
    let mut cmd = gh();
    cmd.args(["pr", "merge", &number.to_string(), "--repo", project])
        .args([seen.method, "--match-head-commit", &seen.head]);
    output(cmd, MERGES_WITHIN).map(|_| ())
}

/// Runs the failed jobs of a workflow run again.
pub(super) fn rerun(project: &str, run: u64) -> Result<(), Trouble> {
    let mut cmd = gh();
    cmd.args(["run", "rerun", &run.to_string(), "--failed"])
        .args(["--repo", project]);
    output(cmd, ANSWERS_WITHIN).map(|_| ())
}

/// Whether the repository deploys its default branch by itself: one of its last commits there has
/// a deployment to production.
pub(super) fn goes_live(project: &str, branch: &str) -> bool {
    let list = |path: String| -> Vec<Value> {
        let mut cmd = gh();
        cmd.args(["api", "--method", "GET", &path]);
        output(cmd, ANSWERS_WITHIN)
            .ok()
            .and_then(|a| serde_json::from_str(&a).ok())
            .unwrap_or_default()
    };
    let commits = list(format!("repos/{project}/commits?sha={branch}&per_page=30"));
    list(format!("repos/{project}/deployments?per_page=100"))
        .iter()
        .filter(|d| {
            d["environment"]
                .as_str()
                .is_some_and(|e| e.to_lowercase().contains("production"))
        })
        .any(|d| commits.iter().any(|c| c["sha"] == d["sha"]))
}

/// What shellrunner remembers about a pull request between two looks.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Watch {
    /// The commit the agent handed in, until GitHub shows it.
    pub handed: Option<String>,
    pub handed_at: f64,
    /// The commit seen last, and since when.
    pub head: String,
    since: f64,
    /// How often the agent was woken for what is still not clean, by name.
    attempts: BTreeMap<String, u8>,
    /// Reviews in a row with a blocker.
    blocked: u8,
    /// The last review the agent was woken for.
    review: Option<String>,
    /// Since when something is not over yet.
    pub pending_since: Option<f64>,
    reruns: u8,
    rerun_at: f64,
    /// Since when a review waits for a usage limit.
    limit_since: Option<f64>,
    /// Merges of this commit that GitHub refused.
    pub refused: u8,
    /// Looks in a row without an answer.
    pub failures: u8,
}

#[derive(Debug, PartialEq)]
pub(super) enum Verdict {
    Wait,
    Merge,
    /// Somebody else merged it.
    Merged,
    Closed,
    /// The agent has to act on everything that is open.
    Wake(String),
    /// A stronger model has to act on it.
    TakeOver(String),
    Rerun(u64),
    NeedsYou(String),
}

const CONFLICT: &str = "conflict";
const DRAFT: &str = "draft";
const UNPUSHED: &str = "unpushed";

/// Everything that is open, as the agent reads it, under the name its attempts are counted by.
fn open_points(s: &Seen, latest: Option<&Review>) -> Vec<(String, String)> {
    let mut open: Vec<(String, String)> = s
        .checks
        .iter()
        .filter(|c| c.light == Light::Red && !c.review)
        .map(|c| {
            let text = format!("The check \"{}\" is red. {}", c.name, c.url);
            (format!("check {}", c.name), text.trim_end().to_string())
        })
        .collect();
    if s.conflict == Some(true) {
        open.push((
            CONFLICT.into(),
            format!(
                "It conflicts with {}: merge the current origin/{} into your branch and resolve it.",
                s.base, s.base
            ),
        ));
    }
    if s.draft {
        open.push((
            DRAFT.into(),
            "It is a draft: mark it ready for review.".into(),
        ));
    }
    if let Some(r) = latest.filter(|r| r.blocked) {
        for id in &r.blockers {
            let finding = s.reviews.iter().flat_map(|r| &r.findings);
            open.push((
                REVIEW.into(),
                match finding.rev().find(|f| &f.id == id) {
                    Some(f) => format!("The review blocks at {}: {}", f.place, f.text),
                    None => format!("The review blocks with finding {id}, see its thread."),
                },
            ));
        }
        if r.blockers.is_empty() {
            open.push((REVIEW.into(), "The review blocks, see its text.".into()));
        }
    }
    open
}

fn list(open: &[(String, String)]) -> String {
    open.iter()
        .map(|(_, text)| format!("- {text}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// What follows from a look at the pull request of a task on `branch`. `strong` says that the
/// strongest model already works on it, `every` is the time between two looks.
pub(super) fn judge(
    s: &Seen,
    w: &mut Watch,
    branch: &str,
    strong: bool,
    every: f64,
    now: f64,
) -> Verdict {
    match s.state.as_str() {
        "MERGED" => return Verdict::Merged,
        "OPEN" => {}
        _ => return Verdict::Closed,
    }
    if s.foreign || s.branch != branch {
        return Verdict::NeedsYou(
            "The pull request is not from the branch of this task, so shellrunner leaves it alone."
                .into(),
        );
    }
    if s.base != s.default {
        return Verdict::NeedsYou(format!(
            "The pull request goes into {} and not into {}, so shellrunner does not merge it.",
            s.base, s.default
        ));
    }
    if w.handed.as_ref().is_some_and(|h| *h != s.head) {
        if now - w.handed_at < 4.0 * every {
            return Verdict::Wait;
        }
        let tries = w.attempts.entry(UNPUSHED.into()).or_default();
        if *tries >= ATTEMPTS {
            return Verdict::NeedsYou(
                "The agent has commits that it did not push, also after three attempts.".into(),
            );
        }
        *tries += 1;
        return Verdict::Wake(
            "- The pull request does not stand at the commit you handed in: push your branch."
                .into(),
        );
    }
    w.handed = None;
    w.attempts.remove(UNPUSHED);
    if w.head != s.head {
        w.head = s.head.clone();
        w.since = now;
        w.pending_since = None;
        w.reruns = 0;
        w.rerun_at = 0.0;
        w.limit_since = None;
        w.refused = 0;
    }
    if s.cut {
        return Verdict::NeedsYou(
            "The pull request has more checks than shellrunner can read, so it does not merge it."
                .into(),
        );
    }
    let pending = s.checks.iter().filter(|c| c.light == Light::Pending);
    let mut pending: Vec<&str> = pending.map(|c| c.name.as_str()).collect();
    if s.conflict.is_none() {
        pending.push("the search for conflicts");
    }
    if !pending.is_empty() {
        if now - *w.pending_since.get_or_insert(now) < PENDING_WITHIN {
            return Verdict::Wait;
        }
        return Verdict::NeedsYou(format!(
            "These checks have not finished for two hours: {}.",
            pending.join(", ")
        ));
    }
    w.pending_since = None;
    let conflict = s.conflict == Some(true);

    let latest = s.reviews.iter().rfind(|r| r.commit == s.head);
    let red_review = s.checks.iter().find(|c| c.review && c.light == Light::Red);
    let open = open_points(s, latest);
    let is_open = |key: &str| open.iter().any(|(k, _)| k == key);
    w.attempts.retain(|key, _| match key.as_str() {
        CONFLICT => conflict,
        DRAFT => s.draft,
        key => {
            let lit = |light| {
                let named = |c: &&Check| key == format!("check {}", c.name);
                s.checks.iter().filter(named).any(|c| c.light == light)
            };
            lit(Light::Red) || !lit(Light::Green)
        }
    });

    let blocking = latest.filter(|r| r.blocked);
    let fresh = blocking.filter(|r| w.review.as_ref() != Some(&r.id));
    if let Some(r) = fresh {
        w.blocked += 1;
        w.review = Some(r.id.clone());
        w.reruns = 0;
    } else if latest.is_some_and(|r| !r.blocked) {
        w.blocked = 0;
    }

    let other = open.iter().any(|(key, _)| key != REVIEW);
    if other || fresh.is_some() {
        let mut keys: Vec<&String> = open
            .iter()
            .map(|(k, _)| k)
            .filter(|k| *k != REVIEW)
            .collect();
        keys.sort();
        keys.dedup();
        for key in &keys {
            if w.attempts.get(*key).is_some_and(|n| *n >= ATTEMPTS) {
                let what = match key.as_str() {
                    CONFLICT => format!("The pull request still conflicts with {}", s.base),
                    DRAFT => "The pull request is still a draft".into(),
                    key => format!("The {key} is still red"),
                };
                return Verdict::NeedsYou(format!("{what} after three attempts."));
            }
        }
        if w.blocked >= BLOCKED && is_open(REVIEW) {
            if strong {
                return Verdict::NeedsYou(
                    "Two reviews in a row found something that blocks the merge, although the strongest model worked on it."
                        .into(),
                );
            }
            w.blocked = 0;
            return Verdict::TakeOver(list(&open));
        }
        for key in keys {
            *w.attempts.entry(key.clone()).or_default() += 1;
        }
        return Verdict::Wake(list(&open));
    }

    if blocking.is_some() || red_review.is_some() {
        return again(w, red_review, blocking.is_some(), every, now);
    }
    if latest.is_none() {
        if now - w.since < 4.0 * every {
            return Verdict::Wait;
        }
        return Verdict::NeedsYou(if s.checks.is_empty() {
            "The repository has no checks and no review, so shellrunner does not merge the pull request by itself."
                .into()
        } else {
            "No review of the last commit was found, so shellrunner does not merge the pull request by itself."
                .into()
        });
    }
    Verdict::Merge
}

/// The review has to run once more: it could not run, or the agent answered its findings.
fn again(w: &mut Watch, job: Option<&Check>, answered: bool, every: f64, now: f64) -> Verdict {
    if now - w.rerun_at < 2.0 * every {
        return Verdict::Wait;
    }
    let reason = job.and_then(|c| c.reason.as_deref()).filter(|_| !answered);
    let run = job
        .and_then(|c| c.run)
        .filter(|_| w.reruns < ATTEMPTS && reason != Some("no-token"));
    let Some(run) = run else {
        return Verdict::NeedsYou(match reason {
            Some("no-token") => {
                "The review could not run, because the repository has no token for it.".into()
            }
            Some("limit") => {
                "The review could not run, because its account is at its usage limit.".into()
            }
            Some(reason) => {
                format!("The review could not run, also after three attempts ({reason}).")
            }
            None => "The review could not run again.".to_string(),
        });
    };
    if reason == Some("limit") {
        let since = *w.limit_since.get_or_insert(now);
        if now - since < LIMIT_WAITS[usize::from(w.reruns).min(LIMIT_WAITS.len() - 1)] {
            return Verdict::Wait;
        }
    }
    w.limit_since = None;
    w.reruns += 1;
    w.rerun_at = now;
    Verdict::Rerun(run)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(id: u64, name: &str) -> Value {
        json!({"databaseId": id, "event": "pull_request", "workflow": {"name": name}})
    }

    fn job(name: &str, run: Value, conclusion: &str) -> Value {
        json!({"__typename": "CheckRun", "name": name, "status": "COMPLETED", "conclusion": conclusion,
            "detailsUrl": format!("https://x/{name}"), "checkSuite": {"workflowRun": run},
            "annotations": {"nodes": []}})
    }

    fn suite(run: Value, status: &str, conclusion: Value) -> Value {
        json!({"status": status, "conclusion": conclusion, "workflowRun": run})
    }

    fn published(id: &str, commit: &str, blockers: &[&str], findings: Value) -> Value {
        let state = if blockers.is_empty() {
            "passed"
        } else {
            "blocked"
        };
        let marker = json!({"v": 1, "commit": commit, "state": state, "blockers": blockers,
            "resolved": [], "findings": findings});
        json!({"id": id, "author": {"login": "github-actions", "__typename": "Bot"},
            "commit": {"oid": commit}, "body": format!("Text\n\n<!-- claude-review:{marker} -->")})
    }

    fn answer(head: &str, jobs: Vec<Value>, suites: Vec<Value>, reviews: Vec<Value>) -> Value {
        json!({"data": {"repository": {"mergeCommitAllowed": true, "squashMergeAllowed": true,
            "defaultBranchRef": {"name": "main"}, "pullRequest": {"state": "OPEN", "isDraft": false,
            "isCrossRepository": false, "mergeable": "MERGEABLE", "headRefName": "task/a",
            "headRefOid": head, "baseRefName": "main", "reviews": {"nodes": reviews},
            "commits": {"nodes": [{"commit": {"oid": head,
                "checkSuites": {"pageInfo": {"hasNextPage": false}, "nodes": suites},
                "statusCheckRollup": {"contexts": {"pageInfo": {"hasNextPage": false}, "nodes": jobs}}}}]}}}}})
    }

    fn clean(head: &str) -> Value {
        answer(
            head,
            vec![
                job("check", run(1, "CI"), "SUCCESS"),
                job("review", run(2, "Claude Review"), "SUCCESS"),
            ],
            vec![],
            vec![published("R1", head, &[], json!([]))],
        )
    }

    fn pr(answer: &mut Value) -> &mut Value {
        &mut answer["data"]["repository"]["pullRequest"]
    }

    fn at(answer: &Value, w: &mut Watch, now: f64) -> Verdict {
        judge(&seen(answer).unwrap(), w, "task/a", false, 30.0, now)
    }

    fn blocked(head: &str, review: &str) -> Value {
        answer(
            head,
            vec![
                job("check", run(1, "CI"), "SUCCESS"),
                job("review", run(2, "Claude Review"), "FAILURE"),
            ],
            vec![],
            vec![published(
                review,
                head,
                &["f1"],
                json!([{"id": "f1", "severity": "blocker", "path": "a.rs", "line": 3, "text": "loses data"},
                    {"id": "f2", "severity": "minor", "path": "b.rs", "line": 4, "text": "odd name"}]),
            )],
        )
    }

    #[test]
    fn only_a_clean_reviewed_commit_is_merged() {
        let mut w = Watch::default();
        assert_eq!(at(&clean("c1"), &mut w, 0.0), Verdict::Merge);

        let mut a = clean("c1");
        pr(&mut a)["mergeable"] = json!("UNKNOWN");
        assert_eq!(at(&a, &mut w, 0.0), Verdict::Wait);

        let mut a = clean("c1");
        pr(&mut a)["reviews"]["nodes"] = json!([published("R0", "c0", &[], json!([]))]);
        assert_eq!(
            at(&a, &mut w, 10.0),
            Verdict::Wait,
            "a review of another commit"
        );
        assert!(matches!(at(&a, &mut w, 500.0), Verdict::NeedsYou(_)));

        let mut a = clean("c1");
        pr(&mut a)["reviews"]["nodes"][0]["author"] =
            json!({"login": "someone", "__typename": "User"});
        assert!(matches!(at(&a, &mut w, 500.0), Verdict::NeedsYou(_)));

        for (key, value) in [
            ("baseRefName", json!("other")),
            ("headRefName", json!("other")),
            ("isCrossRepository", json!(true)),
        ] {
            let mut a = clean("c1");
            pr(&mut a)[key] = value;
            assert!(matches!(at(&a, &mut w, 0.0), Verdict::NeedsYou(_)), "{key}");
        }
        for (state, verdict) in [("MERGED", Verdict::Merged), ("CLOSED", Verdict::Closed)] {
            let mut a = clean("c1");
            pr(&mut a)["state"] = json!(state);
            assert_eq!(at(&a, &mut w, 0.0), verdict);
        }
    }

    #[test]
    fn it_waits_for_every_run_and_counts_only_the_newest() {
        let reviews = vec![published("R1", "c1", &[], json!([]))];
        let jobs = vec![
            job("plan", run(1, "CI"), "SUCCESS"),
            job("review", run(2, "Claude Review"), "SUCCESS"),
        ];
        let waiting = suite(run(1, "CI"), "IN_PROGRESS", Value::Null);
        let idle_app = suite(Value::Null, "QUEUED", Value::Null);
        let a = answer("c1", jobs.clone(), vec![waiting], reviews.clone());
        assert_eq!(at(&a, &mut Watch::default(), 0.0), Verdict::Wait);
        let a = answer("c1", jobs.clone(), vec![idle_app], reviews.clone());
        assert_eq!(at(&a, &mut Watch::default(), 0.0), Verdict::Merge);

        let mut again = jobs.clone();
        again.push(job("plan", run(0, "CI"), "CANCELLED"));
        let a = answer("c1", again, vec![], reviews.clone());
        assert_eq!(at(&a, &mut Watch::default(), 0.0), Verdict::Merge);

        let broken = suite(run(3, "Other"), "COMPLETED", json!("STARTUP_FAILURE"));
        let a = answer("c1", jobs, vec![broken], reviews);
        let Verdict::Wake(open) = at(&a, &mut Watch::default(), 0.0) else {
            panic!()
        };
        assert!(open.contains("Other"), "{open}");
    }

    #[test]
    fn a_check_that_never_ends_reaches_the_user() {
        let jobs =
            vec![json!({"__typename": "StatusContext", "context": "deploy", "state": "PENDING"})];
        let a = answer("c1", jobs, vec![], vec![]);
        let mut w = Watch::default();
        assert_eq!(at(&a, &mut w, 100.0), Verdict::Wait);
        assert_eq!(at(&a, &mut w, 7_000.0), Verdict::Wait);
        let Verdict::NeedsYou(why) = at(&a, &mut w, 7_300.0) else {
            panic!()
        };
        assert!(why.contains("deploy"), "{why}");
        assert_eq!(at(&clean("c1"), &mut w, 7_400.0), Verdict::Merge);
        assert_eq!(w.pending_since, None);
    }

    #[test]
    fn everything_open_comes_at_once_and_three_attempts_are_enough() {
        let mut w = Watch::default();
        for round in 0..4 {
            let head = format!("c{round}");
            let mut a = answer(
                &head,
                vec![
                    job("check", run(1, "CI"), "FAILURE"),
                    job("lint", run(1, "CI"), "TIMED_OUT"),
                ],
                vec![],
                vec![],
            );
            pr(&mut a)["mergeable"] = json!("CONFLICTING");
            match at(&a, &mut w, 0.0) {
                Verdict::Wake(open) if round < 3 => {
                    for part in ["\"CI / check\"", "\"CI / lint\"", "conflicts with main"] {
                        assert!(open.contains(part), "{part}: {open}");
                    }
                }
                Verdict::NeedsYou(why) if round == 3 => assert!(why.contains("three attempts")),
                other => panic!("{round}: {other:?}"),
            }
        }
        assert_eq!(at(&clean("c9"), &mut w, 0.0), Verdict::Merge);
        let kept: Vec<&String> = w.attempts.keys().collect();
        assert_eq!(kept, ["check CI / lint"], "only what was not seen green");
    }

    #[test]
    fn a_green_job_of_the_same_name_ends_no_attempts() {
        let jobs = vec![
            job("check", run(1, "CI"), "FAILURE"),
            job("check", run(5, "iOS"), "SKIPPED"),
        ];
        let mut w = Watch::default();
        for _ in 0..3 {
            let a = answer("c1", jobs.clone(), vec![], vec![]);
            assert!(matches!(at(&a, &mut w, 0.0), Verdict::Wake(_)));
        }
        let a = answer("c1", jobs, vec![], vec![]);
        assert!(matches!(at(&a, &mut w, 0.0), Verdict::NeedsYou(_)));
    }

    #[test]
    fn after_two_blocked_reviews_in_a_row_someone_else_takes_over() {
        let mut w = Watch::default();
        let Verdict::Wake(open) = at(&blocked("c1", "R1"), &mut w, 0.0) else {
            panic!()
        };
        assert!(
            open.contains("a.rs:3: loses data") && !open.contains("odd name"),
            "{open}"
        );
        assert!(matches!(
            at(&blocked("c2", "R2"), &mut w, 0.0),
            Verdict::TakeOver(_)
        ));
        assert!(matches!(
            at(&blocked("c3", "R3"), &mut w, 0.0),
            Verdict::Wake(_)
        ));
        let s = seen(&blocked("c4", "R4")).unwrap();
        let verdict = judge(&s, &mut w, "task/a", true, 30.0, 0.0);
        assert!(matches!(verdict, Verdict::NeedsYou(_)), "{verdict:?}");
        assert_eq!(s.minor(), ["b.rs:4: odd name"]);

        let mut w = Watch::default();
        at(&blocked("c1", "R1"), &mut w, 0.0);
        at(&clean("c2"), &mut w, 0.0);
        assert!(matches!(
            at(&blocked("c3", "R3"), &mut w, 0.0),
            Verdict::Wake(_)
        ));
    }

    #[test]
    fn an_answered_finding_and_a_review_that_did_not_run_run_again() {
        let mut w = Watch::default();
        at(&blocked("c1", "R1"), &mut w, 100.0);
        assert_eq!(at(&blocked("c1", "R1"), &mut w, 200.0), Verdict::Rerun(2));
        assert_eq!(at(&blocked("c1", "R1"), &mut w, 210.0), Verdict::Wait);
        assert!(matches!(
            at(&blocked("c1", "R2"), &mut w, 300.0),
            Verdict::TakeOver(_)
        ));

        let failed = |reason: &str| {
            let mut a = clean("c1");
            pr(&mut a)["reviews"]["nodes"] = json!([]);
            let jobs = &mut pr(&mut a)["commits"]["nodes"][0]["commit"]["statusCheckRollup"];
            let job = &mut jobs["contexts"]["nodes"][1];
            job["conclusion"] = json!("FAILURE");
            job["annotations"]["nodes"] = json!([{"title": "claude-review", "message": format!("state=not-run reason={reason}")}]);
            a
        };
        let mut w = Watch::default();
        for n in 1..=3 {
            let now = 100.0 * f64::from(n);
            assert_eq!(at(&failed("timeout"), &mut w, now), Verdict::Rerun(2));
        }
        assert!(matches!(
            at(&failed("timeout"), &mut w, 900.0),
            Verdict::NeedsYou(_)
        ));
        let mut w = Watch::default();
        assert_eq!(at(&failed("limit"), &mut w, 100.0), Verdict::Wait);
        assert_eq!(at(&failed("limit"), &mut w, 800.0), Verdict::Rerun(2));
        assert!(matches!(
            at(&failed("no-token"), &mut Watch::default(), 100.0),
            Verdict::NeedsYou(_)
        ));
    }

    #[test]
    fn it_waits_until_github_shows_the_commit_that_was_handed_in() {
        let mut w = Watch {
            handed: Some("c2".into()),
            handed_at: 100.0,
            ..Watch::default()
        };
        assert_eq!(at(&clean("c1"), &mut w, 110.0), Verdict::Wait);
        assert!(matches!(at(&clean("c1"), &mut w, 300.0), Verdict::Wake(_)));
        assert_eq!(at(&clean("c2"), &mut w, 310.0), Verdict::Merge);
        assert_eq!(w.handed, None);
    }

    #[test]
    fn markers_of_others_are_no_review() {
        let mut r = published("R1", "c1", &[], json!([]));
        assert!(review(&r).is_some());
        r["commit"]["oid"] = json!("c2");
        assert!(review(&r).is_none(), "the state of another commit");
        assert!(repository("o/app").is_some());
        assert!(repository("C:/app").is_none() && repository("/work/app").is_none());
    }
}
