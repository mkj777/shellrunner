//! The Claude Code and Codex setup that paired computers keep alike.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::bus;
use crate::codex_config;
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
    /// Why the other computer stopped answering halfway.
    #[serde(skip)]
    pub lost: Option<String>,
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

pub fn hash(content: &[u8]) -> String {
    Sha256::digest(content)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A text without its byte order mark and with Unix line ends; none for binary.
pub fn plain_text(content: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(content)
        .ok()
        .filter(|t| !t.contains('\0'))?;
    Some(text.trim_start_matches('\u{feff}').replace("\r\n", "\n"))
}

/// The hash two copies of an entry are compared by.
fn content_hash(content: &[u8]) -> String {
    match plain_text(content) {
        Some(text) => hash(text.as_bytes()),
        None => hash(content),
    }
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(text: &str) -> Option<Vec<u8>> {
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

/// JSON with sorted keys.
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
    ["mcp/", "market/", "codex-mcp/", "codex-market/"]
        .iter()
        .any(|p| key.starts_with(p))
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

/// Whether a plugin comes with the Claude account and cannot be installed.
fn from_account(plugin: &str) -> bool {
    plugin.ends_with("@synced") || plugin.ends_with("@inline")
}

/// Whether a key names something synced.
pub fn safe(key: &str) -> bool {
    let Some((area, rest)) = key.split_once('/') else {
        return false;
    };
    let parts: Vec<&str> = rest.split('/').collect();
    match area {
        "mcp" => !rest.is_empty() && rest != "shellrunner",
        "market" | "codex-plugin" | "codex-market" => !rest.is_empty(),
        "codex-mcp" => !rest.is_empty() && rest != "shellrunner",
        "plugin" => !rest.is_empty() && !from_account(rest),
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
                hash: content_hash(&content),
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

/// Adds what is synced of Codex's config; false if the file cannot be read.
fn codex_entries(file: &Path, out: &mut Items) -> bool {
    let changed = modified(file);
    let Some(found) = codex_config::entries(file) else {
        return false;
    };
    for entry in found.into_iter().filter(|e| e.stays.is_none()) {
        let key = format!("{}/{}", entry.prefix, entry.name);
        if safe(&key) {
            let content = canonical(&entry.value).into_bytes();
            let item = Item {
                hash: hash(&content),
                changed,
                content,
            };
            out.insert(key, item);
        }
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
    if !codex_entries(&codex.join("config.toml"), &mut out) {
        for (prefix, _) in codex_config::TABLES {
            report.hold(format!("{prefix}/"), "config.toml cannot be read");
        }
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

/// Whether Windows takes this file name for a device.
fn reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let numbered = |p: &str| {
        stem.strip_prefix(p)
            .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
    };
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
}

/// Saves a copy, once per content.
fn keep(dir: &Path, key: &str, content: &[u8]) -> Result<PathBuf, String> {
    let mut path = dir.join(&hash(content)[..12]);
    for part in key.split('/') {
        if part.trim_matches(['.', ' ']).is_empty() {
            path.push("_");
        } else {
            let part = part.replace(['<', '>', ':', '"', '\\', '|', '?', '*', '@'], "_");
            let device = if reserved(&part) { "_" } else { "" };
            path.push(format!("{device}{part}"));
        }
    }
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

/// Sets one entry of a Codex config, keeping a copy of the whole file.
fn put_codex(file: &Path, area: &str, name: &str, content: Option<&[u8]>) -> Result<(), String> {
    let (_, table) = codex_config::TABLES
        .iter()
        .find(|(p, _)| *p == area)
        .ok_or("Unknown entry")?;
    let found = codex_config::entries(file).ok_or("config.toml cannot be read")?;
    let theirs_only = |e: &codex_config::Entry| e.prefix == area && e.name == name;
    if found.iter().any(|e| theirs_only(e) && e.stays.is_some()) {
        return Err("set up by the Codex app here".into());
    }
    let value = content
        .map(|c| serde_json::from_slice::<Value>(c).map_err(|e| e.to_string()))
        .transpose()?;
    let file = if is_link(file) {
        std::fs::canonicalize(file).map_err(|e| e.to_string())?
    } else {
        file.to_path_buf()
    };
    for _ in 0..5 {
        let before = modified(&file);
        let old = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(_) if gone(&file) => String::new(),
            Err(e) => return Err(e.to_string()),
        };
        let new = codex_config::with(&old, table, name, value.as_ref())?;
        if new == old {
            return Ok(());
        }
        if !old.is_empty() {
            let backups = crate::paths::state_dir().join("sync-backup");
            keep(&backups, "codex-config.toml", old.as_bytes())?;
        }
        std::fs::create_dir_all(file.parent().ok_or("No folder")?).map_err(|e| e.to_string())?;
        let tmp = file.with_extension(format!("shellrunner-{}.tmp", bus::unique()));
        crate::install::write_like(&tmp, &file, new.as_bytes()).map_err(|e| e.to_string())?;
        if modified(&file) != before {
            let _ = std::fs::remove_file(&tmp);
            std::thread::sleep(std::time::Duration::from_millis(200));
            continue;
        }
        return std::fs::rename(&tmp, &file).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        });
    }
    Err("config.toml kept changing, left alone".into())
}

/// Applies a change to the default account and to every other account that
/// still has what the default one had.
fn apply(home: &Path, key: &str, old: Option<&[u8]>, new: Option<&[u8]>) -> Result<(), String> {
    let (area, rest) = key.split_once('/').ok_or("Unknown entry")?;
    let claude = home.join(".claude");
    match area {
        "codex" => put_file(&home.join(".codex"), rest, new),
        "codex-mcp" | "codex-plugin" | "codex-market" => {
            let default = home.join(".codex").join("config.toml");
            put_codex(&default, area, rest, new)?;
            for (id, dir) in crate::codex::homes() {
                let file = dir.join("config.toml");
                let mut there = Items::new();
                codex_entries(&file, &mut there);
                if id != ".codex" && there.get(key).map(|i| i.content.as_slice()) == old {
                    let _ = put_codex(&file, area, rest, new);
                }
            }
            Ok(())
        }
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

/// Both setups side by side, as they are right now.
struct Look {
    home: PathBuf,
    state: PathBuf,
    mine: Items,
    report: Report,
    theirs: BTreeMap<String, Theirs>,
    their_held: Vec<String>,
    their_os: String,
    their_ignored: Value,
    /// Keys the Codex app has set up here.
    fixed: Vec<String>,
    base: BTreeMap<String, String>,
    manifest: PathBuf,
}

/// Why an entry cannot be copied; without a reason it is not worth naming.
struct Blocked(Option<String>);

impl Look {
    fn keys(&self) -> Vec<String> {
        let mut keys: Vec<&String> = self
            .theirs
            .keys()
            .chain(self.mine.keys())
            .chain(self.base.keys())
            .collect();
        keys.sort();
        keys.dedup();
        keys.into_iter().cloned().collect()
    }

    fn held(&self, key: &str) -> bool {
        is_held(&self.report.held, key) || is_held(&self.their_held, key)
    }

    fn blocked(&self, key: &str) -> Option<Blocked> {
        let theirs = self.theirs.get(key);
        if self.fixed.iter().any(|f| f == key) {
            return Some(Blocked(Some("set up by the Codex app here".into())));
        }
        if let Some(system) = theirs.and_then(|r| r.tied.as_deref()).filter(|s| *s != OS) {
            return Some(Blocked(Some(format!("only works on {system}"))));
        }
        let tied_here = self.mine.get(key).and_then(|l| tied(key, &l.content));
        if tied_here.is_some_and(|system| system != self.their_os) {
            return Some(Blocked(None));
        }
        let step = self.step(key);
        if matches!(step, Step::Take | Step::TakeOver) && linked(&self.home, key) {
            return Some(Blocked(Some("it is a link here".into())));
        }
        None
    }

    fn step(&self, key: &str) -> Step {
        decide(
            self.mine.get(key).map(|i| (i.hash.as_str(), i.changed)),
            self.theirs.get(key).map(|i| (i.hash.as_str(), i.changed)),
            self.base.get(key).map(String::as_str),
        )
    }

    fn status(&self, key: &str) -> &'static str {
        if self.held(key) {
            return "blocked";
        }
        let (mine, theirs) = (self.mine.get(key), self.theirs.get(key));
        if mine.map(|m| &m.hash) == theirs.map(|t| &t.hash) {
            return "same";
        }
        if self.blocked(key).is_some() {
            return "blocked";
        }
        let known = self.base.contains_key(key);
        match self.step(key) {
            Step::Same => "same",
            Step::Keep if theirs.is_none() && known => "conflict",
            Step::Keep => "here",
            Step::Take if theirs.is_none() => "removed",
            Step::Take if mine.is_none() && known => "conflict",
            Step::Take if mine.is_none() => "new",
            Step::Take => "newer",
            Step::TakeOver | Step::KeepOver => "conflict",
        }
    }

    /// Writes what both computers have.
    fn save(&self) -> Result<(), String> {
        std::fs::create_dir_all(self.state.join("sync")).map_err(|e| e.to_string())?;
        bus::write_json(&self.manifest, &self.base).map_err(|e| e.to_string())
    }
}

fn lost() -> String {
    "The computer is not reachable".into()
}

fn here() -> Result<Look, String> {
    let home = crate::paths::home().ok_or("No home folder")?;
    let state = crate::paths::state_dir();
    let (mut mine, report) = scan(&home);
    stamp(&mut mine, &report.held);
    Ok(Look {
        home,
        manifest: state.join("sync").join("none.json"),
        state,
        mine,
        report,
        theirs: BTreeMap::new(),
        their_held: Vec::new(),
        their_os: OS.into(),
        their_ignored: json!([]),
        fixed: fixed(&crate::paths::home().ok_or("No home folder")?),
        base: BTreeMap::new(),
    })
}

/// Keys of the Codex entries that stay on this computer.
fn fixed(home: &Path) -> Vec<String> {
    codex_config::entries(&home.join(".codex").join("config.toml"))
        .into_iter()
        .flatten()
        .filter(|e| e.stays.is_some())
        .map(|e| format!("{}/{}", e.prefix, e.name))
        .collect()
}

async fn look(peer: &str, link: &Handle) -> Result<Look, String> {
    let listed = link
        .request("sync.list", json!({}))
        .await
        .map_err(|_| lost())??;
    let mut out = here()?;
    out.manifest = out.state.join("sync").join(format!("{peer}.json"));
    out.base = bus::read_json(&out.manifest).unwrap_or_default();
    out.their_os = listed["os"].as_str().unwrap_or("").to_string();
    out.theirs = listed["items"]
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
    out.their_held = listed["held"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|k| k.as_str().map(str::to_owned))
        .collect();
    out.their_ignored = listed["ignored"].clone();
    Ok(out)
}

async fn content_of(link: &Handle, key: &str) -> Result<Vec<u8>, String> {
    let got = link
        .request("sync.get", json!({"key": key}))
        .await
        .map_err(|_| lost())??;
    got["data"]
        .as_str()
        .and_then(from_hex)
        .ok_or_else(|| "The computer sent nothing readable".into())
}

/// Replaces what is here and returns where the replaced content was kept.
fn take(
    look: &Look,
    key: &str,
    content: Option<&[u8]>,
    conflict: bool,
) -> Result<Option<String>, String> {
    let old = look.mine.get(key).map(|l| l.content.as_slice());
    let folder = if conflict {
        "sync-conflicts"
    } else {
        "sync-backup"
    };
    let saved = old
        .map(|old| keep(&look.state.join(folder), key, old))
        .transpose()?;
    apply(&look.home, key, old, content)?;
    Ok(saved.map(|p| p.to_string_lossy().into_owned()))
}

fn skip(report: &mut Report, key: &str, reason: String) {
    report.skipped.push(Note {
        key: key.into(),
        reason: Some(reason),
        saved: None,
    });
}

/// Brings what another computer changed over to this one. Only writes here.
pub async fn pull(peer: &str, link: Handle) -> Result<Report, String> {
    let mut look = look(peer, &link).await?;
    let mut report = look.report.clone();
    for key in look.keys() {
        if look.held(&key) {
            continue;
        }
        if let Some(Blocked(reason)) = look.blocked(&key) {
            if let Some(reason) = reason {
                skip(&mut report, &key, reason);
            }
            continue;
        }
        let step = look.step(&key);
        let theirs = look.theirs.get(&key).map(|r| r.hash.clone());
        let content = match step {
            Step::Take | Step::TakeOver | Step::KeepOver if theirs.is_some() => {
                match content_of(&link, &key).await {
                    Ok(content) => Some(content),
                    Err(e) if e == lost() => {
                        report.lost = Some(e);
                        break;
                    }
                    Err(e) => {
                        skip(&mut report, &key, e);
                        continue;
                    }
                }
            }
            _ => None,
        };
        match step {
            Step::Keep => continue,
            Step::Same => {}
            Step::KeepOver => {
                if let Some(content) = &content {
                    match keep(&look.state.join("sync-conflicts"), &key, content) {
                        Ok(saved) => report.conflicts.push(Note {
                            key: key.clone(),
                            reason: None,
                            saved: Some(saved.to_string_lossy().into_owned()),
                        }),
                        Err(reason) => {
                            skip(&mut report, &key, reason);
                            continue;
                        }
                    }
                }
            }
            Step::Take | Step::TakeOver => {
                let conflict = step == Step::TakeOver;
                match take(&look, &key, content.as_deref(), conflict) {
                    Ok(saved) if conflict => report.conflicts.push(Note {
                        key: key.clone(),
                        reason: None,
                        saved,
                    }),
                    Ok(_) => {}
                    Err(reason) => {
                        skip(&mut report, &key, reason);
                        continue;
                    }
                }
            }
        }
        match theirs {
            Some(hash) => look.base.insert(key, hash),
            None => look.base.remove(&key),
        };
    }
    look.save()?;
    Ok(report)
}

/// What differs between this computer and another one. Copies nothing.
pub async fn compare(other: Option<(String, Handle)>) -> Result<Value, String> {
    let mut error = None;
    let mut look = match &other {
        Some((peer, link)) => match look(peer, link).await {
            Ok(look) => look,
            Err(e) => {
                error = Some(e);
                here()?
            }
        },
        None => here()?,
    };
    let compared = other.is_some() && error.is_none();
    let mut entries = Vec::new();
    for key in look.keys() {
        let mine = look.mine.get(&key);
        let theirs = look.theirs.get(&key);
        if mine.is_none() && theirs.is_none() {
            continue;
        }
        let status = if compared { look.status(&key) } else { "here" };
        let reason = match look.blocked(&key) {
            Some(Blocked(reason)) if status == "blocked" => {
                reason.or_else(|| Some("only works on this system".into()))
            }
            _ if status == "blocked" => Some("cannot be read".into()),
            _ => (mine.is_some() && linked(&look.home, &key)).then(|| "linked here".into()),
        };
        let newer = mine.zip(theirs).map(|(m, t)| {
            if t.changed > m.changed {
                "there"
            } else {
                "here"
            }
        });
        entries.push(
            json!({"key": key, "status": status, "reason": reason, "newer": newer,
            "mine": mine.map(|m| &m.hash), "theirs": theirs.map(|t| &t.hash)}),
        );
    }
    for note in &look.report.skipped {
        if look.mine.contains_key(&note.key) || look.theirs.contains_key(&note.key) {
            continue;
        }
        entries.push(
            json!({"key": note.key, "status": "blocked", "reason": note.reason,
            "mine": null, "theirs": null, "newer": null}),
        );
    }
    if compared {
        let same: Vec<(String, String)> = look
            .mine
            .iter()
            .filter(|(key, m)| look.theirs.get(*key).is_some_and(|t| t.hash == m.hash))
            .map(|(key, m)| (key.clone(), m.hash.clone()))
            .collect();
        let mut base = std::mem::take(&mut look.base);
        base.retain(|k, _| {
            look.mine.contains_key(k) || look.theirs.contains_key(k) || look.held(k)
        });
        base.extend(same);
        look.base = base;
        look.save()?;
    }
    Ok(json!({"entries": entries, "error": error,
        "ignored": crate::inventory::ignored(&look.home), "theirIgnored": look.their_ignored}))
}

/// Writes or deletes one entry here for a paired computer, as long as it is
/// still what that computer compared.
pub fn put(key: &str, content: Option<&[u8]>, expect: Option<&str>) -> Result<Value, String> {
    if !safe(key) {
        return Err("There is no such entry".into());
    }
    let look = here()?;
    if look.held(key) {
        return Err("cannot be read there".into());
    }
    if look.fixed.iter().any(|f| f == key) {
        return Err("set up by the Codex app there".into());
    }
    if look.mine.get(key).map(|m| m.hash.as_str()) != expect {
        return Err("changed since you compared".into());
    }
    if let Some(system) = content.and_then(|c| tied(key, c)).filter(|s| *s != OS) {
        return Err(format!("only works on {system}"));
    }
    if linked(&look.home, key) {
        return Err("it is a link there".into());
    }
    if content.is_some() || look.mine.contains_key(key) {
        take(&look, key, content, false)?;
    }
    Ok(Value::Null)
}

/// Has the other computer write or delete one of its entries.
async fn push(
    link: &Handle,
    key: &str,
    content: Option<&[u8]>,
    expect: Option<&str>,
) -> Result<(), String> {
    let params = json!({"key": key, "data": content.map(to_hex), "expect": expect});
    let answer = link.request("sync.put", params).await.map_err(|_| lost())?;
    answer.map(drop).map_err(|e| {
        if e.contains("Only the computer itself") {
            "Update shellrunner on the other computer".into()
        } else {
            e
        }
    })
}

/// Makes the chosen entries the same on both computers, as long as both sides
/// are still what the comparison showed. `use` names the side that wins:
/// `theirs`, `mine`, or `none` to delete on both.
pub async fn apply_chosen(peer: &str, link: Handle, chosen: &[Value]) -> Result<Report, String> {
    let mut look = look(peer, &link).await?;
    let mut report = Report::default();
    for choice in chosen {
        let Some(key) = choice["key"].as_str().filter(|k| safe(k)) else {
            continue;
        };
        let side = choice["use"].as_str().unwrap_or("theirs");
        let mine = look.mine.get(key).map(|m| m.hash.clone());
        let theirs = look.theirs.get(key).map(|t| t.hash.clone());
        if mine.as_deref() != choice["mine"].as_str()
            || theirs.as_deref() != choice["theirs"].as_str()
        {
            skip(&mut report, key, "changed since you compared".into());
            continue;
        }
        if look.held(key) {
            skip(&mut report, key, "cannot be read".into());
            continue;
        }
        match choose(&look, &link, key, side, mine, theirs, &mut report).await {
            Ok(Some(hash)) => drop(look.base.insert(key.into(), hash)),
            Ok(None) => drop(look.base.remove(key)),
            Err(reason) => skip(&mut report, key, reason),
        }
    }
    look.save()?;
    Ok(report)
}

/// Carries out one choice and returns the hash both sides then have.
async fn choose(
    look: &Look,
    link: &Handle,
    key: &str,
    side: &str,
    mine: Option<String>,
    theirs: Option<String>,
    report: &mut Report,
) -> Result<Option<String>, String> {
    if side == "mine" {
        if mine != theirs {
            let content = look.mine.get(key).map(|i| i.content.as_slice());
            push(link, key, content, theirs.as_deref()).await?;
        }
        return Ok(mine);
    }
    let wanted = theirs.filter(|_| side != "none");
    if mine == wanted && side != "none" {
        return Ok(mine);
    }
    if mine != wanted {
        if look.fixed.iter().any(|f| f == key) {
            return Err("set up by the Codex app here".into());
        }
        if linked(&look.home, key) {
            return Err("it is a link here".into());
        }
    }
    let content = match &wanted {
        Some(expected) => {
            if let Some(Blocked(reason)) = look.blocked(key) {
                return Err(reason.unwrap_or("cannot be copied".into()));
            }
            let content = content_of(link, key).await?;
            if content_hash(&content) != *expected {
                return Err("changed since you compared".into());
            }
            Some(content)
        }
        None => None,
    };
    if side == "none" && look.theirs.contains_key(key) {
        let expect = look.theirs.get(key).map(|t| t.hash.as_str());
        push(link, key, None, expect).await?;
    }
    if mine.is_none() && wanted.is_none() {
        return Ok(None);
    }
    let conflict = mine.is_some() && wanted.is_some() && look.status(key) == "conflict";
    let saved = take(look, key, content.as_deref(), conflict)?;
    if conflict {
        report.conflicts.push(Note {
            key: key.into(),
            reason: None,
            saved,
        });
    }
    Ok(wanted)
}

/// The content of one entry on both sides, with keys and tokens masked.
pub async fn entry(other: Option<Handle>, key: &str) -> Result<Value, String> {
    let home = crate::paths::home().ok_or("No home folder")?;
    if !safe(key) {
        return Err("There is no such entry".into());
    }
    let mine = one(&home, key).remove(key).map(|i| i.content);
    let theirs = match &other {
        Some(link) => content_of(link, key).await.ok(),
        None => None,
    };
    let text = |c: &Option<Vec<u8>>| c.as_deref().and_then(|c| crate::inventory::shown(key, c));
    Ok(json!({"mine": text(&mine), "theirs": text(&theirs),
        "mineSize": mine.as_ref().map(Vec::len), "theirsSize": theirs.as_ref().map(Vec::len)}))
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
        "codex-mcp" | "codex-plugin" | "codex-market" => {
            codex_entries(&home.join(".codex").join("config.toml"), &mut out);
            out.retain(|k, _| k == key);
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

/// Gives each settings entry the time its value was first seen.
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
    let mut held = report.held;
    held.extend(fixed(&home));
    json!({"os": OS, "items": items, "held": held,
        "ignored": crate::inventory::ignored(&home)})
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
            "plugin/design@inline",
            "home/x",
        ] {
            assert!(!safe(key), "{key}");
        }
    }

    #[test]
    fn a_saved_copy_stays_in_its_folder() {
        let dir = std::env::temp_dir().join(format!("shellrunner-keep-{}", std::process::id()));
        for key in ["mcp/../../../x", "plugin/.. /.../x", "market//etc/x"] {
            let path = keep(&dir, key, b"{}").unwrap();
            assert!(path.starts_with(&dir), "{key}");
            assert!(
                path.canonicalize()
                    .unwrap()
                    .starts_with(dir.canonicalize().unwrap()),
                "{key}"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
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
