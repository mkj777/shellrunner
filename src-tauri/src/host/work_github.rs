//! What GitHub says about the user's work, and the few things the user lets shellrunner do there.

use serde_json::{json, Value};

use super::github::{graphql, quota_of, repository, Quota, Trouble};

const MERGED: usize = 40;
const ISSUES: usize = 100;
/// Most pictures of a pull request that are shown.
const PICTURES: usize = 8;
const AUTO_MERGE: &str = "auto-merge";
pub(super) const MOVED: &str =
    "A commit came since you looked at it. Look again and then say that it is good.";

/// The open issues of some repositories and the user's pull requests that were merged last.
#[derive(Default)]
pub(super) struct Found {
    pub issues: Vec<Value>,
    pub merged: Vec<Value>,
    pub login: Option<String>,
    pub quota: Option<Quota>,
}

fn nodes(of: &Value) -> impl Iterator<Item = &Value> {
    of["nodes"].as_array().into_iter().flatten()
}

fn time(v: &Value) -> Option<f64> {
    crate::limits::unix_time(v.as_str()?)
}

fn question(repos: &[String]) -> String {
    let issues: String = repos
        .iter()
        .filter_map(|r| repository(r))
        .enumerate()
        .map(|(i, (owner, name))| {
            format!(
                " r{i}:repository(owner:{},name:{}){{nameWithOwner viewerPermission issues(states:OPEN,first:{ISSUES},orderBy:{{field:UPDATED_AT,direction:DESC}}){{nodes{{number title url updatedAt labels(first:20){{nodes{{name}}}} blockedBy(first:10){{nodes{{number state url repository{{nameWithOwner}}}}}} closedByPullRequestsReferences(first:5){{nodes{{number url state}}}}}}}}}}",
                json!(owner),
                json!(name)
            )
        })
        .collect();
    format!("query{{rateLimit{{limit remaining resetAt}} viewer{{login}}{issues} merged:search(query:\"is:pr is:merged author:@me sort:updated-desc\",type:ISSUE,first:{MERGED}){{nodes{{...on PullRequest{{number url title mergedAt additions deletions repository{{nameWithOwner}}}}}}}}}}")
}

fn issue_of(node: &Value, repo: &str, writes: bool) -> Option<Value> {
    let blockers: Vec<String> = nodes(&node["blockedBy"])
        .filter(|b| b["state"] == "OPEN")
        .map(|b| {
            let of = b["repository"]["nameWithOwner"].as_str().unwrap_or(repo);
            let of = if of.eq_ignore_ascii_case(repo) {
                ""
            } else {
                of
            };
            format!("{of}#{}", b["number"])
        })
        .collect();
    let pr = nodes(&node["closedByPullRequestsReferences"]).find(|pr| pr["state"] == "OPEN");
    let labels: Vec<&str> = nodes(&node["labels"])
        .filter_map(|l| l["name"].as_str())
        .collect();
    Some(json!({
        "repo": repo, "number": node["number"].as_u64()?, "url": node["url"],
        "title": super::tasks::text(&node["title"], 200), "updated": time(&node["updatedAt"]),
        "labels": labels, "blockedBy": blockers, "writes": writes,
        "pr": pr.map(|pr| json!({"number": pr["number"], "url": pr["url"]})),
    }))
}

fn answered(answer: &Value) -> Found {
    let data = &answer["data"];
    let repos = data.as_object().into_iter().flatten();
    let issues = repos
        .filter(|(key, _)| key.starts_with('r') && *key != "rateLimit")
        .flat_map(|(_, repo)| {
            let name = repo["nameWithOwner"].as_str().unwrap_or("");
            let may = repo["viewerPermission"].as_str();
            let writes = matches!(may, Some("ADMIN" | "MAINTAIN" | "WRITE"));
            nodes(&repo["issues"]).filter_map(move |n| issue_of(n, name, writes))
        })
        .collect();
    let merged = nodes(&data["merged"]).filter_map(|pr| {
        Some(json!({
            "number": pr["number"].as_u64()?, "url": pr["url"],
            "title": super::tasks::text(&pr["title"], 200),
            "repository": pr["repository"]["nameWithOwner"], "merged": time(&pr["mergedAt"])?,
            "added": pr["additions"], "removed": pr["deletions"],
        }))
    });
    Found {
        issues,
        merged: merged.collect(),
        login: data["viewer"]["login"].as_str().map(str::to_owned),
        quota: quota_of(answer),
    }
}

/// Asks for the issues of `repos` and what was merged last.
pub(super) fn look(repos: &[String]) -> Result<Found, Trouble> {
    Ok(answered(&graphql(&question(repos))?))
}

/// The pictures in the text of a pull request that GitHub itself keeps.
fn pictures(html: &str) -> Vec<String> {
    let kept = |url: &str| {
        let host = url
            .strip_prefix("https://")
            .and_then(|rest| rest.split('/').next())
            .unwrap_or("");
        host == "github.com"
            || host.ends_with(".githubusercontent.com") && !host.starts_with("camo")
    };
    let mut found: Vec<String> = Vec::new();
    for tag in html.split("<img").skip(1) {
        let tag = tag.split('>').next().unwrap_or("");
        let Some(src) = tag.split("src=\"").nth(1).and_then(|s| s.split('"').next()) else {
            continue;
        };
        let src = src.replace("&amp;", "&");
        if kept(&src) && !found.contains(&src) {
            found.push(src);
        }
    }
    found.truncate(PICTURES);
    found
}

fn check_of(check: &Value) -> Value {
    let (name, state) = match check["__typename"] == "CheckRun" {
        true => {
            let ended = check["status"] == "COMPLETED";
            let state = match check["conclusion"].as_str() {
                _ if !ended => "running",
                Some("SUCCESS" | "NEUTRAL") => "passed",
                Some("SKIPPED" | "CANCELLED" | "STALE") => "skipped",
                _ => "failed",
            };
            (&check["name"], state)
        }
        false => {
            let state = match check["state"].as_str() {
                Some("SUCCESS") => "passed",
                Some("PENDING" | "EXPECTED") => "running",
                _ => "failed",
            };
            (&check["context"], state)
        }
    };
    let took = time(&check["completedAt"]).zip(time(&check["startedAt"]));
    json!({"name": name, "state": state, "seconds": took.map(|(end, start)| (end - start).max(0.0))})
}

/// What a pull request looks like right now: its commit, checks, text and pictures.
fn details_of(pr: &Value) -> Option<Value> {
    let commit = &pr["commits"]["nodes"][0]["commit"];
    let mut checks: Vec<Value> = nodes(&commit["statusCheckRollup"]["contexts"])
        .map(check_of)
        .filter(|c| c["state"] != "skipped")
        .collect();
    let order = |c: &Value| match c["state"].as_str() {
        Some("failed") => 0,
        Some("running") => 1,
        _ => 2,
    };
    checks.sort_by_key(order);
    let closes: Vec<Value> = nodes(&pr["closingIssuesReferences"])
        .map(|i| json!({"number": i["number"], "url": i["url"]}))
        .collect();
    Some(json!({
        "url": pr["url"], "head": pr["headRefOid"].as_str()?, "draft": pr["isDraft"],
        "state": pr["state"], "branch": pr["headRefName"], "base": pr["baseRefName"],
        "files": pr["changedFiles"], "added": pr["additions"], "removed": pr["deletions"],
        "text": first_words(pr["bodyText"].as_str().unwrap_or("")), "checks": checks,
        "pictures": pictures(pr["bodyHTML"].as_str().unwrap_or("")), "closes": closes,
    }))
}

/// The beginning of a description, up to its first list or heading and at most a short paragraph.
fn first_words(text: &str) -> String {
    let mut said = String::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if !said.is_empty() && (said.len() > 320 || line.len() < 30) {
            break;
        }
        if !said.is_empty() {
            said.push(' ');
        }
        said.push_str(line);
    }
    match said.char_indices().nth(600) {
        Some((at, _)) => format!("{}…", said[..at].trim_end()),
        None => said,
    }
}

pub(super) fn details(project: &str, number: u64) -> Result<Value, String> {
    let (owner, name) = repository(project).ok_or("This is not a repository on GitHub.")?;
    let asked = format!(
        "query{{repository(owner:{},name:{}){{pullRequest(number:{number}){{url state isDraft headRefOid headRefName baseRefName additions deletions changedFiles bodyText bodyHTML closingIssuesReferences(first:5){{nodes{{number url}}}} commits(last:1){{nodes{{commit{{statusCheckRollup{{contexts(first:100){{nodes{{__typename ...on CheckRun{{name status conclusion startedAt completedAt}} ...on StatusContext{{context state}}}}}}}}}}}}}}}}}}}}",
        json!(owner),
        json!(name)
    );
    let answer = graphql(&asked).map_err(|t| t.said)?;
    details_of(&answer["data"]["repository"]["pullRequest"])
        .ok_or_else(|| "GitHub does not show this pull request.".into())
}

fn rest(method: &str, path: &str, fields: &Value) -> Result<Value, String> {
    let said = super::github::rest(method, path, fields).map_err(|t| t.said)?;
    Ok(serde_json::from_str(&said).unwrap_or(Value::Null))
}

/// Sets or takes off a label. GitHub makes one that the repository does not have yet.
pub(super) fn label(project: &str, number: u64, name: &str, on: bool) -> Result<(), String> {
    let (owner, repo) = repository(project).ok_or("This is not a repository on GitHub.")?;
    let path = format!("repos/{owner}/{repo}/issues/{number}/labels");
    match on {
        true => rest("POST", &path, &json!({"labels": [name]})),
        false => rest("DELETE", &format!("{path}/{name}"), &Value::Null),
    }
    .map(drop)
}

pub(super) fn write_issue(
    project: &str,
    title: &str,
    body: &str,
    labels: &[String],
) -> Result<Value, String> {
    let (owner, repo) = repository(project).ok_or("This is not a repository on GitHub.")?;
    let fields = json!({"title": title, "body": body, "labels": labels});
    let made = rest("POST", &format!("repos/{owner}/{repo}/issues"), &fields)?;
    Ok(json!({"number": made["number"], "url": made["html_url"]}))
}

/// Runs one change and returns what it answers under `name`.
fn change(
    ask: &mut impl FnMut(&str) -> Result<Value, Trouble>,
    name: &str,
    input: &str,
    wants: &str,
) -> Result<Value, String> {
    let asked = format!("mutation{{{name}(input:{{{input}}}){{{wants}}}}}");
    let answer = ask(&asked).map_err(|t| t.said)?;
    match &answer["data"][name] {
        Value::Null => {
            let said = answer["errors"][0]["message"].as_str();
            Err(said.unwrap_or("GitHub did not do it").to_string())
        }
        done => Ok(done.clone()),
    }
}

/// The user finds a pull request good at the commit `head`: it gets the label `auto-merge` where the
/// repository has one, and is ready for review. Either both happen or nothing. Says whether it
/// merges by itself from here on.
pub(super) fn approve(
    mut ask: impl FnMut(&str) -> Result<Value, Trouble>,
    project: &str,
    number: u64,
    head: &str,
) -> Result<bool, String> {
    let (owner, name) = repository(project).ok_or("This is not a repository on GitHub.")?;
    let asked = format!(
        "query{{repository(owner:{},name:{}){{label(name:\"{AUTO_MERGE}\"){{id}} pullRequest(number:{number}){{id state isDraft headRefOid labels(first:100){{nodes{{name}}}}}}}}}}",
        json!(owner),
        json!(name)
    );
    let answer = ask(&asked).map_err(|t| t.said)?;
    let repo = &answer["data"]["repository"];
    let pr = &repo["pullRequest"];
    let id = pr["id"]
        .as_str()
        .ok_or("GitHub does not show this pull request.")?;
    match pr["state"].as_str() {
        Some("OPEN") => {}
        Some("MERGED") => return Err("It was merged already.".into()),
        _ => return Err("It was closed without a merge.".into()),
    }
    if pr["headRefOid"] != head {
        return Err(MOVED.into());
    }
    let had = nodes(&pr["labels"]).any(|l| l["name"] == AUTO_MERGE);
    let label = repo["label"]["id"].as_str().filter(|_| !had);
    let labels = |label: &str| format!("labelableId:{},labelIds:[{}]", json!(id), json!(label));
    let pull = format!("pullRequestId:{}", json!(id));
    let mut wrong = None;
    if let Some(label) = label {
        let wants = "labelable{...on PullRequest{headRefOid}}";
        let done = change(&mut ask, "addLabelsToLabelable", &labels(label), wants)?;
        if done["labelable"]["headRefOid"] != head {
            wrong = Some(MOVED.to_string());
        }
    }
    if wrong.is_none() && pr["isDraft"] == true {
        let (name, wants) = ("markPullRequestReadyForReview", "pullRequest{headRefOid}");
        match change(&mut ask, name, &pull, wants) {
            Ok(done) if done["pullRequest"]["headRefOid"] == head => {}
            Ok(_) => {
                let (name, wants) = ("convertPullRequestToDraft", "pullRequest{isDraft}");
                let back = change(&mut ask, name, &pull, wants);
                wrong = Some(match back {
                    Ok(_) => MOVED.to_string(),
                    Err(e) => format!("{MOVED} It is ready for review now and could not be made a draft again: {e}"),
                });
            }
            Err(e) => wrong = Some(format!("It could not be made ready for review: {e}")),
        }
    }
    let Some(mut why) = wrong else {
        return Ok(had || label.is_some());
    };
    if let Some(label) = label {
        let wants = "labelable{__typename}";
        let off = change(&mut ask, "removeLabelsFromLabelable", &labels(label), wants);
        if let Err(e) = off {
            why.push_str(&format!(
                " Its label {AUTO_MERGE} could not be taken off again: {e}"
            ));
        }
    }
    Err(why)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn pull(draft: bool, head: &str, label: bool, labels: &[&str]) -> Value {
        let labels: Vec<Value> = labels.iter().map(|l| json!({"name": l})).collect();
        json!({"data": {"repository": {"label": if label { json!({"id": "L"}) } else { Value::Null },
            "pullRequest": {"id": "P", "state": "OPEN", "isDraft": draft, "headRefOid": head, "labels": {"nodes": labels}}}}})
    }

    /// Approves commit `a` against answers by the name of what is asked, and lists what was changed.
    fn approved(first: Value, ready: Value) -> (Result<bool, String>, Vec<String>) {
        let asked = RefCell::new(Vec::new());
        let result = approve(
            |q| {
                if q.starts_with("query") {
                    return Ok(first.clone());
                }
                let name = q["mutation{".len()..]
                    .split('(')
                    .next()
                    .unwrap()
                    .to_string();
                asked.borrow_mut().push(name.clone());
                Ok(match name.as_str() {
                    "addLabelsToLabelable" => {
                        json!({"data": {"addLabelsToLabelable": {"labelable": {"headRefOid": "a"}}}})
                    }
                    "markPullRequestReadyForReview" => ready.clone(),
                    other => json!({"data": {other: {}}}),
                })
            },
            "example/app",
            7,
            "a",
        );
        (result, asked.into_inner())
    }

    fn ready(head: &str) -> Value {
        json!({"data": {"markPullRequestReadyForReview": {"pullRequest": {"headRefOid": head}}}})
    }

    #[test]
    fn a_draft_gets_the_label_and_is_ready() {
        let (result, asked) = approved(pull(true, "a", true, &[]), ready("a"));
        assert_eq!(result, Ok(true));
        assert_eq!(
            asked,
            ["addLabelsToLabelable", "markPullRequestReadyForReview"]
        );
    }

    #[test]
    fn without_the_label_in_the_repository_it_is_only_ready() {
        let (result, asked) = approved(pull(true, "a", false, &[]), ready("a"));
        assert_eq!(result, Ok(false));
        assert_eq!(asked, ["markPullRequestReadyForReview"]);
    }

    #[test]
    fn one_that_is_ready_only_gets_the_label() {
        let (result, asked) = approved(pull(false, "a", true, &[]), Value::Null);
        assert_eq!(result, Ok(true));
        assert_eq!(asked, ["addLabelsToLabelable"]);
        let (result, asked) = approved(pull(false, "a", true, &["auto-merge"]), Value::Null);
        assert_eq!((result, asked.len()), (Ok(true), 0));
    }

    #[test]
    fn a_commit_the_user_has_not_seen_is_not_approved() {
        let (result, asked) = approved(pull(true, "b", true, &[]), ready("b"));
        assert_eq!((result, asked.len()), (Err(MOVED.into()), 0));
        let (result, asked) = approved(pull(true, "a", true, &[]), ready("b"));
        assert_eq!(result, Err(MOVED.into()), "it came in between");
        assert_eq!(
            asked[2..],
            ["convertPullRequestToDraft", "removeLabelsFromLabelable"]
        );
    }

    #[test]
    fn nothing_half_stays_if_github_refuses() {
        let refused = json!({"data": {"markPullRequestReadyForReview": null}, "errors": [{"message": "No rights"}]});
        let (result, asked) = approved(pull(true, "a", true, &[]), refused);
        assert!(result.unwrap_err().contains("No rights"));
        assert_eq!(asked.last().unwrap(), "removeLabelsFromLabelable");
    }

    #[test]
    fn issues_tell_what_blocks_them_and_who_may_label_them() {
        let issue = json!({"number": 4, "title": "Menu", "url": "u", "updatedAt": "2027-01-01T00:00:00Z",
            "labels": {"nodes": [{"name": "start"}]},
            "blockedBy": {"nodes": [{"number": 3, "state": "OPEN", "repository": {"nameWithOwner": "example/app"}}, {"number": 2, "state": "CLOSED", "repository": {"nameWithOwner": "example/app"}}]},
            "closedByPullRequestsReferences": {"nodes": [{"number": 9, "url": "p", "state": "OPEN"}]}});
        let found = answered(&json!({"data": {"viewer": {"login": "me"}, "rateLimit": {},
            "r0": {"nameWithOwner": "example/app", "viewerPermission": "READ", "issues": {"nodes": [issue]}},
            "merged": {"nodes": [{"number": 1, "url": "m", "title": "Old", "mergedAt": "2027-01-01T00:00:00Z", "repository": {"nameWithOwner": "example/app"}}, {}]}}}));
        assert_eq!(found.login.as_deref(), Some("me"));
        assert_eq!((found.issues.len(), found.merged.len()), (1, 1));
        let issue = &found.issues[0];
        assert_eq!(issue["blockedBy"], json!(["#3"]));
        assert_eq!(issue["pr"]["number"], 9);
        assert_eq!(issue["writes"], false);
    }

    #[test]
    fn a_pull_request_shows_its_pictures_and_first_words() {
        let html = "<p>Hi</p><img src=\"https://img.shields.io/x.svg\"><a><img alt=\"a\" src=\"https://private-user-images.githubusercontent.com/1.png?a=1&amp;b=2\"></a><img src=\"https://github.com/user-attachments/assets/2\">";
        assert_eq!(
            pictures(html),
            [
                "https://private-user-images.githubusercontent.com/1.png?a=1&b=2",
                "https://github.com/user-attachments/assets/2"
            ]
        );
        let text = "The language you chose stays after a reload of the login page.\n\nScreenshots\n\nBefore";
        assert_eq!(
            first_words(text),
            "The language you chose stays after a reload of the login page."
        );
    }
}
