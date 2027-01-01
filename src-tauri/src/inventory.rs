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

const PLUGIN_CONTENT: [&str; 8] = [
    ".lsp.json",
    ".mcp.json",
    "agents",
    "commands",
    "monitors",
    "output-styles",
    "skills",
    "workflows",
];
const MANIFEST_CONTENT: [&str; 9] = [
    "agents",
    "commands",
    "hooks",
    "lspServers",
    "mcpServers",
    "monitors",
    "outputStyles",
    "skills",
    "workflows",
];

/// Whether a plugin holds nothing but interface modules, such as a status line.
fn only_interface(folder: &Path) -> bool {
    let hooks = object(&folder.join("hooks").join("hooks.json"));
    let manifest = object(&folder.join(".claude-plugin").join("plugin.json"));
    hooks["modules"].as_array().is_some_and(|m| !m.is_empty())
        && hooks.get("hooks").is_none()
        && !PLUGIN_CONTENT.iter().any(|c| folder.join(c).exists())
        && !MANIFEST_CONTENT.iter().any(|c| manifest.get(c).is_some())
}

/// The plugins and skills that a Claude session would load by itself: every plugin of every
/// account's settings but those that only change the interface, and every skill folder of
/// every account and of `project`.
pub fn loaded_by_default(home: &Path, project: Option<&Path>) -> (Vec<String>, Vec<String>) {
    let mut plugins = BTreeSet::new();
    let mut skills = BTreeSet::new();
    let mut folders: Vec<std::path::PathBuf> = Vec::new();
    for (_, dir) in crate::accounts::config_dirs(home) {
        let installed = object(&dir.join("plugins").join("installed_plugins.json"));
        let interface = |name: &str| {
            installed["plugins"][name]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|i| i["installPath"].as_str())
                .any(|path| only_interface(Path::new(path)))
        };
        let settings = object(&dir.join("settings.json"));
        let enabled = keys(&settings["enabledPlugins"]);
        plugins.extend(enabled.filter(|name| !interface(name)).cloned());
        folders.push(dir.join("skills"));
    }
    if let Some(project) = project {
        folders.push(project.join(".claude").join("skills"));
    }
    for folder in folders {
        skills.extend(names(&folder).into_iter().filter(|n| !n.starts_with('.')));
    }
    (plugins.into_iter().collect(), skills.into_iter().collect())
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
        let account = [".claude.json", "settings.json"]
            .iter()
            .any(|f| dir.join(f).is_file())
            || crate::accounts::logged_in(&dir);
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

    let config = crate::codex_config::entries(&codex.join("config.toml"));
    for entry in config.into_iter().flatten() {
        if let Some(reason) = entry.stays {
            found(&mut out, entry.name, "~/.codex/config.toml", reason);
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
            Value::Object(secrets)
                if ["env", "headers", "http_headers"].contains(&name.as_str()) =>
            {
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
    let settings = [
        "mcp/",
        "plugin/",
        "market/",
        "codex-mcp/",
        "codex-plugin/",
        "codex-market/",
    ];
    if !settings.iter().any(|p| key.starts_with(p)) {
        return crate::sync::plain_text(content);
    }
    let mut value: Value = serde_json::from_slice(content).ok()?;
    mask(&mut value);
    serde_json::to_string_pretty(&value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_session_loads_by_itself_leaves_out_plugins_that_only_change_the_interface() {
        let home = std::env::temp_dir().join(format!("sr-loaded-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for (account, plugin, skill) in [(".claude", "a@m", "tdd"), (".claude2", "b@m", "draw")] {
            let dir = home.join(account);
            std::fs::create_dir_all(dir.join("skills").join(skill)).unwrap();
            std::fs::create_dir_all(dir.join("skills").join(".hidden")).unwrap();
            let settings = json!({"enabledPlugins": {plugin: true}});
            std::fs::write(dir.join("settings.json"), settings.to_string()).unwrap();
        }
        let mut installed = serde_json::Map::new();
        for (name, hooks, skills) in [
            ("bar@m", json!({"modules": ["./register.tsx"]}), false),
            ("mixed@m", json!({"modules": ["./register.tsx"]}), true),
            ("guard@m", json!({"hooks": {}}), false),
        ] {
            let folder = home.join("cache").join(name);
            std::fs::create_dir_all(folder.join("hooks")).unwrap();
            std::fs::write(folder.join("hooks/hooks.json"), hooks.to_string()).unwrap();
            if skills {
                std::fs::create_dir_all(folder.join("skills")).unwrap();
            }
            installed.insert(name.into(), json!([{"installPath": folder}]));
        }
        let enabled = json!({"a@m": true, "bar@m": true, "mixed@m": true, "guard@m": true});
        let settings = json!({"enabledPlugins": enabled});
        std::fs::write(home.join(".claude/settings.json"), settings.to_string()).unwrap();
        std::fs::create_dir_all(home.join(".claude/plugins")).unwrap();
        std::fs::write(
            home.join(".claude/plugins/installed_plugins.json"),
            json!({"plugins": installed}).to_string(),
        )
        .unwrap();
        let project = home.join("repo");
        std::fs::create_dir_all(project.join(".claude/skills/local")).unwrap();
        let (plugins, skills) = loaded_by_default(&home, Some(&project));
        assert_eq!(plugins, ["a@m", "b@m", "guard@m", "mixed@m"]);
        assert_eq!(skills, ["draw", "local", "tdd"]);
        let (_, skills) = loaded_by_default(&home, None);
        assert_eq!(skills, ["draw", "tdd"]);
        let _ = std::fs::remove_dir_all(&home);
    }
}
