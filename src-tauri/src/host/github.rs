//! The open pull request of a task's branch, asked through `gh`.

use serde_json::Value;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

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
