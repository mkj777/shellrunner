//! What is found of the Claude Code and Codex setup but not synced, and how an
//! entry is shown.

use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

const MAX_DEPTH: usize = 8;
const ACCOUNT_FOLDERS: [&str; 4] = ["agents", "commands", "skills", "output-styles"];

fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

fn object(path: &Path) -> Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

fn keys(value: &Value) -> impl Iterator<Item = &String> {
    value.as_object().into_iter().flat_map(|m| m.keys())
}

fn found(out: &mut Vec<Value>, name: String, place: &str, reason: &str) {
    out.push(json!({"name": name, "place": place, "reason": reason}));
}

/// Files below a synced folder that the scan passes over.
fn passed_over(dir: &Path, shown: &str, depth: usize, out: &mut Vec<Value>) {
    for name in names(dir) {
        let path = dir.join(&name);
        let label = format!("{shown}/{name}");
        if shown == "~/.claude/skills" && name == "synced" {
            found(out, name, shown, "comes with the account");
        } else if name.starts_with('.') {
            found(out, name, shown, "hidden file");
        } else if name == "node_modules" {
            found(out, name, shown, "installed dependencies");
        } else if path.is_dir() {
            if depth < MAX_DEPTH {
                passed_over(&path, &label, depth + 1, out);
            } else {
                found(out, name, shown, "nested too deep");
            }
        }
    }
}

/// What only another account than the default one has.
fn other_accounts(home: &Path, out: &mut Vec<Value>) {
    let default = home.join(".claude");
    let mine = object(&home.join(".claude.json"));
    let plugins = object(&default.join("settings.json"));
    for (id, dir) in crate::accounts::config_dirs(home) {
        let account = [".credentials.json", ".claude.json", "settings.json"]
            .iter()
            .any(|f| dir.join(f).is_file());
        if id == ".claude" || !account {
            continue;
        }
        let place = format!("~/{id}");
        for folder in ACCOUNT_FOLDERS {
            for name in names(&dir.join(folder)) {
                let plain = !name.starts_with('.') && name != "synced";
                if plain && !default.join(folder).join(&name).exists() {
                    found(out, name, &place, "only in another account");
                }
            }
        }
        if dir.join("CLAUDE.md").is_file() && !default.join("CLAUDE.md").is_file() {
            found(out, "CLAUDE.md".into(), &place, "only in another account");
        }
        for name in keys(&object(&dir.join(".claude.json"))["mcpServers"]) {
            if name != "shellrunner" && mine["mcpServers"].get(name).is_none() {
                found(out, name.clone(), &place, "only in another account");
            }
        }
        for name in keys(&object(&dir.join("settings.json"))["enabledPlugins"]) {
            if plugins["enabledPlugins"].get(name).is_none() {
                found(out, name.clone(), &place, "only in another account");
            }
        }
    }
}

/// The names of the `[table.name]` headers of a Codex config.
fn tables(config: &str, table: &str) -> Vec<String> {
    let prefix = format!("[{table}.");
    config
        .lines()
        .filter_map(|line| line.trim().strip_prefix(&prefix)?.strip_suffix(']'))
        .filter_map(|name| match name.strip_prefix('"') {
            Some(quoted) => quoted.strip_suffix('"'),
            None => (!name.contains('.')).then_some(name),
        })
        .map(str::to_owned)
        .collect()
}

/// Everything that is there but stays on this computer, by name.
pub fn ignored(home: &Path) -> Vec<Value> {
    let mut out = Vec::new();
    let claude = home.join(".claude");
    let codex = home.join(".codex");
    for folder in ACCOUNT_FOLDERS {
        let shown = format!("~/.claude/{folder}");
        passed_over(&claude.join(folder), &shown, 0, &mut out);
    }
    passed_over(&codex.join("skills"), "~/.codex/skills", 0, &mut out);

    for name in names(&home.join(".agents").join("skills")) {
        let used = [&claude, &codex]
            .iter()
            .any(|d| d.join("skills").join(&name).exists());
        if !used {
            let reason = "not linked into Claude or Codex";
            found(&mut out, name, "~/.agents/skills", reason);
        }
    }

    let config = object(&home.join(".claude.json"));
    let projects: BTreeSet<&String> = config["projects"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .flat_map(|p| keys(&p["mcpServers"]))
        .filter(|name| config["mcpServers"].get(*name).is_none())
        .collect();
    for name in projects {
        let reason = "MCP server of one project";
        found(&mut out, name.clone(), "~/.claude.json", reason);
    }
    let settings = object(&claude.join("settings.json"));
    for name in keys(&settings["enabledPlugins"]) {
        if name.ends_with("@synced") || name.ends_with("@inline") {
            let reason = "comes with the account";
            found(&mut out, name.clone(), "~/.claude/settings.json", reason);
        }
    }
    other_accounts(home, &mut out);

    let toml = std::fs::read_to_string(codex.join("config.toml")).unwrap_or_default();
    for (table, what) in [
        ("mcp_servers", "Codex MCP server"),
        ("plugins", "Codex plugin"),
        ("marketplaces", "Codex marketplace"),
    ] {
        for name in tables(&toml, table) {
            if name != "shellrunner" {
                let reason = format!("{what}, not synced yet");
                found(&mut out, name, "~/.codex/config.toml", &reason);
            }
        }
    }
    out
}

/// Replaces the values of `env` and `headers` by a mark that still differs
/// when the value does.
fn mask(value: &mut Value) {
    let Value::Object(map) = value else {
        return;
    };
    for (name, field) in map.iter_mut() {
        match field {
            Value::Object(secrets) if name == "env" || name == "headers" => {
                for secret in secrets.values_mut() {
                    let mark = crate::sync::hash(secret.to_string().as_bytes());
                    *secret = Value::from(format!("•••• {}", &mark[..6]));
                }
            }
            other => mask(other),
        }
    }
}

/// An entry as text to read and compare; none if it is not text.
pub fn shown(key: &str, content: &[u8]) -> Option<String> {
    let settings = ["mcp/", "plugin/", "market/"];
    if !settings.iter().any(|p| key.starts_with(p)) {
        return String::from_utf8(content.to_vec()).ok();
    }
    let mut value: Value = serde_json::from_slice(content).ok()?;
    mask(&mut value);
    serde_json::to_string_pretty(&value).ok()
}
