//! The folders and projects terminals have worked in.

use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

const KEPT: usize = 50;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    /// The root of the project, or the folder itself.
    pub path: String,
    pub name: String,
    /// `github`, `git` or `folder`.
    pub kind: String,
    /// `owner/repo` of a GitHub project.
    pub repo: Option<String>,
    pub last_used: f64,
}

/// What a folder a terminal works in belongs to; a worktree counts as its repository, or as itself
/// if that has no main checkout. None for a worktree its repository does not know. Reads the disk.
pub fn look(cwd: &str, home: &str, now: f64) -> Option<Entry> {
    let found = match crate::repo::project(Path::new(cwd)) {
        Some((root, repo)) if crate::repo::is_worktree(&root) => {
            let main = crate::repo::main_checkout(&root);
            Some((
                main.or_else(|| crate::repo::known_worktree(&root).then_some(root))?,
                repo,
            ))
        }
        found => found,
    };
    let (path, kind, repo) = match found.filter(|(root, _)| root.as_path() != Path::new(home)) {
        Some((root, repo)) => {
            let kind = if repo.is_some() { "github" } else { "git" };
            (plain(&root), kind, repo)
        }
        None => (cwd.to_string(), "folder", None),
    };
    Some(Entry {
        name: crate::model::folder_name(&path, home),
        path,
        kind: kind.into(),
        repo,
        last_used: now,
    })
}

/// The path without `..` and with the separators of this system, as git writes others.
fn plain(path: &Path) -> String {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                plain.pop();
            }
            part => plain.push(part),
        }
    }
    plain.to_string_lossy().into_owned()
}

/// Whether both entries are the same place to the user: one folder, or one repository of GitHub.
fn same(a: &Entry, b: &Entry) -> bool {
    let folder = |e: &Entry| match cfg!(windows) {
        true => e.path.replace('/', "\\").to_lowercase(),
        false => e.path.clone(),
    };
    let repo = |e: &Entry| e.repo.as_deref().map(str::to_lowercase);
    folder(a) == folder(b) || a.repo.is_some() && repo(a) == repo(b)
}

/// The repositories that stand right in a folder, by name. Reads the disk.
pub fn repositories_in(folder: &str, home: &str) -> Vec<Entry> {
    const MOST: usize = 200;
    if folder.trim().is_empty() {
        return Vec::new();
    }
    let inside = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let dirs = inside.map(|e| e.path()).filter(|p| p.join(".git").is_dir());
    let mut found: Vec<Entry> = dirs
        .take(MOST)
        .filter_map(|p| look(&p.to_string_lossy(), home, 0.0))
        .collect();
    found.sort_by_key(|e| e.name.to_lowercase());
    found
}

/// Puts the entry first.
pub fn record(list: &mut Vec<Entry>, entry: Entry) {
    list.retain(|e| !same(e, &entry));
    list.insert(0, entry);
    list.truncate(KEPT);
}

/// A list as it would be noted now, newest first: without worktrees, gone folders and doubles.
/// Network folders are not asked. Reads the disk.
pub fn tidy(list: &[Entry], home: &str) -> Vec<Entry> {
    let mut kept: Vec<Entry> = Vec::new();
    for old in list {
        let now = if network(&old.path) || away(&old.path) {
            Some(old.clone())
        } else if Path::new(&old.path).is_dir() {
            look(&old.path, home, old.last_used)
        } else {
            left_by(old, home)
        };
        if let Some(entry) = now.filter(|e| !kept.iter().any(|k| same(k, e))) {
            kept.push(entry);
        }
    }
    kept
}

/// The repository a folder that is gone was a worktree of: the one `<name>.worktrees` stands
/// beside, or one around it with the same repository of GitHub.
fn left_by(gone: &Entry, home: &str) -> Option<Entry> {
    let beside = Path::new(&gone.path).ancestors().find_map(|dir| {
        let name = dir.file_name()?.to_str()?.strip_suffix(".worktrees")?;
        Some(dir.with_file_name(name))
    });
    let around = gone
        .repo
        .as_ref()
        .and_then(|_| Some(crate::repo::project(Path::new(&gone.path))?.0));
    let found = look(&plain(&beside.or(around)?), home, gone.last_used)?;
    (found.kind != "folder" && found.repo == gone.repo).then_some(found)
}

fn network(path: &str) -> bool {
    path.starts_with(r"\\")
}

/// Whether the drive or volume of `path` is not there, so nothing is known about the folder.
fn away(path: &str) -> bool {
    let path = Path::new(path);
    let depth = match path.components().next() {
        Some(Component::Prefix(_)) => 2,
        _ if path.starts_with("/Volumes") => 3,
        _ => return false,
    };
    !path.components().take(depth).collect::<PathBuf>().is_dir()
}

/// The entries whose folder is still there; network folders are not asked.
pub fn existing(list: &[Entry]) -> Vec<Entry> {
    list.iter()
        .filter(|e| network(&e.path) || Path::new(&e.path).is_dir())
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "protocol.file.allow=always", "-C"])
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {said}");
    }

    fn repository(dir: PathBuf, origin: Option<&str>) -> PathBuf {
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        git(&dir, &["commit", "-q", "--allow-empty", "-m", "first"]);
        if let Some(origin) = origin {
            git(&dir, &["remote", "add", "origin", origin]);
        }
        dir
    }

    fn worktree(repo: &Path, at: &Path) -> String {
        git(
            repo,
            &["worktree", "add", "-q", "--detach", at.to_str().unwrap()],
        );
        at.to_string_lossy().into_owned()
    }

    fn root() -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("shellrunner-recent-{}", crate::bus::unique()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::canonicalize(&root)
            .map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\")))
            .unwrap()
    }

    fn noted(list: &mut Vec<Entry>, folder: &str, at: f64) {
        if let Some(entry) = look(folder, "nowhere", at) {
            record(list, entry);
        }
    }

    fn paths(list: &[Entry]) -> Vec<&str> {
        list.iter().map(|e| e.path.as_str()).collect()
    }

    #[test]
    fn a_repository_with_many_worktrees_anywhere_is_listed_once_with_its_own_folder() {
        let root = root();
        let app = repository(root.join("app"), Some("https://github.com/o/app.git"));
        let plain_git = repository(root.join("notes"), None);
        let mut list = Vec::new();
        noted(&mut list, plain_git.to_str().unwrap(), 1.0);
        let places = [
            root.join("app.worktrees"),
            root.clone(),
            app.join(".claude/worktrees"),
            root.join("far/away"),
        ];
        for n in 0..30 {
            let at = places[n % places.len()].join(format!("w{n}"));
            noted(&mut list, &worktree(&app, &at), 2.0 + n as f64);
        }
        assert_eq!(paths(&list), [plain(&app), plain(&plain_git)]);
        assert_eq!((list[0].name.as_str(), list[0].last_used), ("app", 31.0));
        assert_eq!(list[0].repo.as_deref(), Some("o/app"));
        let inside = worktree(&plain_git, &root.join("elsewhere"));
        noted(&mut list, &inside, 40.0);
        assert_eq!(paths(&list), [plain(&plain_git), plain(&app)]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_second_clone_takes_the_place_of_the_first_and_a_submodule_stays() {
        let root = root();
        let first = repository(root.join("first"), Some("https://github.com/o/app.git"));
        let second = repository(root.join("second"), Some("git@github.com:O/App.git"));
        let mut list = Vec::new();
        noted(&mut list, first.to_str().unwrap(), 1.0);
        noted(&mut list, second.to_str().unwrap(), 2.0);
        assert_eq!(paths(&list), [plain(&second)]);
        git(
            &first,
            &["submodule", "add", "-q", second.to_str().unwrap(), "part"],
        );
        noted(&mut list, first.join("part").to_str().unwrap(), 3.0);
        assert_eq!(list[0].path, plain(&first.join("part")));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_worktree_of_a_repository_without_a_main_checkout_stands_for_itself() {
        let root = root();
        let app = repository(root.join("app"), None);
        let bare = root.join("app.git");
        git(&root, &["clone", "-q", "--bare", "app", "app.git"]);
        let side = root.join("side");
        let mut list = Vec::new();
        noted(&mut list, &worktree(&bare, &side), 1.0);
        assert_eq!(paths(&list), [plain(&side)]);
        assert_eq!(paths(&tidy(&list, "nowhere")), [plain(&side)]);
        let pruned = root.join("pruned");
        worktree(&app, &pruned);
        std::fs::remove_dir_all(app.join(".git/worktrees/pruned")).unwrap();
        assert!(look(pruned.to_str().unwrap(), "nowhere", 2.0).is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_folder_on_a_drive_that_is_not_there_stays_noted() {
        let path = if cfg!(windows) {
            let drive = ('D'..='Z').find(|d| !Path::new(&format!(r"{d}:\")).is_dir());
            format!(r"{}:\app", drive.unwrap())
        } else {
            "/Volumes/shellrunner-no-such-volume/app".into()
        };
        let old = [Entry {
            path: path.clone(),
            kind: "git".into(),
            ..Entry::default()
        }];
        assert_eq!(paths(&tidy(&old, "nowhere")), [path.as_str()]);
        assert!(existing(&old).is_empty());
    }

    #[test]
    fn an_older_list_loses_its_worktrees_also_those_that_are_gone() {
        let root = root();
        let app = repository(root.join("app"), Some("https://github.com/o/app.git"));
        let tool = repository(root.join("tool"), None);
        let entry = |path: &Path, repo: Option<&str>, at: f64| Entry {
            path: path.to_string_lossy().into_owned(),
            name: "old".into(),
            kind: if repo.is_some() { "github" } else { "git" }.into(),
            repo: repo.map(str::to_owned),
            last_used: at,
        };
        let there = root.join("side");
        worktree(&tool, &there);
        let pruned = root.join("pruned");
        worktree(&app, &pruned);
        std::fs::remove_dir_all(app.join(".git/worktrees/pruned")).unwrap();
        let old = [
            entry(&root.join("app.worktrees/gone"), Some("o/app"), 9.0),
            entry(&pruned, Some("o/app"), 8.0),
            entry(&app.join(".claude/worktrees/gone"), Some("o/app"), 7.0),
            entry(&there, None, 6.0),
            entry(&root.join("tool.worktrees/gone"), None, 5.0),
            entry(&root.join("vanished"), None, 4.0),
            entry(Path::new(r"\\server\share"), None, 3.0),
        ];
        let tidied = tidy(&old, "nowhere");
        assert_eq!(
            paths(&tidied),
            [plain(&app), plain(&tool), r"\\server\share".into()]
        );
        assert_eq!((tidied[0].last_used, tidied[1].last_used), (9.0, 6.0));
        let _ = std::fs::remove_dir_all(root);
    }
}
