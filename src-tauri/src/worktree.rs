//! New git worktrees for agents, started from the remote's current default branch.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long `origin` may take to answer before the local state is used.
const ORIGIN_WITHIN: Duration = Duration::from_secs(30);

pub struct Made {
    pub path: String,
    /// The branch it started from, `origin/<name>` or a local one.
    pub base: String,
    pub commit: String,
    /// Why it did not start from `origin`.
    pub note: Option<String>,
}

struct Start {
    base: String,
    commit: String,
    note: Option<String>,
}

struct Git<'a> {
    folder: &'a str,
}

impl Git<'_> {
    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = crate::proc::command("git");
        for set in [
            "core.hooksPath=/dev/null",
            "core.fsmonitor=false",
            "gc.auto=0",
            "maintenance.auto=false",
        ] {
            cmd.args(["-c", set]);
        }
        cmd.arg("-C").arg(self.folder).args(args);
        cmd.env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            .stdin(Stdio::null());
        cmd
    }

    fn run(&self, args: &[&str]) -> Result<std::process::Output, String> {
        self.command(args)
            .output()
            .map_err(|_| "git is not installed".to_string())
    }

    /// What a command prints, if it succeeds.
    fn ask(&self, args: &[&str]) -> Option<String> {
        let out = self.run(args).ok().filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    /// The same for a command that talks to a remote; it is ended at `until`.
    fn ask_until(&self, args: &[&str], until: Instant) -> Option<String> {
        let mut child = self
            .command(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(_)) => return None,
                Ok(None) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
        let out = child.wait_with_output().ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    fn commit(&self, name: &str) -> Option<String> {
        let name = format!("{name}^{{commit}}");
        self.ask(&["rev-parse", "--verify", "--quiet", &name])
    }

    /// Fetches `origin` and returns the name and commit of its default branch.
    fn fetch(&self, until: Instant) -> Option<(String, String)> {
        let head = self.ask_until(&["ls-remote", "--symref", "origin", "HEAD"], until)?;
        let default = head
            .lines()
            .find_map(|l| l.strip_prefix("ref: refs/heads/")?.split('\t').next())
            .map(str::to_owned)
            .or_else(|| self.known_default())?;
        let newest = head
            .lines()
            .find(|l| !l.starts_with("ref: "))
            .and_then(|l| l.split('\t').next())?;
        self.ask_until(&["fetch", "--quiet", "origin"], until)?;
        let tracked = format!("refs/remotes/origin/{default}");
        if self.commit(&tracked).as_deref() != Some(newest) {
            let only = format!("+refs/heads/{default}:{tracked}");
            self.ask_until(&["fetch", "--quiet", "origin", &only], until)?;
        }
        let commit = self.commit(&tracked)?;
        Some((default, commit))
    }

    /// The default branch of `origin` as this repository last noted it.
    fn known_default(&self) -> Option<String> {
        let head = self.ask(&["symbolic-ref", "-q", "refs/remotes/origin/HEAD"])?;
        head.strip_prefix("refs/remotes/origin/").map(str::to_owned)
    }

    fn start(&self, within: Duration) -> Result<Start, String> {
        let remote = self.ask(&["remote", "get-url", "origin"]).is_some();
        if remote {
            if let Some((default, commit)) = self.fetch(Instant::now() + within) {
                return Ok(Start {
                    base: format!("origin/{default}"),
                    commit,
                    note: None,
                });
            }
        }
        let why = if remote {
            "origin could not be fetched"
        } else {
            "The repository has no remote origin"
        };
        let names = self
            .known_default()
            .into_iter()
            .chain(["main".to_string(), "master".to_string()]);
        for name in names {
            let tracked = self.commit(&format!("refs/remotes/origin/{name}"));
            if let Some(commit) = self.commit(&format!("refs/heads/{name}")) {
                let range = format!("refs/heads/{name}..refs/remotes/origin/{name}");
                let count = tracked.and_then(|_| self.ask(&["rev-list", "--count", &range]));
                let behind = match count {
                    Some(n) => format!(
                        "which was {n} commit(s) behind origin/{name} when origin was last fetched"
                    ),
                    None => "and it is not known how far that is behind origin".into(),
                };
                return Ok(Start {
                    note: Some(format!(
                        "{why}, so the worktree starts from the local {name}, {behind}."
                    )),
                    base: name,
                    commit,
                });
            }
            if let Some(commit) = tracked {
                return Ok(Start {
                    base: format!("origin/{name}"),
                    commit,
                    note: Some(format!(
                        "{why}, so the worktree starts from origin/{name} as it was last fetched; it is not known how far that is behind."
                    )),
                });
            }
        }
        let commit = self
            .commit("HEAD")
            .ok_or("The repository has no commit to start from")?;
        Ok(Start {
            base: "HEAD".into(),
            commit,
            note: Some(format!(
                "{why} and no default branch was found, so the worktree starts from the commit checked out in the folder; it is not known how far that is behind."
            )),
        })
    }
}

/// Adds a git worktree on a new branch next to the repository of `folder`; never touches an
/// existing one. Waits for `origin`, so it does not belong on the host's loop.
pub fn add(folder: &str, branch: &str) -> Result<Made, String> {
    let git = Git { folder };
    let top = git.run(&["rev-parse", "--show-toplevel"])?;
    if !top.status.success() {
        return Err(format!("{folder:?} is not in a git repository"));
    }
    let top = PathBuf::from(String::from_utf8_lossy(&top.stdout).trim());
    let valid = git.ask(&["check-ref-format", "--branch", branch]).is_some();
    if !valid || branch.starts_with('-') {
        return Err(format!("{branch:?} is not a valid branch name"));
    }
    let own = format!("refs/heads/{branch}");
    if git
        .ask(&["show-ref", "--verify", "--quiet", &own])
        .is_some()
    {
        return Err(format!(
            "The branch {branch:?} exists already; choose a new name"
        ));
    }
    let repo = top
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let slug: String = branch
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let path = top.with_file_name(format!("{repo}.worktrees")).join(slug);
    if path.exists() {
        return Err(format!("{} exists already", path.display()));
    }
    let start = git.start(ORIGIN_WITHIN)?;
    let path = path.to_string_lossy().into_owned();
    let made = git.run(&[
        "worktree",
        "add",
        "--no-track",
        "-b",
        branch,
        &path,
        &start.commit,
    ])?;
    if !made.status.success() {
        return Err(format!(
            "git could not add the worktree: {}",
            String::from_utf8_lossy(&made.stderr).trim()
        ));
    }
    Ok(Made {
        path,
        base: start.base,
        commit: start.commit,
        note: start.note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    struct Repos {
        root: PathBuf,
        local: PathBuf,
        other: PathBuf,
    }

    impl Drop for Repos {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = crate::proc::command("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-C"])
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {err}");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn commit(dir: &Path, text: &str) -> String {
        std::fs::write(dir.join("a.txt"), text).unwrap();
        git(dir, &["add", "."]);
        git(dir, &["commit", "-q", "-m", text]);
        git(dir, &["rev-parse", "HEAD"])
    }

    /// A bare remote with two clones; `other` pushes what `local` does not have yet.
    fn repos() -> Repos {
        let root = std::env::temp_dir().join(format!("sr-worktree-{}", crate::bus::unique()));
        let (local, other) = (root.join("app"), root.join("other"));
        std::fs::create_dir_all(&other).unwrap();
        git(&root, &["init", "-q", "--bare", "-b", "main", "remote.git"]);
        git(&other, &["init", "-q", "-b", "main"]);
        git(&other, &["remote", "add", "origin", "../remote.git"]);
        commit(&other, "first");
        git(&other, &["push", "-q", "origin", "main"]);
        git(&root, &["clone", "-q", "remote.git", "app"]);
        Repos { root, local, other }
    }

    fn added(r: &Repos, branch: &str) -> Made {
        let made = add(&r.local.to_string_lossy(), branch).unwrap();
        let path = Path::new(&made.path);
        assert_eq!(git(path, &["rev-parse", "HEAD"]), made.commit);
        assert_eq!(git(path, &["rev-parse", "--abbrev-ref", "HEAD"]), branch);
        made
    }

    #[test]
    fn it_starts_at_the_commit_the_remote_has_now() {
        let r = repos();
        let old = git(&r.local, &["rev-parse", "main"]);
        let newest = commit(&r.other, "second");
        git(&r.other, &["push", "-q", "origin", "main"]);
        let made = added(&r, "feat/x");
        assert_eq!(made.commit, newest);
        assert_eq!(made.base, "origin/main");
        assert!(made.note.is_none());
        assert_eq!(git(&r.local, &["rev-parse", "main"]), old);
        let tracking = git(&r.local, &["config", "--get-regexp", "branch.*"]);
        assert!(!tracking.contains("feat/x"), "{tracking}");
    }

    #[test]
    fn it_follows_a_default_branch_that_changed_and_is_not_fetched() {
        let r = repos();
        git(&r.local, &["remote", "set-branches", "origin", "main"]);
        git(&r.other, &["checkout", "-q", "-b", "trunk"]);
        let newest = commit(&r.other, "on trunk");
        git(&r.other, &["push", "-q", "origin", "trunk"]);
        let bare = r.root.join("remote.git");
        git(&bare, &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
        let made = added(&r, "x");
        assert_eq!((made.base.as_str(), made.commit), ("origin/trunk", newest));
    }

    #[test]
    fn without_the_remote_it_says_how_far_behind_the_local_branch_was() {
        let r = repos();
        let old = git(&r.local, &["rev-parse", "main"]);
        commit(&r.other, "second");
        commit(&r.other, "third");
        git(&r.other, &["push", "-q", "origin", "main"]);
        git(&r.local, &["fetch", "-q", "origin"]);
        git(&r.local, &["checkout", "-q", "-b", "elsewhere"]);
        commit(&r.local, "not this one");
        std::fs::rename(r.root.join("remote.git"), r.root.join("gone.git")).unwrap();
        let made = added(&r, "x");
        assert_eq!((made.base.as_str(), &made.commit), ("main", &old));
        let note = made.note.unwrap();
        assert!(note.contains("could not be fetched"), "{note}");
        assert!(note.contains("2 commit(s) behind origin/main"), "{note}");

        git(&r.local, &["remote", "remove", "origin"]);
        let made = added(&r, "y");
        assert_eq!((made.base.as_str(), &made.commit), ("main", &old));
        let note = made.note.unwrap();
        assert!(note.contains("no remote origin"), "{note}");
        assert!(note.contains("not known"), "{note}");
    }

    #[test]
    fn a_remote_that_does_not_answer_in_time_is_left() {
        let r = repos();
        let folder = r.local.to_string_lossy().into_owned();
        let start = Git { folder: &folder }.start(Duration::ZERO).unwrap();
        assert_eq!(start.base, "main");
        assert!(start.note.unwrap().contains("could not be fetched"));
    }

    #[test]
    fn an_existing_branch_or_folder_is_not_touched() {
        let r = repos();
        let folder = r.local.to_string_lossy().into_owned();
        let refused = |branch: &str| add(&folder, branch).err().unwrap();
        git(&r.local, &["branch", "taken"]);
        let before = git(&r.local, &["rev-parse", "taken"]);
        commit(&r.other, "second");
        git(&r.other, &["push", "-q", "origin", "main"]);
        assert!(refused("taken").contains("exists"));
        assert_eq!(git(&r.local, &["rev-parse", "taken"]), before);
        let there = r.root.join("app.worktrees").join("feat-y");
        std::fs::create_dir_all(&there).unwrap();
        std::fs::write(there.join("mine"), "kept").unwrap();
        assert!(refused("feat/y").contains("exists"));
        assert_eq!(std::fs::read_to_string(there.join("mine")).unwrap(), "kept");
        assert!(git(&r.local, &["branch", "--list", "feat/y"]).is_empty());
        assert!(refused("no good").contains("not a valid"));
    }
}
