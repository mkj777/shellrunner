//! The Claude Code and Codex setup that paired computers keep alike.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::bus;
use crate::peers::Handle;

const CLAUDE_FOLDERS: [&str; 4] = ["agents", "commands", "skills", "output-styles"];
const MAX_FILE: u64 = 1024 * 1024;
const MAX_DEPTH: usize = 8;
/// The settings keys whose entries are synced, by the prefix they get.
const SETTINGS: [(&str, &str); 2] = [
    ("plugin", "enabledPlugins"),
    ("market", "extraKnownMarketplaces"),
];
pub const OS: &str = if cfg!(windows) { "Windows" } else { "macOS" };

/// One file or one entry of a settings file.
pub struct Item {
    pub hash: String,
    pub changed: f64,
    pub content: Vec<u8>,
}

pub type Items = BTreeMap<String, Item>;

#[derive(Serialize, Deserialize, Clone)]
pub struct Note {
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Report {
    pub skipped: Vec<Note>,
    pub conflicts: Vec<Note>,
    #[serde(skip)]
    held: Vec<String>,
}

impl Report {
    /// Notes a key or folder that is there but cannot be read.
    fn hold(&mut self, key: String, reason: &str) {
        self.held.push(key.clone());
        self.skipped.push(Note {
            key,
            reason: Some(reason.into()),
            saved: None,
        });
    }
}

/// Whether `key` is one of the held keys or below a held folder.
fn is_held(held: &[String], key: &str) -> bool {
    held.iter()
        .any(|h| key == h || (h.ends_with('/') && key.starts_with(h.as_str())))
}

/// Whether there is nothing at all at this path.
fn gone(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

fn hash(content: &[u8]) -> String {
    Sha256::digest(content)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    text.len().is_multiple_of(2).then_some(())?;
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

fn modified(path: &Path) -> f64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// JSON with sorted keys, so equal values have equal hashes.
fn canonical(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<&String, &Value> = map.iter().collect();
            let fields: Vec<String> = sorted
                .iter()
                .map(|(k, v)| format!("{}:{}", Value::from(k.as_str()), canonical(v)))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        Value::Array(list) => {
            format!(
                "[{}]",
                list.iter().map(canonical).collect::<Vec<_>>().join(",")
            )
        }
        other => other.to_string(),
    }
}

/// The system an entry is tied to, if its commands or paths only work there.
pub fn tied_to(value: &Value) -> Option<&'static str> {
    match value {
        Value::Object(map) => map.values().find_map(tied_to),
        Value::Array(list) => list.iter().find_map(tied_to),
        Value::String(s) => {
            let lower = s.to_ascii_lowercase();
            let drive = s.len() > 2
                && s.as_bytes()[0].is_ascii_alphabetic()
                && (s[1..].starts_with(":\\") || s[1..].starts_with(":/"));
            let windows = drive
                || s.contains('\\')
                || [".exe", ".cmd", ".bat", ".ps1"]
                    .iter()
                    .any(|e| lower.ends_with(e))
                || ["cmd", "powershell", "pwsh"].contains(&lower.as_str());
            let mac = ["/Users/", "/Applications/", "/opt/", "/usr/", "/bin/"]
                .iter()
                .any(|p| s.starts_with(p));
            if windows {
                Some("Windows")
            } else {
                mac.then_some("macOS")
            }
        }
        _ => None,
    }
}

fn tied(key: &str, content: &[u8]) -> Option<&'static str> {
    (key.starts_with("mcp/") || key.starts_with("market/"))
        .then(|| serde_json::from_slice::<Value>(content).ok())
        .flatten()
        .and_then(|v| tied_to(&v))
}

fn plain(part: &str) -> bool {
    !part.is_empty()
        && !part.starts_with('.')
        && part != "node_modules"
        && !part.contains(['\\', ':', '/'])
}

/// Whether a key, which another computer may have sent, names something synced.
pub fn safe(key: &str) -> bool {
    let Some((area, rest)) = key.split_once('/') else {
        return false;
    };
    let parts: Vec<&str> = rest.split('/').collect();
    match area {
        "mcp" => !rest.is_empty() && rest != "shellrunner",
        "market" => !rest.is_empty(),
        "plugin" => !rest.is_empty() && !rest.ends_with("@synced"),
        "claude" | "codex" if parts.iter().all(|p| plain(p)) => match (area, parts.as_slice()) {
            ("claude", ["CLAUDE.md"]) | ("codex", ["AGENTS.md"]) => true,
            ("claude", [folder, _, ..]) => {
                CLAUDE_FOLDERS.contains(folder) && !(*folder == "skills" && parts[1] == "synced")
            }
            ("codex", ["skills", _, ..]) => true,
            _ => false,
        },
        _ => false,
    }
}

/// What to do with a key, from both sides and what both last had.
#[derive(Debug, PartialEq)]
pub enum Step {
    Same,
    Keep,
    Take,
    /// Both changed it and theirs is newer.
    TakeOver,
    /// Both changed it and mine is newer.
    KeepOver,
}

pub fn decide(mine: Option<(&str, f64)>, theirs: Option<(&str, f64)>, base: Option<&str>) -> Step {
    let (l, r) = (mine.map(|m| m.0), theirs.map(|t| t.0));
    if l == r {
        Step::Same
    } else if r == base {
        Step::Keep
    } else if l == base {
        Step::Take
    } else {
        match (mine, theirs) {
            (_, None) => Step::Keep,
            (None, _) => Step::Take,
            (Some(m), Some(t)) if (t.1, t.0) > (m.1, m.0) => Step::TakeOver,
            _ => Step::KeepOver,
        }
    }
}

fn walk(dir: &Path, key: &str, depth: usize, out: &mut Items, report: &mut Report) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) if gone(dir) => return,
        Err(_) => return report.hold(format!("{key}/"), "cannot be read"),
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let key = format!("{key}/{name}");
        let path = entry.path();
        if !plain(&name) || key == "claude/skills/synced" {
            continue;
        }
        let Ok(meta) = std::fs::metadata(&path) else {
            report.held.push(format!("{key}/"));
            report.hold(key, "cannot be read");
            continue;
        };
        if meta.is_dir() {
            if depth < MAX_DEPTH {
                walk(&path, &key, depth + 1, out, report);
            }
        } else if safe(&key) {
            file(&path, key, meta.len(), out, report);
        }
    }
}

fn file(path: &Path, key: String, size: u64, out: &mut Items, report: &mut Report) {
    if size > MAX_FILE {
        return report.hold(key, "larger than 1 MB");
    }
    match std::fs::read(path) {
        Ok(content) => {
            let item = Item {
                hash: hash(&content),
                changed: modified(path),
                content,
            };
            out.insert(key, item);
        }
        Err(_) => report.hold(key, "cannot be read"),
    }
}

/// The object in a settings file; `None` if the file is there but cannot be read.
fn object(path: &Path) -> Option<Map<String, Value>> {
    match std::fs::read_to_string(path) {
        Ok(t) => serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}'))
            .ok()
            .and_then(|v| v.as_object().cloned()),
        Err(_) => gone(path).then(Map::new),
    }
}

/// Adds the entries of one settings field; false if the file cannot be read.
fn entries(file: &Path, field: &str, prefix: &str, out: &mut Items) -> bool {
    let changed = modified(file);
    let Some(mut settings) = object(file) else {
        return false;
    };
    let Some(Value::Object(map)) = settings.remove(field) else {
        return true;
    };
    for (name, value) in map {
        let key = format!("{prefix}/{name}");
        if !safe(&key) {
            continue;
        }
        let content = canonical(&value).into_bytes();
        let item = Item {
            hash: hash(&content),
            changed,
            content,
        };
        out.insert(key, item);
    }
    true
}

/// Everything of the default accounts that is synced.
pub fn scan(home: &Path) -> (Items, Report) {
    let (mut out, mut report) = (Items::new(), Report::default());
    let claude = home.join(".claude");
    let codex = home.join(".codex");
    for (path, key) in [
        (claude.join("CLAUDE.md"), "claude/CLAUDE.md"),
        (codex.join("AGENTS.md"), "codex/AGENTS.md"),
    ] {
        match std::fs::metadata(&path) {
            Ok(meta) => file(&path, key.into(), meta.len(), &mut out, &mut report),
            Err(_) if gone(&path) => {}
            Err(_) => report.hold(key.into(), "cannot be read"),
        }
    }
    for folder in CLAUDE_FOLDERS {
        let key = format!("claude/{folder}");
        walk(&claude.join(folder), &key, 0, &mut out, &mut report);
    }
    walk(
        &codex.join("skills"),
        "codex/skills",
        0,
        &mut out,
        &mut report,
    );
    if !entries(&home.join(".claude.json"), "mcpServers", "mcp", &mut out) {
        report.hold("mcp/".into(), ".claude.json cannot be read");
    }
    for (prefix, field) in SETTINGS {
        if !entries(&claude.join("settings.json"), field, prefix, &mut out) {
            report.hold(format!("{prefix}/"), "settings.json cannot be read");
        }
    }
    (out, report)
}

fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// Whether `path` or a folder between it and `root` is a link.
fn through_link(root: &Path, path: &Path) -> bool {
    path.ancestors().take_while(|p| *p != root).any(is_link)
}

/// Saves a copy, once per content.
fn keep(dir: &Path, key: &str, content: &[u8]) -> Result<PathBuf, String> {
    let name: String = key
        .chars()
        .map(|c| if "<>:\"\\|?*@".contains(c) { '_' } else { c })
        .collect();
    let path = dir.join(&hash(content)[..12]).join(name);
    let parent = path.parent().ok_or("No folder")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    std::fs::write(&path, content).map_err(|e| e.to_string())?;
    Ok(path)
}

/// The Claude account folders besides the default one.
fn other_accounts(home: &Path) -> Vec<PathBuf> {
    crate::accounts::scan(home)
        .into_iter()
        .filter(|(name, _)| name != ".claude")
        .map(|(_, dir)| dir)
        .collect()
}

/// Whether a file entry is a link here and so is not written.
fn linked(home: &Path, key: &str) -> bool {
    match key.split_once('/') {
        Some((area @ ("claude" | "codex"), rest)) => {
            let root = home.join(format!(".{area}"));
            through_link(&root, &root.join(rest))
        }
        _ => false,
    }
}

/// Writes or removes a file below `root`, never through a link.
fn put_file(root: &Path, relative: &str, content: Option<&[u8]>) -> Result<(), String> {
    let path = root.join(relative);
    if through_link(root, &path) {
        return Err("it is a link here".into());
    }
    match content {
        Some(content) => {
            let parent = path.parent().ok_or("No folder")?;
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            std::fs::write(&path, content).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            if content.starts_with(b"#!") {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
            }
            Ok(())
        }
        None => {
            std::fs::remove_file(&path).map_err(|e| e.to_string())?;
            for dir in path.ancestors().skip(1) {
                if dir == root || dir.parent() == Some(root) || std::fs::remove_dir(dir).is_err() {
                    break;
                }
            }
            Ok(())
        }
    }
}

fn put_entry(file: &Path, field: &str, name: &str, content: Option<&[u8]>) -> Result<(), String> {
    let value = content
        .map(|c| serde_json::from_slice::<Value>(c).map_err(|e| e.to_string()))
        .transpose()?;
    crate::install::update_obj(file, value.is_some(), |config| {
        let Some(config) = config.as_object_mut() else {
            return false;
        };
        let map = config.entry(field).or_insert_with(|| json!({}));
        let Some(map) = map.as_object_mut() else {
            return false;
        };
        match &value {
            Some(v) if map.get(name) != Some(v) => {
                map.insert(name.into(), v.clone());
                true
            }
            Some(_) => false,
            None => map.remove(name).is_some(),
        }
    })
    .map(|_| ())
}

/// Applies a change to the default account and to every other account that
/// still has what the default one had.
fn apply(home: &Path, key: &str, old: Option<&[u8]>, new: Option<&[u8]>) -> Result<(), String> {
    let (area, rest) = key.split_once('/').ok_or("Unknown entry")?;
    let claude = home.join(".claude");
    match area {
        "codex" => put_file(&home.join(".codex"), rest, new),
        "claude" => {
            put_file(&claude, rest, new)?;
            for dir in other_accounts(home) {
                if std::fs::read(dir.join(rest)).ok().as_deref() == old {
                    let _ = put_file(&dir, rest, new);
                }
            }
            Ok(())
        }
        "mcp" => {
            put_entry(&home.join(".claude.json"), "mcpServers", rest, new)?;
            for dir in other_accounts(home).into_iter().chain([claude]) {
                let file = dir.join(".claude.json");
                if file.is_file() {
                    let mut there = Items::new();
                    entries(&file, "mcpServers", "mcp", &mut there);
                    if there.get(key).map(|i| i.content.as_slice()) == old {
                        let _ = put_entry(&file, "mcpServers", rest, new);
                    }
                }
            }
            Ok(())
        }
        _ => {
            let (prefix, field) = SETTINGS
                .iter()
                .find(|(p, _)| *p == area)
                .ok_or("Unknown entry")?;
            put_entry(&claude.join("settings.json"), field, rest, new)?;
            for dir in other_accounts(home) {
                let file = dir.join("settings.json");
                let mut there = Items::new();
                entries(&file, field, prefix, &mut there);
                if there.get(key).map(|i| i.content.as_slice()) == old {
                    let _ = put_entry(&file, field, rest, new);
                }
            }
            Ok(())
        }
    }
}

struct Theirs {
    hash: String,
    changed: f64,
    tied: Option<String>,
}

/// Brings what another computer changed over to this one. Only writes here.
pub async fn pull(peer: &str, link: Handle) -> Result<Report, String> {
    let home = crate::paths::home().ok_or("No home folder")?;
    let state = crate::paths::state_dir();
    let manifest = state.join("sync").join(format!("{peer}.json"));
    let lost = || "The computer is not reachable".to_string();

    let listed = link
        .request("sync.list", json!({}))
        .await
        .map_err(|_| lost())??;
    let their_os = listed["os"].as_str().unwrap_or("").to_string();
    let theirs: BTreeMap<String, Theirs> = listed["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let key = i["key"].as_str().filter(|k| safe(k))?.to_string();
            let item = Theirs {
                hash: i["hash"].as_str()?.to_string(),
                changed: i["changed"].as_f64().unwrap_or(0.0),
                tied: i["tied"].as_str().map(str::to_owned),
            };
            Some((key, item))
        })
        .collect();
    let their_held: Vec<String> = listed["held"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|k| k.as_str().map(str::to_owned))
        .collect();

    let (mut mine, mut report) = scan(&home);
    stamp(&mut mine, &report.held);
    let mut base: BTreeMap<String, String> = bus::read_json(&manifest).unwrap_or_default();
    let mut keys: Vec<&String> = theirs
        .keys()
        .chain(mine.keys())
        .chain(base.keys())
        .collect();
    keys.sort();
    keys.dedup();
    let keys: Vec<String> = keys.into_iter().cloned().collect();

    for key in keys {
        if is_held(&report.held, &key) || is_held(&their_held, &key) {
            continue;
        }
        let l = mine.get(&key);
        let r = theirs.get(&key);
        if let Some(system) = r.and_then(|r| r.tied.as_deref()).filter(|s| *s != OS) {
            report.skipped.push(Note {
                key,
                reason: Some(format!("only works on {system}")),
                saved: None,
            });
            continue;
        }
        if l.and_then(|l| tied(&key, &l.content))
            .is_some_and(|system| system != their_os)
        {
            continue;
        }
        let step = decide(
            l.map(|i| (i.hash.as_str(), i.changed)),
            r.map(|i| (i.hash.as_str(), i.changed)),
            base.get(&key).map(String::as_str),
        );
        if matches!(step, Step::Take | Step::TakeOver) && linked(&home, &key) {
            report.skipped.push(Note {
                key,
                reason: Some("it is a link here".into()),
                saved: None,
            });
            continue;
        }
        let content = match step {
            Step::Take | Step::TakeOver | Step::KeepOver if r.is_some() => {
                let got = link
                    .request("sync.get", json!({"key": key}))
                    .await
                    .map_err(|_| lost())??;
                Some(
                    got["data"]
                        .as_str()
                        .and_then(from_hex)
                        .ok_or("The computer sent nothing readable")?,
                )
            }
            _ => None,
        };
        let theirs_hash = r.map(|r| r.hash.clone());
        match step {
            Step::Keep => continue,
            Step::Same => {}
            Step::KeepOver => {
                if let Some(content) = &content {
                    let saved = keep(&state.join("sync-conflicts"), &key, content)?;
                    report.conflicts.push(Note {
                        key: key.clone(),
                        reason: None,
                        saved: Some(saved.to_string_lossy().into_owned()),
                    });
                }
            }
            Step::Take | Step::TakeOver => {
                let old = l.map(|l| l.content.as_slice());
                let saved = match old {
                    Some(old) => {
                        let folder = if step == Step::TakeOver {
                            "sync-conflicts"
                        } else {
                            "sync-backup"
                        };
                        Some(keep(&state.join(folder), &key, old)?)
                    }
                    None => None,
                };
                if let Err(reason) = apply(&home, &key, old, content.as_deref()) {
                    report.skipped.push(Note {
                        key,
                        reason: Some(reason),
                        saved: None,
                    });
                    continue;
                }
                if step == Step::TakeOver {
                    report.conflicts.push(Note {
                        key: key.clone(),
                        reason: None,
                        saved: saved.map(|p| p.to_string_lossy().into_owned()),
                    });
                }
            }
        }
        match theirs_hash {
            Some(hash) => base.insert(key, hash),
            None => base.remove(&key),
        };
    }
    std::fs::create_dir_all(state.join("sync")).map_err(|e| e.to_string())?;
    bus::write_json(&manifest, &base).map_err(|e| e.to_string())?;
    Ok(report)
}

/// Reads only what one key names.
fn one(home: &Path, key: &str) -> Items {
    let mut out = Items::new();
    if !safe(key) {
        return out;
    }
    let Some((area, rest)) = key.split_once('/') else {
        return out;
    };
    match area {
        "claude" | "codex" => {
            let path = home.join(format!(".{area}")).join(rest);
            if let Ok(meta) = std::fs::metadata(&path) {
                file(
                    &path,
                    key.into(),
                    meta.len(),
                    &mut out,
                    &mut Report::default(),
                );
            }
        }
        "mcp" => {
            entries(&home.join(".claude.json"), "mcpServers", area, &mut out);
        }
        _ => {
            for (prefix, field) in SETTINGS.iter().filter(|(p, _)| *p == area) {
                let settings = home.join(".claude").join("settings.json");
                entries(&settings, field, prefix, &mut out);
            }
        }
    }
    out
}

/// Gives each settings entry the time its value was first seen, because the
/// time of the whole file says nothing about one entry.
fn stamp(items: &mut Items, held: &[String]) {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock();
    let file = crate::paths::state_dir().join("sync").join("stamps.json");
    let mut stamps: BTreeMap<String, (String, f64)> = bus::read_json(&file).unwrap_or_default();
    let before = stamps.len();
    let mut changed = false;
    for (key, item) in items.iter_mut() {
        if key.starts_with("claude/") || key.starts_with("codex/") {
            continue;
        }
        match stamps.get(key) {
            Some((hash, at)) if *hash == item.hash => item.changed = *at,
            _ => {
                stamps.insert(key.clone(), (item.hash.clone(), item.changed));
                changed = true;
            }
        }
    }
    stamps.retain(|key, _| items.contains_key(key) || is_held(held, key));
    if (changed || stamps.len() != before)
        && file
            .parent()
            .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
    {
        let _ = bus::write_json(&file, &stamps);
    }
}

/// What this computer offers to a paired one.
pub fn offer() -> Value {
    let Some(home) = crate::paths::home() else {
        return json!({"os": OS, "items": []});
    };
    let (mut mine, report) = scan(&home);
    stamp(&mut mine, &report.held);
    let items: Vec<Value> = mine
        .iter()
        .map(|(key, i)| {
            json!({"key": key, "hash": i.hash, "changed": i.changed,
                "tied": tied(key, &i.content)})
        })
        .collect();
    json!({"os": OS, "items": items, "held": report.held})
}

/// The content of one offered entry.
pub fn fetch(key: &str) -> Result<Value, String> {
    let home = crate::paths::home().ok_or("No home folder")?;
    let items = one(&home, key);
    let item = items.get(key).ok_or("There is no such entry")?;
    Ok(json!({"data": to_hex(&item.content)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_places_are_synced() {
        for key in [
            "claude/CLAUDE.md",
            "claude/agents/a.md",
            "claude/skills/tdd/ref/x.txt",
            "codex/AGENTS.md",
            "codex/skills/draw/SKILL.md",
            "mcp/docs",
            "plugin/review@team",
        ] {
            assert!(safe(key), "{key}");
        }
        for key in [
            "claude/.credentials.json",
            "claude/settings.json",
            "claude/history.jsonl",
            "claude/agents/../../x",
            "claude/agents/..\\x",
            "claude/agents/C:x",
            "claude//etc/passwd",
            "claude/skills/synced/a",
            "codex/auth.json",
            "codex/config.toml",
            "mcp/shellrunner",
            "plugin/docs@synced",
            "home/x",
        ] {
            assert!(!safe(key), "{key}");
        }
    }

    #[test]
    fn commands_and_paths_tie_an_entry_to_a_system() {
        for windows in [
            json!({"command": "C:\\tools\\x.exe"}),
            json!({"command": "cmd", "args": ["/c", "npx", "x"]}),
            json!({"source": {"path": "D:/market"}}),
            json!({"command": "node", "args": ["run.ps1"]}),
        ] {
            assert_eq!(tied_to(&windows), Some("Windows"), "{windows}");
        }
        for mac in [
            json!({"command": "/Users/me/bin/x"}),
            json!({"command": "/opt/homebrew/bin/node"}),
        ] {
            assert_eq!(tied_to(&mac), Some("macOS"), "{mac}");
        }
        for both in [
            json!({"command": "npx", "args": ["-y", "pkg"]}),
            json!({"type": "http", "url": "https://example.com/mcp"}),
            json!({"source": {"source": "github", "repo": "me/team"}}),
        ] {
            assert_eq!(tied_to(&both), None, "{both}");
        }
    }

    #[test]
    fn changes_travel_and_conflicts_end_the_same_on_both_sides() {
        let old = Some("1");
        assert_eq!(decide(Some(("1", 1.0)), Some(("2", 2.0)), old), Step::Take);
        assert_eq!(decide(Some(("2", 2.0)), Some(("1", 1.0)), old), Step::Keep);
        assert_eq!(decide(None, Some(("1", 1.0)), old), Step::Keep);
        assert_eq!(decide(Some(("1", 1.0)), None, old), Step::Take);
        assert_eq!(decide(None, Some(("2", 2.0)), old), Step::Take);
        assert_eq!(decide(Some(("2", 2.0)), None, old), Step::Keep);
        assert_eq!(
            decide(Some(("2", 2.0)), Some(("3", 3.0)), old),
            Step::TakeOver
        );
        assert_eq!(
            decide(Some(("3", 3.0)), Some(("2", 2.0)), old),
            Step::KeepOver
        );
        assert_eq!(
            decide(Some(("2", 2.0)), Some(("3", 2.0)), None),
            Step::TakeOver
        );
        assert_eq!(
            decide(Some(("3", 2.0)), Some(("2", 2.0)), None),
            Step::KeepOver
        );
    }
}
