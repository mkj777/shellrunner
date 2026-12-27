//! The GitHub repository a folder belongs to.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const KEPT: Duration = Duration::from_secs(10);
const FORGOTTEN: Duration = Duration::from_secs(600);

struct Seen {
    found: Option<String>,
    looked: Option<Instant>,
    asked: Instant,
    looking: bool,
}

static SEEN: LazyLock<Mutex<HashMap<String, Seen>>> = LazyLock::new(Mutex::default);
static CHANGED: AtomicBool = AtomicBool::new(false);

fn seen() -> std::sync::MutexGuard<'static, HashMap<String, Seen>> {
    SEEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether an answer of `github` changed since the last call.
pub fn changed() -> bool {
    CHANGED.swap(false, Ordering::Relaxed)
}

/// `owner/repo` of the folder's repository, if it is on GitHub. Never waits:
/// the folder is read on its own thread, as a network drive may take long.
pub fn github(cwd: &str) -> Option<String> {
    let mut seen = seen();
    seen.retain(|_, s| s.looking || s.asked.elapsed() < FORGOTTEN);
    let entry = seen.entry(cwd.to_owned()).or_insert(Seen {
        found: None,
        looked: None,
        asked: Instant::now(),
        looking: false,
    });
    entry.asked = Instant::now();
    let stale = entry.looked.is_none_or(|at| at.elapsed() >= KEPT);
    if stale && !entry.looking && !cwd.starts_with(r"\wsl") {
        entry.looking = true;
        let cwd = cwd.to_owned();
        std::thread::spawn(move || {
            let found = look(Path::new(&cwd));
            if let Some(entry) = self::seen().get_mut(&cwd) {
                if entry.found != found {
                    CHANGED.store(true, Ordering::Relaxed);
                }
                entry.found = found;
                entry.looked = Some(Instant::now());
                entry.looking = false;
            }
        });
    }
    entry.found.clone()
}

fn look(cwd: &Path) -> Option<String> {
    if cwd.as_os_str().is_empty() {
        return None;
    }
    let config = cwd.ancestors().find_map(git_dir)?.join("config");
    of_config(&std::fs::read_to_string(config).ok()?)
}

/// The root of the repository `cwd` is in, and its `owner/repo` if it is on GitHub. Reads the disk.
pub fn project(cwd: &Path) -> Option<(PathBuf, Option<String>)> {
    if cwd.as_os_str().is_empty() {
        return None;
    }
    let root = cwd.ancestors().find(|dir| git_dir(dir).is_some())?;
    Some((root.to_path_buf(), look(root)))
}

/// Whether the working copy at `dir` is a worktree, also one its repository has forgotten; a
/// submodule is none.
pub fn is_worktree(dir: &Path) -> bool {
    dir.join(".git").is_file()
        && own_git_dir(dir).is_some_and(|own| !own.exists() || own.join("commondir").is_file())
}

/// The main checkout of the repository `dir` is in. A worktree counts only if the repository knows
/// it, so that no folder can pose as one.
pub fn main_checkout(dir: &Path) -> Option<PathBuf> {
    let root = dir.ancestors().find(|dir| dir.join(".git").exists())?;
    let dot = root.join(".git");
    if dot.is_dir() {
        return Some(root.to_path_buf());
    }
    if !known_worktree(root) {
        return None;
    }
    let own = own_git_dir(root)?;
    let common = own.ancestors().nth(2)?;
    (common.file_name()? == ".git").then(|| common.parent().map(Path::to_path_buf))?
}

/// Whether the repository of the worktree at `dir` still points back to it.
pub fn known_worktree(dir: &Path) -> bool {
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    let back = own_git_dir(dir).and_then(|own| {
        let back = std::fs::read_to_string(own.join("gitdir")).ok()?;
        real(&own.join(back.trim()))
    });
    back.is_some() && back == real(&dir.join(".git"))
}

/// The branch checked out in the working copy at `dir`, without starting git; `Some(None)` is a
/// commit without a branch, and `None` says that git has to be asked.
pub fn checked_out(dir: &Path) -> Option<Option<String>> {
    let head = std::fs::read_to_string(own_git_dir(dir)?.join("HEAD")).ok()?;
    match head.trim().strip_prefix("ref: refs/heads/") {
        Some(".invalid") => None,
        Some(branch) => Some(Some(branch.to_string())),
        None => head
            .trim()
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
            .then_some(None),
    }
}

/// The folder git keeps for the working copy at `dir` alone.
fn own_git_dir(dir: &Path) -> Option<PathBuf> {
    let dot = dir.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    let link = std::fs::read_to_string(dot).ok()?;
    Some(dir.join(link.strip_prefix("gitdir:")?.trim()))
}

/// The folder holding the config of the repository at `dir`, also for worktrees.
fn git_dir(dir: &Path) -> Option<PathBuf> {
    let own = own_git_dir(dir)?;
    if own == dir.join(".git") {
        return Some(own);
    }
    match std::fs::read_to_string(own.join("commondir")) {
        Ok(common) => Some(own.join(common.trim())),
        Err(_) => Some(own),
    }
}

/// The GitHub remote of a git config, `origin` before any other.
fn of_config(config: &str) -> Option<String> {
    let mut remote = None;
    let mut first = None;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            remote = line
                .strip_prefix("[remote \"")
                .and_then(|r| r.split_once("\"]"))
                .map(|(name, _)| name);
            continue;
        }
        let Some((name, (key, url))) = remote.zip(line.split_once('=')) else {
            continue;
        };
        if key.trim() != "url" {
            continue;
        }
        let Some(repo) = of_url(url.trim()) else {
            continue;
        };
        if name == "origin" {
            return Some(repo);
        }
        first.get_or_insert(repo);
    }
    first
}

pub(crate) fn of_url(url: &str) -> Option<String> {
    let (host, path) = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?,
        None => url.split_once(':')?,
    };
    let host = host.rsplit('@').next()?.split(':').next()?;
    let host = host.to_ascii_lowercase();
    let alias = host.starts_with("github.com-");
    if !alias && !["github.com", "ssh.github.com"].contains(&host.as_str()) {
        return None;
    }
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, repo) = path.split_once('/')?;
    (!owner.is_empty() && !repo.is_empty() && !repo.contains('/'))
        .then(|| format!("{owner}/{repo}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus;

    #[test]
    fn github_addresses_are_read() {
        for url in [
            "https://github.com/o/r.git",
            "https://user:secret@github.com/o/r",
            "git@github.com:o/r.git",
            "ssh://git@ssh.github.com:443/o/r.git",
            "git@github.com-work:o/r.git",
        ] {
            assert_eq!(of_url(url).as_deref(), Some("o/r"), "{url}");
        }
        for url in [
            "https://gitlab.com/o/r.git",
            "C:\\repos\\r",
            "git@github.com:r",
        ] {
            assert_eq!(of_url(url), None, "{url}");
        }
    }

    #[test]
    fn origin_wins_over_other_remotes() {
        let noted = "[remote \"origin\"] ; mine\n\turl = https://github.com/o/r\n";
        assert_eq!(of_config(noted).as_deref(), Some("o/r"));
        let config = "[remote \"fork\"]\n\turl = git@github.com:f/r.git\n\
                      [remote \"origin\"]\n\turl = https://github.com/o/r\n";
        assert_eq!(of_config(config).as_deref(), Some("o/r"));
        assert_eq!(of_config("[core]\n\turl = https://github.com/o/r"), None);
    }

    #[test]
    fn a_worktree_and_a_subfolder_find_their_repository() {
        let root = std::env::temp_dir().join(format!("shellrunner-repo-{}", bus::unique()));
        let main = root.join("main/.git");
        std::fs::create_dir_all(main.join("worktrees/side")).unwrap();
        std::fs::create_dir_all(root.join("main/src")).unwrap();
        std::fs::create_dir_all(root.join("side")).unwrap();
        std::fs::write(
            main.join("config"),
            "[remote \"origin\"]\n\turl = git@github.com:o/r.git\n",
        )
        .unwrap();
        std::fs::write(main.join("worktrees/side/commondir"), "../..\n").unwrap();
        std::fs::write(
            root.join("side/.git"),
            format!("gitdir: {}\n", main.join("worktrees/side").display()),
        )
        .unwrap();
        assert_eq!(look(&root.join("main/src")).as_deref(), Some("o/r"));
        assert_eq!(look(&root.join("side")).as_deref(), Some("o/r"));
        for (head, branch) in [
            (
                "ref: refs/heads/task/one\n",
                Some(Some("task/one".to_string())),
            ),
            ("4f2c\n", Some(None)),
            ("ref: refs/heads/.invalid\n", None),
        ] {
            std::fs::write(main.join("worktrees/side/HEAD"), head).unwrap();
            assert_eq!(checked_out(&root.join("side")), branch);
        }
        let _ = std::fs::remove_dir_all(root);
    }
}
