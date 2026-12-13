//! The folders and projects terminals have worked in.

use serde::{Deserialize, Serialize};
use std::path::Path;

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

/// What a folder a terminal works in belongs to. Reads the disk.
pub fn look(cwd: &str, home: &str, now: f64) -> Entry {
    let found =
        crate::repo::project(Path::new(cwd)).filter(|(root, _)| root.as_path() != Path::new(home));
    let (path, kind, repo) = match found {
        Some((root, repo)) => {
            let kind = if repo.is_some() { "github" } else { "git" };
            (root.to_string_lossy().into_owned(), kind, repo)
        }
        None => (cwd.to_string(), "folder", None),
    };
    Entry {
        name: crate::model::folder_name(&path, home),
        path,
        kind: kind.into(),
        repo,
        last_used: now,
    }
}

/// Puts the entry first.
pub fn record(list: &mut Vec<Entry>, entry: Entry) {
    list.retain(|e| e.path != entry.path);
    list.insert(0, entry);
    list.truncate(KEPT);
}

/// The entries whose folder is still there; network folders are not asked.
pub fn existing(list: &[Entry]) -> Vec<Entry> {
    list.iter()
        .filter(|e| e.path.starts_with(r"\\") || Path::new(&e.path).is_dir())
        .cloned()
        .collect()
}
