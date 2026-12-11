//! The GitHub repository a folder belongs to.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const KEPT: Duration = Duration::from_secs(10);

/// `owner/repo` of the folder's repository, if it is on GitHub.
pub fn github(cwd: &str) -> Option<String> {
    type Seen = HashMap<String, (Option<String>, Instant)>;
    static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(Mutex::default);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((found, at)) = seen.get(cwd) {
        if at.elapsed() < KEPT {
            return found.clone();
        }
    }
    let found = look(Path::new(cwd));
    seen.insert(cwd.to_owned(), (found.clone(), Instant::now()));
    found
}

fn look(cwd: &Path) -> Option<String> {
    if cwd.as_os_str().is_empty() {
        return None;
    }
    let config = cwd.ancestors().find_map(git_dir)?.join("config");
    of_config(&std::fs::read_to_string(config).ok()?)
}

/// The folder holding the config of the repository at `dir`, also for worktrees.
fn git_dir(dir: &Path) -> Option<PathBuf> {
    let dot = dir.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    let link = std::fs::read_to_string(dot).ok()?;
    let own = dir.join(link.strip_prefix("gitdir:")?.trim());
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
                .and_then(|r| r.strip_suffix("\"]"));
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

fn of_url(url: &str) -> Option<String> {
    let (host, path) = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?,
        None => url.split_once(':')?,
    };
    let host = host.rsplit('@').next()?.split(':').next()?;
    if !["github.com", "ssh.github.com"].contains(&host.to_ascii_lowercase().as_str()) {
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
        let _ = std::fs::remove_dir_all(root);
    }
}
