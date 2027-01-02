//! New git worktrees for agents, started from the remote's current default branch.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long `origin` may take to answer before the local state is used.
const ORIGIN_WITHIN: Duration = Duration::from_secs(30);

pub struct Made {
    pub path: String,
    /// The main checkout of its repository, which stays when worktrees go.
    pub repo: String,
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
            "core.longpaths=true",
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

    /// The folder all worktrees of the repository share, `.git` of the main checkout.
    fn common(&self) -> Option<String> {
        self.ask(&["rev-parse", "--path-format=absolute", "--git-common-dir"])
    }

    fn is_inside(&self, commit: &str, of: &str) -> bool {
        self.run(&["merge-base", "--is-ancestor", commit, of])
            .is_ok_and(|o| o.status.success())
    }

    /// Whether `head`, the head of a pull request, has `commit`: others may have pushed to
    /// it after this worktree did.
    fn is_part_of(&self, commit: &str, head: &str) -> bool {
        if commit == head {
            return true;
        }
        if self.commit(head).is_none() {
            let until = Instant::now() + ORIGIN_WITHIN;
            self.ask_until(&["fetch", "--quiet", "origin", head], until);
        }
        self.is_inside(commit, head)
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

    /// The default branch as last fetched from `origin`, or the local one without a remote.
    fn default_ref(&self) -> Option<String> {
        let names = self
            .known_default()
            .into_iter()
            .chain(["main".to_string(), "master".to_string()]);
        let remote = self.ask(&["remote", "get-url", "origin"]).is_some();
        let prefix = if remote {
            "refs/remotes/origin/"
        } else {
            "refs/heads/"
        };
        names
            .map(|name| format!("{prefix}{name}"))
            .find(|r| self.commit(r).is_some())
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

/// How many times a worktree that is still in use is tried again.
const REMOVE_TRIES: usize = 10;

/// Why a worktree stays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stays {
    /// It holds work that is nowhere else.
    Needed(&'static str),
    /// Something is in the way that may pass.
    ForNow(&'static str),
}

fn aside(path: &str) -> String {
    format!("{path}.leaving")
}

/// Whether a program has something in the folder open. Windows refuses to rename it then, while
/// git would delete the files around the open one.
fn in_use(path: &str) -> bool {
    if !cfg!(windows) {
        return false;
    }
    if std::fs::rename(path, aside(path)).is_err() {
        return true;
    }
    for _ in 0..50 {
        if std::fs::rename(aside(path), path).is_ok() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

/// The branch checked out in a worktree.
pub fn current_branch(path: &str) -> Option<String> {
    if let Some(noted) = crate::repo::checked_out(std::path::Path::new(path)) {
        return noted;
    }
    Git { folder: path }.ask(&["symbolic-ref", "--short", "-q", "HEAD"])
}

/// Whether `head`, the head of a pull request, has the work of an agent: what its worktree at
/// `path` has checked out, or `branch` in `repo` once that folder is gone. May ask `origin`.
pub fn is_covered(repo: &str, path: &str, branch: &str, head: &str) -> bool {
    let here = std::path::Path::new(path).is_dir();
    let git = Git {
        folder: if here { path } else { repo },
    };
    let tip = if here {
        "HEAD".to_string()
    } else {
        format!("refs/heads/{branch}")
    };
    match git.commit(&tip) {
        Some(commit) => git.is_part_of(&commit, head),
        None => !here,
    }
}

/// Removes the worktree at `path` if everything in it is committed and `branch` and the checked
/// out commit are in the default branch or in a head that `kept` gives for a branch, which is none
/// if it could not be asked. Says why it stays otherwise. Deletes no branch.
pub fn retire(
    path: &str,
    branch: &str,
    kept: impl Fn(&str) -> Option<Vec<String>>,
) -> Result<(), Stays> {
    if !std::path::Path::new(path).is_dir() {
        if !std::path::Path::new(&aside(path)).is_dir() {
            return Ok(());
        }
        std::fs::rename(aside(path), path).map_err(|_| Stays::ForNow("it is still in use"))?;
    }
    let there = Git { folder: path };
    match there.ask(&["status", "--porcelain", "--untracked-files=normal"]) {
        Some(changes) if changes.is_empty() => {}
        Some(_) => return Err(Stays::Needed("it has uncommitted files")),
        None => return Err(Stays::ForNow("git could not read it")),
    }
    let common = there
        .common()
        .ok_or(Stays::ForNow("git could not read it"))?;
    there.ask_until(
        &["fetch", "--quiet", "origin"],
        Instant::now() + ORIGIN_WITHIN,
    );
    let default = there.default_ref();
    let current = current_branch(path);
    let own = format!("refs/heads/{branch}");
    let tips = [
        there
            .commit("HEAD")
            .map(|c| (current.unwrap_or_else(|| branch.to_string()), c)),
        there.commit(&own).map(|c| (branch.to_string(), c)),
    ];
    for (name, commit) in tips.into_iter().flatten() {
        if default
            .as_deref()
            .is_some_and(|default| there.is_inside(&commit, default))
        {
            continue;
        }
        let heads = kept(&name).ok_or(Stays::ForNow("GitHub could not be asked"))?;
        if !heads.iter().any(|h| there.is_part_of(&commit, h)) {
            return Err(Stays::Needed(
                "it has commits that are in no merged or closed pull request",
            ));
        }
    }
    let git = Git { folder: &common };
    for _ in 0..REMOVE_TRIES {
        if !in_use(path)
            && git
                .run(&["worktree", "remove", path])
                .is_ok_and(|o| o.status.success())
        {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(Stays::ForNow("it is still in use"))
}

/// Puts a removed worktree back where it was, on its branch; an empty folder if git cannot.
pub fn restore(folder: &str, path: &str, branch: &str) -> Result<(), String> {
    if std::path::Path::new(path).is_dir() {
        return Ok(());
    }
    let git = Git { folder };
    let added = git
        .run(&["worktree", "add", path, branch])
        .is_ok_and(|o| o.status.success());
    if added {
        return Ok(());
    }
    std::fs::create_dir_all(path).map_err(|e| format!("Its folder could not be made again: {e}"))
}

/// Makes sure that the worktree of `branch` is at `path`: one that is there stays as it is, one that
/// was removed comes back on the branch, which is fetched if only `origin` has it.
pub fn again(folder: &str, path: &str, branch: &str) -> Result<(), String> {
    let there = std::path::Path::new(path);
    if there.join(".git").exists() {
        return Ok(());
    }
    if there
        .read_dir()
        .is_ok_and(|mut files| files.next().is_some())
    {
        return Err(format!("{path:?} is no git worktree any more"));
    }
    let git = Git { folder };
    let local = format!("refs/heads/{branch}");
    let tracked = format!("refs/remotes/origin/{branch}");
    let onto = format!("origin/{branch}");
    let mut args = vec!["worktree", "add"];
    match git.commit(&local) {
        Some(_) => args.extend([path, branch]),
        None => {
            let spec = format!("+{local}:{tracked}");
            let until = Instant::now() + ORIGIN_WITHIN;
            git.ask_until(&["fetch", "--quiet", "origin", &spec], until)
                .ok_or_else(|| format!("The branch {branch} is neither here nor on origin"))?;
            args.extend(["--track", "-b", branch, path, &onto]);
        }
    }
    let mut made = git.run(&args)?;
    if !made.status.success() {
        // A folder that was deleted by hand is still known to git.
        git.run(&["worktree", "prune"])?;
        made = git.run(&args)?;
    }
    match made.status.success() {
        true => Ok(()),
        false => Err(format!(
            "git could not add the worktree: {}",
            String::from_utf8_lossy(&made.stderr).trim()
        )),
    }
}

/// Where a fresh agent goes on with `branch`: in the worktree that has it, else in a new one. Not in
/// the user's own checkout.
pub fn place(folder: &str, branch: &str) -> Result<String, String> {
    let git = Git { folder };
    let all = git.ask(&["worktree", "list", "--porcelain"]);
    let all = all.ok_or_else(|| format!("{folder:?} is not in a git repository"))?;
    let wanted = format!("branch refs/heads/{branch}");
    for (i, tree) in all.replace('\r', "").split("\n\n").enumerate() {
        let path = tree.lines().find_map(|l| l.strip_prefix("worktree "));
        let (Some(path), true) = (path, tree.lines().any(|l| l == wanted)) else {
            continue;
        };
        return match i {
            0 => Err(format!(
                "Its branch {branch} is checked out in your own folder {path}. Switch that to another branch first."
            )),
            _ => Ok(path.to_string()),
        };
    }
    let top = main_checkout(&git, folder);
    let path = worktree_path(std::path::Path::new(&top), branch);
    Ok(path.to_string_lossy().into_owned())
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
    let path = worktree_path(&top, branch);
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
        repo: main_checkout(&git, folder),
        base: start.base,
        commit: start.commit,
        note: start.note,
    })
}

/// The folder whose `.git` the repository of `folder` keeps everything in.
fn main_checkout(git: &Git, folder: &str) -> String {
    git.common()
        .map(PathBuf::from)
        .filter(|common| common.file_name().is_some_and(|n| n == ".git"))
        .and_then(|common| Some(common.parent()?.to_string_lossy().into_owned()))
        .unwrap_or_else(|| folder.to_string())
}

/// Where the worktree of `branch` goes: next to the repository, in `<name>.worktrees`.
fn worktree_path(top: &std::path::Path, branch: &str) -> PathBuf {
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
    top.with_file_name(format!("{repo}.worktrees")).join(slug)
}

/// Whether everything in `folder` is committed and `origin` has `branch` at the checked out
/// commit, so that another computer gets exactly this work. Waits for `origin`.
pub fn pushed(folder: &str, branch: &str) -> Result<(), String> {
    let git = Git { folder };
    match git.ask(&["status", "--porcelain"]) {
        Some(changes) if changes.is_empty() => {}
        Some(_) => return Err("It has uncommitted files: commit and push them first.".into()),
        None => return Err("git could not read the worktree.".into()),
    }
    let head = git.commit("HEAD").ok_or("The worktree has no commit.")?;
    let wanted = format!("refs/heads/{branch}");
    let there = git
        .ask_until(
            &["ls-remote", "origin", &wanted],
            Instant::now() + ORIGIN_WITHIN,
        )
        .ok_or("origin could not be asked.")?;
    match there.split_whitespace().next() {
        None => Err(format!(
            "origin does not have the branch {branch} yet: push it first."
        )),
        Some(commit) if commit != head => Err(format!(
            "origin has {branch} at another commit than your worktree: push your latest commits first."
        )),
        Some(_) => Ok(()),
    }
}

/// Whether nothing was changed in `folder` since its worktree was made at `base`.
pub fn untouched(folder: &str, base: &str) -> bool {
    let git = Git { folder };
    let clean = git.ask(&["status", "--porcelain"]);
    clean.is_some_and(|c| c.is_empty()) && git.commit("HEAD").is_some_and(|head| head == base)
}

/// Adds a worktree on a branch that `origin` has, at its newest commit, and lets it track it, so
/// that a plain push goes there. A local branch of that name is moved only if `origin` has all
/// of it. Waits for `origin`.
pub fn add_branch(folder: &str, branch: &str) -> Result<Made, String> {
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
    let path = worktree_path(&top, branch);
    if path.exists() {
        return Err(format!("{} exists already", path.display()));
    }
    let tracked = format!("refs/remotes/origin/{branch}");
    let spec = format!("+refs/heads/{branch}:{tracked}");
    git.ask_until(
        &["fetch", "--quiet", "origin", &spec],
        Instant::now() + ORIGIN_WITHIN,
    )
    .ok_or_else(|| format!("origin could not be fetched or has no branch {branch}"))?;
    let commit = git
        .commit(&tracked)
        .ok_or_else(|| format!("origin has no branch {branch}"))?;
    let own = format!("refs/heads/{branch}");
    if let Some(local) = git.commit(&own) {
        let inside = git
            .run(&["merge-base", "--is-ancestor", &local, &commit])
            .is_ok_and(|o| o.status.success());
        if !inside {
            return Err(format!(
                "The branch {branch} exists here with commits origin does not have; nothing was changed"
            ));
        }
    }
    let path = path.to_string_lossy().into_owned();
    let made = git.run(&[
        "worktree",
        "add",
        "--track",
        "-B",
        branch,
        &path,
        &format!("origin/{branch}"),
    ])?;
    if !made.status.success() {
        return Err(format!(
            "git could not add the worktree: {}",
            String::from_utf8_lossy(&made.stderr).trim()
        ));
    }
    Ok(Made {
        path,
        repo: main_checkout(&git, folder),
        base: format!("origin/{branch}"),
        commit,
        note: None,
    })
}

/// The newest commits of `branch` on `origin` as this repository last fetched them.
pub fn pushed_commits(folder: &str, branch: &str) -> Vec<String> {
    let tracked = format!("refs/remotes/origin/{branch}");
    Git { folder }
        .ask(&["rev-list", "-n", "500", &tracked])
        .map(|l| l.lines().map(str::to_owned).collect())
        .unwrap_or_default()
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
    fn a_fresh_agent_goes_on_where_the_branch_is_but_not_in_the_checkout_of_the_user() {
        let r = repos();
        let local = r.local.to_string_lossy().into_owned();
        let made = added(&r, "feat/x");
        let same = |a: &str, b: &str| {
            std::fs::canonicalize(a).unwrap() == std::fs::canonicalize(b).unwrap()
        };
        assert!(same(&place(&local, "feat/x").unwrap(), &made.path));
        assert!(place(&local, "main")
            .unwrap_err()
            .contains("your own folder"));
        let new = place(&local, "feat/y").unwrap();
        assert!(
            new.ends_with("feat-y") && !Path::new(&new).exists(),
            "{new}"
        );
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
    fn a_worktree_goes_only_when_it_is_clean_and_merged() {
        let r = repos();
        let folder = r.local.to_string_lossy().into_owned();
        let made = added(&r, "task/x");
        let path = Path::new(&made.path);
        let none = |_: &str| Some(Vec::new());
        std::fs::write(path.join("new.txt"), "n").unwrap();
        assert_eq!(
            retire(&made.path, "task/x", none),
            Err(Stays::Needed("it has uncommitted files"))
        );
        git(path, &["add", "."]);
        git(path, &["commit", "-q", "-m", "work"]);
        assert_eq!(
            retire(&made.path, "task/x", none),
            Err(Stays::Needed(
                "it has commits that are in no merged or closed pull request"
            ))
        );
        let head = git(path, &["rev-parse", "HEAD"]);
        let older = head.clone();
        std::fs::write(path.join("new.txt"), "more").unwrap();
        git(path, &["commit", "-q", "-am", "after the merge"]);
        assert_eq!(
            retire(&made.path, "task/x", |_| Some(vec![older.clone()])),
            Err(Stays::Needed(
                "it has commits that are in no merged or closed pull request"
            ))
        );
        assert_eq!(
            retire(&made.path, "task/x", |_| None),
            Err(Stays::ForNow("GitHub could not be asked"))
        );
        let head = git(path, &["rev-parse", "HEAD"]);
        assert_eq!(
            retire(&made.path, "task/x", |_| Some(vec![head.clone()])),
            Ok(())
        );
        assert!(!path.exists());
        assert!(!git(&r.local, &["branch", "--list", "task/x"]).is_empty());

        restore(&folder, &made.path, "task/x").unwrap();
        assert_eq!(git(path, &["rev-parse", "HEAD"]), head);
        git(path, &["push", "-q", "origin", "task/x:main"]);
        assert_eq!(retire(&made.path, "task/x", none), Ok(()));
    }

    #[test]
    fn a_worktree_goes_when_its_pull_request_got_more_commits_before_the_merge() {
        let r = repos();
        let folder = r.local.to_string_lossy().into_owned();
        let made = added(&r, "task/x");
        let real = |p: &Path| std::fs::canonicalize(p).unwrap();
        assert_eq!(real(Path::new(&made.repo)), real(&r.local));
        let path = Path::new(&made.path);
        commit(path, "work");
        git(path, &["push", "-q", "origin", "task/x"]);
        git(&r.other, &["fetch", "-q", "origin"]);
        git(&r.other, &["checkout", "-q", "task/x"]);
        let head = commit(&r.other, "a fix by somebody else");
        git(&r.other, &["push", "-q", "origin", "task/x"]);
        let merged = |_: &str| Some(vec![head.clone()]);
        assert_eq!(retire(&made.path, "task/x", merged), Ok(()));
        assert!(!path.exists());

        restore(&folder, &made.path, "task/x").unwrap();
        commit(path, "only here");
        assert_eq!(
            retire(&made.path, "task/x", merged),
            Err(Stays::Needed(
                "it has commits that are in no merged or closed pull request"
            ))
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_worktree_with_an_open_file_loses_nothing_and_goes_later() {
        use std::os::windows::fs::OpenOptionsExt;
        let r = repos();
        let made = added(&r, "task/x");
        let path = Path::new(&made.path);
        std::fs::create_dir(path.join("sub")).unwrap();
        std::fs::write(path.join("sub").join("b.txt"), "b").unwrap();
        git(path, &["add", "."]);
        git(path, &["commit", "-q", "-m", "work"]);
        let head = git(path, &["rev-parse", "HEAD"]);
        let merged = |_: &str| Some(vec![head.clone()]);
        let open = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(path.join("sub").join("b.txt"))
            .unwrap();
        assert_eq!(
            retire(&made.path, "task/x", merged),
            Err(Stays::ForNow("it is still in use"))
        );
        assert!(git(path, &["status", "--porcelain"]).is_empty());
        drop(open);
        std::fs::rename(path, aside(&made.path)).unwrap();
        assert_eq!(retire(&made.path, "task/x", merged), Ok(()));
        assert!(!path.exists() && !Path::new(&aside(&made.path)).exists());
    }

    #[test]
    fn a_worktree_with_very_long_paths_goes_completely() {
        let r = repos();
        let made = added(&r, "task/x");
        let path = Path::new(&made.path);
        std::fs::write(path.join(".gitignore"), "built\n").unwrap();
        git(path, &["add", "."]);
        git(path, &["commit", "-q", "-m", "work"]);
        let head = git(path, &["rev-parse", "HEAD"]);
        let deep = ["a", "b", "c"]
            .iter()
            .fold(path.join("built"), |p, name| p.join(name.repeat(100)));
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("out"), "o").unwrap();
        assert_eq!(
            retire(&made.path, "task/x", |_| Some(vec![head.clone()])),
            Ok(())
        );
        assert!(!path.exists());
    }

    #[test]
    fn a_remote_never_fetched_proves_nothing_merged() {
        let r = repos();
        let made = added(&r, "task/x");
        let path = Path::new(&made.path);
        commit(path, "work");
        git(&r.local, &["remote", "set-url", "origin", "nowhere"]);
        git(&r.local, &["update-ref", "-d", "refs/remotes/origin/HEAD"]);
        git(&r.local, &["update-ref", "-d", "refs/remotes/origin/main"]);
        assert_eq!(
            retire(&made.path, "task/x", |_| Some(Vec::new())),
            Err(Stays::Needed(
                "it has commits that are in no merged or closed pull request"
            ))
        );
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
    #[test]
    fn a_branch_is_pushed_when_origin_has_it_at_the_checked_out_commit() {
        let r = repos();
        let made = added(&r, "task/x");
        let path = Path::new(&made.path);
        let say = |r: Result<(), String>| r.unwrap_err();
        assert!(say(pushed(&made.path, "task/x")).contains("does not have the branch"));
        git(path, &["push", "-q", "origin", "task/x"]);
        assert_eq!(pushed(&made.path, "task/x"), Ok(()));
        commit(path, "more");
        assert!(say(pushed(&made.path, "task/x")).contains("another commit"));
        git(path, &["push", "-q", "origin", "task/x"]);
        std::fs::write(path.join("new.txt"), "n").unwrap();
        assert!(say(pushed(&made.path, "task/x")).contains("uncommitted"));
    }

    #[test]
    fn a_worktree_comes_back_with_its_commits_and_one_that_is_there_stays() {
        let r = repos();
        let folder = r.local.to_string_lossy().into_owned();
        let made = added(&r, "task/x");
        let path = Path::new(&made.path);
        std::fs::write(path.join("half.txt"), "h").unwrap();
        assert_eq!(again(&folder, &made.path, "task/x"), Ok(()));
        assert!(path.join("half.txt").is_file());

        let work = commit(path, "not pushed");
        std::fs::remove_dir_all(path).unwrap();
        assert_eq!(again(&folder, &made.path, "task/x"), Ok(()));
        assert_eq!(git(path, &["rev-parse", "HEAD"]), work);

        git(path, &["push", "-q", "origin", "task/x"]);
        git(&r.local, &["worktree", "remove", "--force", &made.path]);
        git(&r.local, &["branch", "-D", "task/x"]);
        assert_eq!(again(&folder, &made.path, "task/x"), Ok(()));
        assert_eq!(git(path, &["rev-parse", "HEAD"]), work);

        git(&r.local, &["worktree", "remove", "--force", &made.path]);
        std::fs::create_dir_all(path).unwrap();
        std::fs::write(path.join("mine.txt"), "m").unwrap();
        assert!(again(&folder, &made.path, "task/x").is_err());
        assert!(path.join("mine.txt").is_file());
    }

    #[test]
    fn a_branch_of_origin_gets_a_worktree_that_pushes_back() {
        let r = repos();
        let folder = r.local.to_string_lossy().into_owned();
        git(&r.other, &["checkout", "-q", "-b", "task/x"]);
        let tip = commit(&r.other, "on x");
        git(&r.other, &["push", "-q", "-u", "origin", "task/x"]);
        let made = add_branch(&folder, "task/x").unwrap();
        let path = Path::new(&made.path);
        assert_eq!((made.base.as_str(), &made.commit), ("origin/task/x", &tip));
        assert_eq!(git(path, &["rev-parse", "HEAD"]), tip);
        assert_eq!(
            git(path, &["rev-parse", "--abbrev-ref", "@{upstream}"]),
            "origin/task/x"
        );

        let work = commit(path, "helper work");
        git(path, &["push", "-q"]);
        let bare = r.root.join("remote.git");
        assert_eq!(git(&bare, &["rev-parse", "task/x"]), work);
        assert_eq!(pushed_commits(&folder, "task/x")[0], work);
        assert_eq!(
            retire(&made.path, "task/x", |_| Some(pushed_commits(
                &folder, "task/x"
            ))),
            Ok(())
        );

        git(&r.other, &["pull", "-q", "--ff-only", "origin", "task/x"]);
        let newest = commit(&r.other, "origin goes on");
        git(&r.other, &["push", "-q", "origin", "task/x"]);
        let again = add_branch(&folder, "task/x").unwrap();
        assert_eq!(again.commit, newest);
        assert_eq!(git(Path::new(&again.path), &["rev-parse", "HEAD"]), newest);

        commit(Path::new(&again.path), "never pushed");
        git(&r.local, &["worktree", "remove", "--force", &again.path]);
        let refused = add_branch(&folder, "task/x").err().unwrap();
        assert!(
            refused.contains("commits origin does not have"),
            "{refused}"
        );
        let missing = add_branch(&folder, "task/none").err().unwrap();
        assert!(missing.contains("task/none"), "{missing}");
        assert!(add_branch(&folder, "no good")
            .err()
            .unwrap()
            .contains("not a valid"));
    }
}
