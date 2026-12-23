//! The pull requests of an agent's branch, asked through `gh`.

use serde_json::{json, Value};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::model::PullRequest;

const ANSWERS_WITHIN: Duration = Duration::from_secs(30);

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

/// What became of the pull requests of a branch.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Stand {
    /// There is none.
    Missing,
    Open {
        pr: Value,
        draft: bool,
    },
    Over {
        pr: Value,
        merged: bool,
    },
}

impl Stand {
    /// The pull request as the row of its agent shows it.
    pub(super) fn shown(&self) -> Option<PullRequest> {
        let (pr, draft, over) = match self {
            Stand::Missing => return None,
            Stand::Open { pr, draft } => (pr, *draft, None),
            Stand::Over { pr, merged: true } => (pr, false, Some("merged")),
            Stand::Over { pr, .. } => (pr, false, Some("closed")),
        };
        Some(PullRequest {
            number: pr["number"].as_u64()?,
            url: pr["url"].as_str()?.to_string(),
            draft,
            over: over.map(Into::into),
        })
    }
}

/// The pull requests of `branch` in the project's own repository, the newest first. A fork may
/// have a branch of the same name; its pull requests are left out.
fn pull_requests(project: &str, folder: &str, branch: &str) -> Result<Vec<Value>, Trouble> {
    let mut cmd = gh();
    cmd.current_dir(folder)
        .args(["pr", "list", "--head", branch, "--state", "all"])
        .args(["--limit", "20", "--json"])
        .arg("number,url,state,isDraft,headRefOid,isCrossRepository,closedAt");
    if repository(project).is_some() {
        cmd.args(["--repo", project]);
    }
    let found = output(cmd, ANSWERS_WITHIN)?;
    let mut list: Vec<Value> =
        serde_json::from_str(&found).map_err(|_| Trouble::passing("gh gave no list"))?;
    list.retain(|pr| pr["isCrossRepository"] != true);
    Ok(list)
}

fn stand_of(list: &[Value]) -> Stand {
    let named = |pr: &Value| json!({"number": pr["number"], "url": pr["url"]});
    let with = |state: &str| list.iter().find(|pr| pr["state"] == state);
    if let Some(pr) = with("OPEN") {
        return Stand::Open {
            pr: named(pr),
            draft: pr["isDraft"] == true,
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

/// What became of the pull requests of `branch`, and whether there is work that came after. One
/// that is over is left out unless `counts`.
pub(super) fn stand(
    project: &str,
    folder: &str,
    branch: &str,
    counts: impl Fn(&Value) -> bool,
    covers: impl Fn(&Value) -> bool,
) -> Result<(Stand, bool), Trouble> {
    let mut list = pull_requests(project, folder, branch)?;
    list.retain(|pr| pr["state"] == "OPEN" || counts(pr));
    Ok(chosen(list, covers))
}

/// The heads of the merged pull requests of `branch`; none if GitHub could not be asked.
pub(super) fn merged_heads(project: &str, folder: &str, branch: &str) -> Option<Vec<String>> {
    let list = match pull_requests(project, folder, branch) {
        Ok(list) => list,
        Err(_) if repository(project).is_some() => return None,
        Err(_) => Vec::new(),
    };
    let merged = list.iter().filter(|pr| pr["state"] == "MERGED");
    Some(
        merged
            .filter_map(|pr| pr["headRefOid"].as_str().map(str::to_owned))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_shows_whether_its_pull_request_is_a_draft_or_over() {
        let pr = json!({"number": 7, "url": "u"});
        let shown = |draft: bool, over: Option<&str>| {
            Some(PullRequest {
                number: 7,
                url: "u".into(),
                draft,
                over: over.map(Into::into),
            })
        };
        for draft in [true, false] {
            let pr = pr.clone();
            assert_eq!(Stand::Open { pr, draft }.shown(), shown(draft, None));
        }
        for (merged, over) in [(true, "merged"), (false, "closed")] {
            let pr = pr.clone();
            assert_eq!(Stand::Over { pr, merged }.shown(), shown(false, Some(over)));
        }
        assert_eq!(Stand::Missing.shown(), None);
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
                draft: false
            }
        );
        assert_eq!(
            stand_of(&[pr(9, "OPEN")]),
            Stand::Open {
                pr: named(9),
                draft: true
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
