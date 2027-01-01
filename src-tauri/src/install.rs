use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::accounts::{config_dirs, scan};
use crate::bus;

/// What belongs to a Claude session and is therefore one for all accounts.
const SHARED: [&str; 5] = ["projects", "file-history", "tasks", "plans", "paste-cache"];
const BACKUP: &str = "shellrunner-backup";
/// Held while accounts are changed; `true` once the user removed the setup.
static REMOVED: Mutex<bool> = Mutex::new(false);
const PERMISSION: &str = "mcp__shellrunner";

/// The events shellrunner hooks into, with the seconds Claude Code gives the hook.
const HOOK_EVENTS: [(&str, u64); 10] = [
    ("SessionStart", 10),
    ("UserPromptSubmit", 10),
    ("Stop", 10),
    ("StopFailure", 10),
    ("PostModelSwitch", 10),
    ("Notification", 10),
    ("SessionEnd", 10),
    ("PreToolUse", 10),
    ("PermissionRequest", crate::agent_cli::ANSWER_TIMEOUT),
    ("PermissionDenied", crate::agent_cli::ANSWER_TIMEOUT),
];
/// The event whose hook runs on beside the agent and wakes it with the user's answer.
const WAKES: &str = "PermissionDenied";

const HELPER: &str = if cfg!(windows) {
    "shellrunner-agent.exe"
} else {
    "shellrunner-agent"
};

pub fn helper_path() -> PathBuf {
    crate::paths::agent_dir().join(HELPER)
}

/// The plugin that tells the limits of each answer, for the sessions in shellrunner's terminals.
const LIMITS_PLUGIN: [(&str, &str); 3] = [
    (
        ".claude-plugin/plugin.json",
        include_str!("../assets/claude-limits/.claude-plugin/plugin.json"),
    ),
    (
        "hooks/hooks.json",
        include_str!("../assets/claude-limits/hooks/hooks.json"),
    ),
    (
        "hooks/register.js",
        include_str!("../assets/claude-limits/hooks/register.js"),
    ),
];

/// The value of `CLAUDE_CODE_PLUGIN_DIRS` with which Claude Code loads that plugin besides those
/// the user names there. No settings of the user change.
pub fn plugin_dirs() -> Option<String> {
    let dir = crate::paths::agent_dir().join("claude-limits");
    for (name, text) in LIMITS_PLUGIN {
        let file = dir.join(name);
        if std::fs::read_to_string(&file).is_ok_and(|now| now == text) {
            continue;
        }
        std::fs::create_dir_all(file.parent()?).ok()?;
        std::fs::write(&file, text).ok()?;
    }
    let users = std::env::var_os("CLAUDE_CODE_PLUGIN_DIRS").unwrap_or_default();
    let users = std::env::split_paths(&users).filter(|d| !d.as_os_str().is_empty() && *d != dir);
    let all = std::env::join_paths(users.chain([dir.clone()])).ok()?;
    Some(all.to_string_lossy().into_owned())
}

/// The program inside its app bundle, if it runs from one.
#[cfg(target_os = "macos")]
fn in_bundle(program: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(program).ok()?;
    real.to_string_lossy()
        .contains(".app/Contents/MacOS/")
        .then_some(real)
}

/// False on a mounted disk image or in the temporary folder macOS runs downloads from.
#[cfg(target_os = "macos")]
fn stays_put(program: &Path) -> bool {
    let path = program.to_string_lossy();
    !path.starts_with("/Volumes/") && !path.contains("/AppTranslocation/")
}

/// Whether this app runs from where it will not stay.
#[cfg(target_os = "macos")]
pub fn needs_moving() -> bool {
    let me = std::env::current_exe().ok();
    me.and_then(|me| in_bundle(&me))
        .is_some_and(|program| !stays_put(&program))
}

/// Points the existing host and helper links at where the app is now.
#[cfg(target_os = "macos")]
pub fn relink() {
    if std::env::current_exe()
        .ok()
        .and_then(|me| in_bundle(&me))
        .is_none()
    {
        return;
    }
    for target in [crate::spawn::host_path(), helper_path()] {
        if target.symlink_metadata().is_ok() {
            if let Err(e) = copy_program(&target) {
                eprintln!("shellrunner: could not link {}: {e}", target.display());
            }
        }
    }
}

/// Puts a link to `program` at `target`.
#[cfg(target_os = "macos")]
fn link_to(program: &Path, target: &Path) -> Result<(), String> {
    if std::fs::read_link(target).is_ok_and(|t| t == program) {
        return Ok(());
    }
    let tmp = target.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    std::os::unix::fs::symlink(program, &tmp).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, target).map_err(|e| e.to_string())
}

/// Puts this program at `target`, also while an older copy runs.
pub fn copy_program(target: &Path) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if me == target {
        return Ok(());
    }
    let dir = target.parent().ok_or("No folder")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    if let Some(program) = in_bundle(&me) {
        if !stays_put(&program) {
            return Err("shellrunner is not in Applications".into());
        }
        return link_to(&program, target);
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.path().extension().is_some_and(|x| x == "old") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let mine = std::fs::read(&me).map_err(|e| e.to_string())?;
    if std::fs::read(target).is_ok_and(|t| t == mine) {
        return Ok(());
    }
    if target.exists() {
        let old = dir.join(format!("shellrunner-{}.old", bus::unique()));
        std::fs::rename(target, &old).map_err(|e| format!("helper busy: {e}"))?;
    }
    let tmp = target.with_extension("tmp");
    std::fs::write(&tmp, &mine).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }
    std::fs::rename(&tmp, target).map_err(|e| e.to_string())
}

/// The hook line; Claude Code runs hooks in bash on both systems.
pub fn hook_command(helper: &Path) -> String {
    let path = helper.to_string_lossy().replace('\\', "/");
    format!("'{}' agent hook", path.replace('\'', r"'\''"))
}

fn is_ours(command: &str) -> bool {
    command.contains("shellrunner-agent")
}

/// Adds or updates the hook for every event; true if something changed.
pub fn merge_hooks(settings: &mut Value, command: &str) -> bool {
    let Some(obj) = settings.as_object_mut() else {
        return false;
    };
    let hooks = obj.entry("hooks").or_insert_with(|| json!({}));
    let Some(hooks) = hooks.as_object_mut() else {
        return false;
    };
    let mut changed = false;
    for (ev, timeout) in HOOK_EVENTS {
        let groups = hooks.entry(ev).or_insert_with(|| json!([]));
        let Some(groups) = groups.as_array_mut() else {
            continue;
        };
        let mut found = false;
        for g in groups.iter_mut() {
            let Some(list) = g.get_mut("hooks").and_then(Value::as_array_mut) else {
                continue;
            };
            let before = list.len();
            list.retain(|h| {
                let c = h["command"].as_str().unwrap_or("");
                if !is_ours(c) {
                    return true;
                }
                if c == command && !found {
                    found = true;
                    return true;
                }
                false
            });
            changed |= list.len() != before;
        }
        groups.retain(|g| {
            g.get("hooks")
                .and_then(Value::as_array)
                .is_none_or(|l| !l.is_empty())
        });
        for hook in groups
            .iter_mut()
            .filter_map(|g| g.get_mut("hooks").and_then(Value::as_array_mut))
            .flatten()
        {
            if hook["command"] == command && hook["timeout"] != timeout {
                hook["timeout"] = json!(timeout);
                changed = true;
            }
            if hook["command"] == command && ev == WAKES && hook["asyncRewake"] != true {
                hook["asyncRewake"] = json!(true);
                changed = true;
            }
        }
        if !found {
            let mut hook = json!({"type": "command", "command": command, "timeout": timeout});
            if ev == WAKES {
                hook["asyncRewake"] = json!(true);
            }
            groups.push(json!({"hooks": [hook]}));
            changed = true;
        }
    }
    changed
}

/// Takes shellrunner's hooks out again; true if something changed.
pub fn strip_hooks(settings: &mut Value) -> bool {
    let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) else {
        return false;
    };
    let mut changed = false;
    for groups in hooks.values_mut().filter_map(Value::as_array_mut) {
        for list in groups
            .iter_mut()
            .filter_map(|g| g.get_mut("hooks").and_then(Value::as_array_mut))
        {
            let before = list.len();
            list.retain(|h| !is_ours(h["command"].as_str().unwrap_or("")));
            changed |= list.len() != before;
        }
        groups.retain(|g| {
            g.get("hooks")
                .and_then(Value::as_array)
                .is_none_or(|l| !l.is_empty())
        });
    }
    hooks.retain(|_, groups| groups.as_array().is_none_or(|g| !g.is_empty()));
    changed
}

fn allow(settings: &mut Value, on: bool) -> bool {
    let Some(obj) = settings.as_object_mut() else {
        return false;
    };
    if !on && !obj.contains_key("permissions") {
        return false;
    }
    let permissions = obj.entry("permissions").or_insert_with(|| json!({}));
    let Some(permissions) = permissions.as_object_mut() else {
        return false;
    };
    let list = permissions.entry("allow").or_insert_with(|| json!([]));
    let Some(list) = list.as_array_mut() else {
        return false;
    };
    let had = list.iter().any(|p| p == PERMISSION);
    match (on, had) {
        (true, false) => list.push(json!(PERMISSION)),
        (false, true) => list.retain(|p| p != PERMISSION),
        _ => return false,
    }
    true
}

fn read_obj(path: &Path) -> Result<Option<Value>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}'))
            .ok()
            .filter(Value::is_object)
            .map(Some)
            .ok_or_else(|| format!("{} is not valid JSON, left alone", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}, left alone", path.display())),
    }
}

fn modified(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Writes `tmp` with the permissions of the file it is going to replace.
pub(crate) fn write_like(tmp: &Path, target: &Path, content: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::File::create(tmp)?;
    #[cfg(unix)]
    if let Ok(meta) = std::fs::metadata(target) {
        file.set_permissions(meta.permissions())?;
    }
    #[cfg(not(unix))]
    let _ = target;
    std::io::Write::write_all(&mut file, content)
}

/// Reads a JSON object, applies `change` and writes it back if it changed.
pub(crate) fn update_obj(
    path: &Path,
    create: bool,
    mut change: impl FnMut(&mut Value) -> bool,
) -> Result<bool, String> {
    let path = if path.is_symlink() {
        std::fs::canonicalize(path).map_err(|e| e.to_string())?
    } else {
        path.to_path_buf()
    };
    for _ in 0..5 {
        let before = modified(&path);
        let mut v = match read_obj(&path)? {
            Some(v) => v,
            None if create => json!({}),
            None => return Ok(false),
        };
        if !change(&mut v) {
            return Ok(false);
        }
        let mut text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
        text.push('\n');
        let tmp = path.with_extension(format!("shellrunner-{}.tmp", bus::unique()));
        write_like(&tmp, &path, text.as_bytes()).map_err(|e| e.to_string())?;
        if modified(&path) != before {
            let _ = std::fs::remove_file(&tmp);
            std::thread::sleep(std::time::Duration::from_millis(200));
            continue;
        }
        return std::fs::rename(&tmp, &path).map(|_| true).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        });
    }
    Err(format!("{} kept changing, left alone", path.display()))
}

fn install_mcp(claude_json: &Path, command: &str) -> Result<bool, String> {
    let want = json!({"type": "stdio", "command": command, "args": ["agent", "mcp"], "env": {}});
    update_obj(claude_json, false, |v| {
        let Some(obj) = v.as_object_mut() else {
            return false;
        };
        let servers = obj
            .entry("mcpServers")
            .or_insert_with(|| Value::Object(Map::new()));
        let Some(servers) = servers.as_object_mut() else {
            return false;
        };
        if servers.get("shellrunner") == Some(&want) {
            return false;
        }
        servers.insert("shellrunner".into(), want.clone());
        true
    })
}

pub fn codex_mcp_block(helper: &Path) -> String {
    let exe = helper.to_string_lossy().replace('\'', "");
    format!(
        "[mcp_servers.shellrunner]\ncommand = '{exe}'\nargs = [\"agent\", \"mcp\"]\nenv_vars = [\"SHELLRUNNER_PANE\", \"SHELLRUNNER_BUS\", \"CODEX_HOME\"]\n"
    )
}

/// Replaces shellrunner's table in a Codex `config.toml`; `None` if nothing changed.
pub fn merge_codex_config(toml: &str, block: &str) -> Option<String> {
    let mut out: Vec<&str> = Vec::new();
    let mut skipping = false;
    for line in toml.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            let approval = t.starts_with("[mcp_servers.shellrunner.tools.");
            skipping = t == "[mcp_servers.shellrunner]"
                || t.starts_with("[mcp_servers.shellrunner.") && !(approval && !block.is_empty());
        }
        if !skipping {
            out.push(line);
        }
    }
    let mut kept = out.join("\n");
    while kept.ends_with('\n') {
        kept.pop();
    }
    let merged = if block.is_empty() {
        if kept.is_empty() {
            kept
        } else {
            format!("{kept}\n")
        }
    } else if kept.is_empty() {
        block.to_string()
    } else {
        format!("{kept}\n\n{block}")
    };
    let normalized = toml.replace("\r\n", "\n");
    (merged.trim_end() != normalized.trim_end()).then_some(merged)
}

fn write_codex(block: &str, log: &mut Vec<String>) {
    for (name, dir) in crate::codex::homes() {
        let path = dir.join("config.toml");
        let path = if path.is_symlink() {
            std::fs::canonicalize(&path).unwrap_or(path)
        } else {
            path
        };
        let current = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                log.push(format!("{name}: config.toml: {e}, left alone"));
                continue;
            }
        };
        if block.is_empty() && !current.contains("[mcp_servers.shellrunner") {
            continue;
        }
        let Some(mut merged) = merge_codex_config(&current, block) else {
            continue;
        };
        if current.contains("\r\n") {
            merged = merged.replace("\r\n", "\n").replace('\n', "\r\n");
        }
        let tmp = path.with_extension(format!("shellrunner-{}.tmp", bus::unique()));
        let res =
            write_like(&tmp, &path, merged.as_bytes()).and_then(|_| std::fs::rename(&tmp, &path));
        match res {
            Ok(()) => log.push(format!("{name}: config.toml updated")),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                log.push(format!("{name}: config.toml: {e}"));
            }
        }
    }
}

/// Registers shellrunner's MCP server with Antigravity, or takes it out where `helper` is none.
fn write_antigravity(helper: Option<&Path>, log: &mut Vec<String>) {
    use crate::antigravity::{home, is_set_up, mcp_config};
    let Some(home) = home().filter(|h| is_set_up(h)) else {
        return;
    };
    let done = merge_antigravity(&mcp_config(&home), helper);
    let what = match helper {
        Some(_) => "MCP server registered",
        None => "MCP server removed",
    };
    note("Antigravity", done, what, log);
}

fn merge_antigravity(file: &Path, helper: Option<&Path>) -> Result<bool, String> {
    let Some(helper) = helper else {
        return match std::fs::read_to_string(file) {
            Ok(text) if text.contains("shellrunner") => update_obj(file, false, |v| {
                let Some(servers) = v.get_mut("mcpServers").and_then(Value::as_object_mut) else {
                    return false;
                };
                servers.shift_remove("shellrunner").is_some()
            }),
            _ => Ok(false),
        };
    };
    // The CLI creates the file empty.
    if std::fs::read(file).is_ok_and(|text| text.trim_ascii().is_empty()) {
        std::fs::write(file, "{}\n").map_err(|e| e.to_string())?;
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let command = json!(helper.to_string_lossy());
    update_obj(file, true, |v| {
        let Some(obj) = v.as_object_mut() else {
            return false;
        };
        let servers = obj.entry("mcpServers").or_insert_with(|| json!({}));
        let Some(servers) = servers.as_object_mut() else {
            return false;
        };
        let server = servers.entry("shellrunner").or_insert_with(|| json!({}));
        if server["command"] == command && server["args"] == json!(["agent", "mcp"]) {
            return false;
        }
        let Some(server) = server.as_object_mut() else {
            return false;
        };
        server.insert("command".into(), command.clone());
        server.insert("args".into(), json!(["agent", "mcp"]));
        true
    })
}

/// Copies files from `src` that `dst` lacks, or that are newer and not shorter.
fn merge_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)?.flatten() {
        let from = e.path();
        let to = dst.join(e.file_name());
        let meta = e.metadata()?;
        if meta.is_dir() {
            merge_tree(&from, &to)?;
        } else if meta.is_file() {
            let copy = match std::fs::metadata(&to) {
                Err(_) => true,
                Ok(t) => meta.len() >= t.len() && meta.modified().ok() > t.modified().ok(),
            };
            if copy {
                std::fs::copy(&from, &to)?;
            }
        }
    }
    Ok(())
}

fn is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

#[cfg(windows)]
fn link(link: &Path, target: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // cmd expands variables once, so a `%` in either path stays as it is.
    let out = crate::proc::command(crate::shells::cmd())
        .raw_arg(r#"/C mklink /J "%SHELLRUNNER_LINK%" "%SHELLRUNNER_TARGET%""#)
        .env("SHELLRUNNER_LINK", link)
        .env("SHELLRUNNER_TARGET", target)
        .output()
        .map_err(|e| e.to_string())?;
    out.status
        .success()
        .then_some(())
        .ok_or_else(|| String::from_utf8_lossy(&out.stderr).trim().to_string())
}

#[cfg(unix)]
fn link(link: &Path, target: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(target, link).map_err(|e| e.to_string())
}

fn unlink(link: &Path) -> std::io::Result<()> {
    if cfg!(windows) {
        std::fs::remove_dir(link)
    } else {
        std::fs::remove_file(link)
    }
}

fn owner(accounts: &[(String, PathBuf)]) -> Option<&(String, PathBuf)> {
    accounts
        .iter()
        .find(|(n, _)| n == ".claude")
        .or_else(|| accounts.first())
}

/// Points one folder of an account at the shared one, merging what it held.
fn share_folder(name: &str, dir: &Path, shared: &Path, folder: &str, log: &mut Vec<String>) {
    let p = dir.join(folder);
    if is_link(&p) || std::fs::create_dir_all(shared).is_err() {
        return;
    }
    let mut moved = None;
    if p.is_dir() {
        let mut backup = dir.join(format!("{folder}.{BACKUP}"));
        if backup.exists() {
            backup = dir.join(format!("{folder}.{BACKUP}-{}", bus::unique()));
        }
        if let Err(e) = std::fs::rename(&p, &backup) {
            log.push(format!("{name}: {folder} folder busy: {e}"));
            return;
        }
        if let Err(e) = merge_tree(&backup, shared) {
            log.push(format!("{name}: could not merge {folder}: {e}"));
            let _ = std::fs::rename(&backup, &p);
            return;
        }
        moved = Some(backup);
    }
    match link(&p, shared) {
        Ok(()) => log.push(format!("{name}: shares {folder} with {}", shared.display())),
        Err(e) => {
            log.push(format!("{name}: could not link {folder}: {e}"));
            if let Some(backup) = moved {
                let _ = std::fs::remove_dir(&p);
                let _ = std::fs::rename(&backup, &p);
            }
        }
    }
}

/// Points the session folders of all accounts at the first one's.
fn share(accounts: &[(String, PathBuf)], log: &mut Vec<String>) {
    let Some((_, owner_dir)) = owner(accounts) else {
        return;
    };
    for (name, dir) in accounts.iter().filter(|(_, d)| d != owner_dir) {
        for folder in SHARED {
            share_folder(name, dir, &owner_dir.join(folder), folder, log);
        }
    }
}

/// Gives every account its own session folders again, with all sessions.
fn unshare(accounts: &[(String, PathBuf)], log: &mut Vec<String>) {
    let Some((_, owner_dir)) = owner(accounts) else {
        return;
    };
    let logged_in = accounts.iter().find(|(_, d)| crate::accounts::logged_in(d));
    let owners = [Some(owner_dir), logged_in.map(|(_, d)| d)];
    for (name, dir) in accounts.iter().filter(|(_, d)| d != owner_dir) {
        for folder in SHARED {
            let p = dir.join(folder);
            if !is_link(&p) {
                continue;
            }
            let Ok(shared) = std::fs::canonicalize(&p) else {
                continue;
            };
            let ours = owners
                .iter()
                .flatten()
                .filter(|o| **o != dir)
                .any(|o| std::fs::canonicalize(o.join(folder)).is_ok_and(|f| f == shared));
            if !ours {
                continue;
            }
            if let Err(e) = unlink(&p) {
                log.push(format!("{name}: could not unlink {folder}: {e}"));
                continue;
            }
            let backup = dir.join(format!("{folder}.{BACKUP}"));
            if backup.is_dir() {
                let _ = std::fs::rename(&backup, &p);
            }
            if let Err(e) = merge_tree(&shared, &p) {
                log.push(format!("{name}: could not copy {folder} back: {e}"));
            }
        }
    }
}

fn accounts() -> Vec<(String, PathBuf)> {
    crate::paths::home().map(|h| scan(&h)).unwrap_or_default()
}

/// Whether an account still keeps session folders of its own.
pub fn unshared() -> bool {
    let accounts = accounts();
    let Some((_, owner_dir)) = owner(&accounts) else {
        return false;
    };
    accounts
        .iter()
        .filter(|(_, d)| d != owner_dir)
        .any(|(_, d)| SHARED.iter().any(|f| !is_link(&d.join(f))))
}

/// The accounts and whether Claude has set each one up; a change calls for `keep_up`.
pub fn signature() -> Vec<(String, bool)> {
    accounts()
        .into_iter()
        .map(|(name, dir)| (name, dir.join(".claude.json").is_file()))
        .chain(crate::antigravity::home().map(|home| {
            let there = crate::antigravity::is_set_up(&home);
            (crate::antigravity::ID.to_string(), there)
        }))
        .collect()
}

/// The accounts where shellrunner's hooks or MCP server are not (all) there, though the user agreed to them.
pub fn missing() -> Vec<String> {
    let command = hook_command(&helper_path());
    accounts()
        .into_iter()
        .filter(|(name, dir)| {
            let settings = read_obj(&dir.join("settings.json"))
                .ok()
                .flatten()
                .unwrap_or_else(|| json!({}));
            let hooks_missing = merge_hooks(&mut settings.clone(), &command);
            let has_mcp = claude_jsons(name, dir).iter().any(|f| {
                read_obj(f)
                    .ok()
                    .flatten()
                    .is_some_and(|v| v["mcpServers"].get("shellrunner").is_some())
            });
            hooks_missing || !has_mcp
        })
        .map(|(name, _)| name)
        .collect()
}

/// Adds the hooks to one account.
fn add_hooks(name: &str, dir: &Path, hook: &str, allow_tools: bool, log: &mut Vec<String>) {
    let settings = dir.join("settings.json");
    let hooks = update_obj(&settings, true, |s| merge_hooks(s, hook));
    note(name, hooks, "hooks added", log);
    if allow_tools {
        let allowed = update_obj(&settings, true, |s| allow(s, true));
        note(name, allowed, "tools allowed", log);
    }
}

/// Sets up a new, still empty account before Claude first runs in it.
pub fn join(name: &str, allow_tools: bool) -> Vec<String> {
    if crate::paths::is_dev_on_real_accounts() {
        return Vec::new();
    }
    let removed = REMOVED.lock().unwrap_or_else(|e| e.into_inner());
    let mut log = Vec::new();
    if *removed {
        return log;
    }
    let accounts = accounts();
    let (Some((_, owner_dir)), Some(home)) = (owner(&accounts), crate::paths::home()) else {
        return log;
    };
    let dir = &home.join(name);
    add_hooks(
        name,
        dir,
        &hook_command(&helper_path()),
        allow_tools,
        &mut log,
    );
    if dir != owner_dir {
        for folder in SHARED {
            share_folder(name, dir, &owner_dir.join(folder), folder, &mut log);
        }
    }
    log
}

fn config_of(home: &Path, account: &str) -> PathBuf {
    match account {
        ".claude" => home.join(".claude.json"),
        _ => home.join(account).join(".claude.json"),
    }
}

/// The MCP servers of an account's own config (user scope) by name, for a lean agent: always
/// shellrunner, and each of `names` that the account has. Those in `shared` point at the copy
/// that the host runs once for all sessions.
pub fn lean_mcp_servers(
    account: &str,
    names: &[String],
    shared: &[String],
) -> Result<Value, String> {
    let home = crate::paths::home().ok_or("The home folder is unknown")?;
    let config = read_obj(&config_of(&home, account))?.unwrap_or_default();
    let command = helper_path().to_string_lossy().into_owned();
    let own = json!({"type": "stdio", "command": command, "args": ["agent", "mcp"], "env": {}});
    crate::mcp::lean_servers(&config["mcpServers"], names, shared, own)
}

/// The names of the account's own MCP servers that can run once for all sessions.
pub fn shareable_mcp(account: &str) -> Vec<String> {
    crate::paths::home()
        .and_then(|home| read_obj(&config_of(&home, account)).ok().flatten())
        .map(|c| crate::mcp::stdio_names(&c["mcpServers"]))
        .unwrap_or_default()
}

/// Lets a Claude account trust the folder an agent starts in.
pub fn trust(account: &str, folder: &str) -> Result<bool, String> {
    let home = crate::paths::home().ok_or("The home folder is unknown")?;
    crate::trust::claude(&config_of(&home, account), folder, &home)
}

/// The account and organization a Claude config file names.
pub(crate) fn login_named_in(config: &Path) -> Option<(String, String)> {
    read_obj(config).ok()?.as_ref().and_then(owner_of)
}

fn owner_of(config: &Value) -> Option<(String, String)> {
    let account = &config["oauthAccount"];
    Some((
        account["accountUuid"].as_str()?.to_string(),
        account["organizationUuid"].as_str()?.to_string(),
    ))
}

/// Writes the account `to` as owner of a session transcript, so that Claude Code resumes the same
/// session there instead of asking to copy it into a new one.
pub fn claim_session(to: &str, transcript: &Path, session: &str) -> Result<bool, String> {
    let Some(home) = crate::paths::home() else {
        return Ok(false);
    };
    claim_with(&config_of(&home, to), transcript, session)
}

fn claim_with(config: &Path, transcript: &Path, session: &str) -> Result<bool, String> {
    use std::io::Write;
    let Some((account, organization)) = read_obj(config)?.as_ref().and_then(owner_of) else {
        return Ok(false);
    };
    let text = std::fs::read_to_string(transcript).map_err(|e| e.to_string())?;
    let current = text
        .lines()
        .rev()
        .filter(|l| l.contains("\"type\":\"session-owner\""))
        .find_map(|l| serde_json::from_str::<Value>(l).ok())
        .and_then(|v| v["accountUuid"].as_str().map(str::to_string));
    if current.as_deref() == Some(account.as_str()) {
        return Ok(false);
    }
    let mut line = json!({
        "type": "session-owner",
        "accountUuid": account,
        "organizationUuid": organization,
        "via": "login",
        "sessionId": session,
    })
    .to_string();
    line.push('\n');
    if !text.is_empty() && !text.ends_with('\n') {
        line.insert(0, '\n');
    }
    std::fs::OpenOptions::new()
        .append(true)
        .open(transcript)
        .and_then(|mut f| f.write_all(line.as_bytes()))
        .map_err(|e| e.to_string())?;
    Ok(true)
}

fn claude_jsons(name: &str, dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![dir.join(".claude.json")];
    if name == ".claude" {
        if let Some(home) = crate::paths::home() {
            out.push(home.join(".claude.json"));
        }
    }
    out
}

fn note(label: &str, result: Result<bool, String>, done: &str, log: &mut Vec<String>) {
    match result {
        Ok(true) => log.push(format!("{label}: {done}")),
        Ok(false) => {}
        Err(e) => log.push(format!("{label}: {e}")),
    }
}

const DEV: &str = "Development build: the accounts are left to the installed shellrunner";

/// Adds hooks and the MCP server to every account and shares the sessions.
pub fn install(allow_tools: bool) -> Vec<String> {
    if crate::paths::is_dev_on_real_accounts() {
        return vec![DEV.into()];
    }
    let mut removed = REMOVED.lock().unwrap_or_else(|e| e.into_inner());
    *removed = false;
    apply(allow_tools)
}

/// Does `install` again for what appeared since, unless the user removed the setup meanwhile.
pub fn keep_up(allow_tools: bool) -> Vec<String> {
    if crate::paths::is_dev_on_real_accounts() {
        return Vec::new();
    }
    let removed = REMOVED.lock().unwrap_or_else(|e| e.into_inner());
    if *removed {
        return Vec::new();
    }
    apply(allow_tools)
}

/// Tries once more to share the folders that were in use.
pub fn share_again() -> Vec<String> {
    if crate::paths::is_dev_on_real_accounts() {
        return Vec::new();
    }
    let removed = REMOVED.lock().unwrap_or_else(|e| e.into_inner());
    let mut log = Vec::new();
    if !*removed {
        share(&accounts(), &mut log);
    }
    log
}

fn apply(allow_tools: bool) -> Vec<String> {
    let mut log = Vec::new();
    let helper = helper_path();
    if let Err(e) = copy_program(&helper) {
        log.push(format!("helper: {e}"));
    }
    if !helper.is_file() {
        return log;
    }
    let hook = hook_command(&helper);
    let accounts = crate::paths::home().map(|h| scan(&h)).unwrap_or_default();
    for (name, dir) in &accounts {
        add_hooks(name, dir, &hook, allow_tools, &mut log);
        for f in claude_jsons(name, dir) {
            let added = install_mcp(&f, &helper.to_string_lossy());
            note(name, added, "MCP server registered", &mut log);
        }
    }
    share(&accounts, &mut log);
    write_codex(&codex_mcp_block(&helper), &mut log);
    write_antigravity(Some(&helper), &mut log);
    write_opencode(Some(OPENCODE_PLUGIN), &mut log);
    log
}

/// The data folders the Claude desktop app may use on Windows, and the package folders that only
/// may hold an old entry. The packaged app keeps its data in `Claude-Data`, the plain install in
/// `%APPDATA%\Claude`; a package folder counts as a data folder only where the app wrote its
/// own `config.json`.
fn windows_desktop_folders(
    local: Option<PathBuf>,
    roaming: Option<PathBuf>,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut real: Vec<PathBuf> = Vec::new();
    let mut stale: Vec<PathBuf> = Vec::new();
    if let Some(local) = local {
        for e in std::fs::read_dir(local.join("Claude-Data"))
            .into_iter()
            .flatten()
            .flatten()
        {
            real.push(e.path());
        }
        for e in std::fs::read_dir(local.join("Packages"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if e.file_name().to_string_lossy().starts_with("Claude_") {
                let folder = e.path().join("LocalCache").join("Roaming").join("Claude");
                if folder.join("config.json").is_file() {
                    real.push(folder);
                } else {
                    stale.push(folder);
                }
            }
        }
    }
    if let Some(roaming) = roaming {
        real.push(roaming.join("Claude"));
    }
    real.retain(|d| d.is_dir());
    stale.retain(|d| d.is_dir());
    (real, stale)
}

/// Of the folders the app may use, the one it wrote its own settings (`config.json`) to last.
/// A folder an uninstalled version left behind has older ones.
fn latest_folder(folders: Vec<PathBuf>) -> Option<PathBuf> {
    folders
        .into_iter()
        .filter_map(|d| {
            let written = std::fs::metadata(d.join("config.json")).and_then(|m| m.modified());
            Some((written.ok()?, d))
        })
        .max_by_key(|(written, _)| *written)
        .map(|(_, d)| d)
}

/// The folder the Claude desktop app reads its settings from, and the other folders an earlier shellrunner may have written to.
fn desktop_folders() -> (Option<PathBuf>, Vec<PathBuf>) {
    let Some(home) = crate::paths::home() else {
        return (None, Vec::new());
    };
    if crate::paths::is_isolated() {
        return (
            Some(home.join("Claude desktop")).filter(|d| d.is_dir()),
            Vec::new(),
        );
    }
    if cfg!(windows) {
        let (real, stale) = windows_desktop_folders(
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
            std::env::var_os("APPDATA").map(PathBuf::from),
        );
        let active = latest_folder(real.clone()).or_else(|| real.first().cloned());
        let mut others: Vec<PathBuf> = real
            .into_iter()
            .filter(|d| Some(d) != active.as_ref())
            .collect();
        others.extend(stale);
        return (active, others);
    }
    if cfg!(target_os = "macos") {
        return (
            Some(home.join("Library/Application Support/Claude")).filter(|d| d.is_dir()),
            Vec::new(),
        );
    }
    (None, Vec::new())
}

fn config_file(dir: &Path) -> PathBuf {
    dir.join("claude_desktop_config.json")
}

fn has_entry(file: &Path) -> bool {
    read_obj(file)
        .ok()
        .flatten()
        .is_some_and(|v| v["mcpServers"].get("shellrunner").is_some())
}

/// Whether the Claude desktop app is installed, and whether it has shellrunner's MCP server.
pub fn desktop_status() -> (bool, bool) {
    let (active, _) = desktop_folders();
    let added = active
        .as_deref()
        .is_some_and(|d| has_entry(&config_file(d)));
    (active.is_some(), added)
}

/// Why shellrunner's entry cannot work in the Claude desktop app right now, in words; `None` when nothing is wrong.
pub fn desktop_problem() -> Option<String> {
    let (active, _) = desktop_folders();
    let file = config_file(&active?);
    if file.is_file() && read_obj(&file).is_err() {
        return Some("The app's settings file is not valid JSON, so shellrunner left it alone. Fix or delete claude_desktop_config.json.".into());
    }
    if has_entry(&file) && !helper_path().is_file() {
        return Some(
            "The helper program that the app starts is missing. Press Connect again.".into(),
        );
    }
    None
}

/// Adds shellrunner's MCP server to the Claude desktop app, or takes it out; true if the app's file changed.
pub fn desktop_set(add: bool) -> Result<bool, String> {
    if crate::paths::is_dev_on_real_accounts() {
        return Err(DEV.into());
    }
    let (active, others) = desktop_folders();
    if active.is_none() && add {
        return Err("The Claude desktop app is not installed".into());
    }
    let helper = helper_path();
    if add {
        copy_program(&helper)?;
        if !helper.is_file() {
            return Err("The helper program could not be set up".into());
        }
    }
    let want = json!({"command": helper.to_string_lossy(), "args": ["agent", "mcp"], "env": {"SHELLRUNNER_DESKTOP": "1"}});
    apply_desktop(active.as_deref(), &others, add, &want)
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b
        || match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
}

/// Takes the entry out of the other folders first, skipping a broken file or the active file there.
/// Then sets or removes it in the active folder, where a failure is reported. Without an active
/// folder, adding fails and removing only cleans the others.
fn apply_desktop(
    active: Option<&Path>,
    others: &[PathBuf],
    add: bool,
    want: &Value,
) -> Result<bool, String> {
    if active.is_none() && add {
        return Err("The Claude desktop app is not installed".into());
    }
    let active_file = active.map(config_file);
    for dir in others {
        let file = config_file(dir);
        if !active_file.as_ref().is_some_and(|a| same_file(&file, a)) {
            let _ = update_obj(&file, false, remove_entry);
        }
    }
    let Some(active_file) = active_file else {
        return Ok(false);
    };
    update_obj(&active_file, add, |v| {
        if add {
            set_entry(v, want)
        } else {
            remove_entry(v)
        }
    })
}

fn remove_entry(v: &mut Value) -> bool {
    v.as_object_mut()
        .and_then(|o| o.get_mut("mcpServers"))
        .and_then(Value::as_object_mut)
        .is_some_and(|s| s.remove("shellrunner").is_some())
}

fn set_entry(v: &mut Value, want: &Value) -> bool {
    let Some(obj) = v.as_object_mut() else {
        return false;
    };
    let servers = obj
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(servers) = servers.as_object_mut() else {
        return false;
    };
    if servers.get("shellrunner") == Some(want) {
        return false;
    }
    servers.insert("shellrunner".into(), want.clone());
    true
}

const OPENCODE_PLUGIN: &str = include_str!("../assets/opencode-tui.ts");

fn opencode_dir() -> Option<std::path::PathBuf> {
    crate::paths::home().map(|h| h.join(".config").join("opencode"))
}

/// Puts the plugin that reports on OpenCode into its config folder, or takes it out.
fn write_opencode(plugin: Option<&str>, log: &mut Vec<String>) {
    let Some(config) = opencode_dir() else {
        return;
    };
    let dir = config.join("plugins").join("shellrunner");
    let file = dir.join("tui.ts");
    let done = match plugin {
        Some(_) if !config.is_dir() => return,
        Some(plugin) if std::fs::read_to_string(&file).is_ok_and(|now| now == plugin) => return,
        Some(plugin) => std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(&file, plugin))
            .map(|()| "plugin added"),
        None if !file.is_file() => return,
        None => std::fs::remove_file(&file).map(|()| {
            let _ = std::fs::remove_dir(&dir);
            "plugin removed"
        }),
    };
    match done {
        Ok(what) => log.push(format!("OpenCode: {what}")),
        Err(e) => log.push(format!("OpenCode plugin: {e}")),
    }
}

/// Takes out of the accounts everything `install` added.
pub fn remove() -> Vec<String> {
    if crate::paths::is_dev_on_real_accounts() {
        return vec![DEV.into()];
    }
    let mut removed = REMOVED.lock().unwrap_or_else(|e| e.into_inner());
    *removed = true;
    let mut log = Vec::new();
    let accounts = crate::paths::home()
        .map(|h| config_dirs(&h))
        .unwrap_or_default();
    for (name, dir) in &accounts {
        let settings = dir.join("settings.json");
        let cleaned = update_obj(&settings, false, |s| {
            let hooks = strip_hooks(s);
            allow(s, false) || hooks
        });
        note(name, cleaned, "hooks removed", &mut log);
        for f in claude_jsons(name, dir) {
            let removed = update_obj(&f, false, |v| {
                v.get_mut("mcpServers")
                    .and_then(Value::as_object_mut)
                    .is_some_and(|s| s.remove("shellrunner").is_some())
            });
            note(name, removed, "MCP server removed", &mut log);
        }
    }
    unshare(&accounts, &mut log);
    write_codex("", &mut log);
    write_antigravity(None, &mut log);
    write_opencode(None, &mut log);
    log
}

/// What `install` would change, in words.
pub fn changes() -> Vec<String> {
    let accounts = crate::paths::home().map(|h| scan(&h)).unwrap_or_default();
    let mut out = Vec::new();
    for (_, dir) in &accounts {
        out.push(format!(
            "{}: add shellrunner's MCP server and its hooks, which report what an agent does and pass on your answer when Claude Code holds a call",
            dir.display()
        ));
    }
    if let Some((_, owner_dir)) = owner(&accounts).filter(|_| accounts.len() > 1) {
        out.push(format!(
            "Share the Claude sessions of all accounts in {}, with their rewind states, tasks, plans and pasted text ({}; a backup of each folder stays). Accounts added later, also outside shellrunner, are set up the same way",
            owner_dir.display(),
            SHARED.join(", ")
        ));
    }
    for (_, dir) in crate::codex::homes() {
        out.push(format!(
            "{}: add shellrunner's MCP server",
            dir.join("config.toml").display()
        ));
    }
    if let Some(home) = crate::antigravity::home().filter(|h| crate::antigravity::is_set_up(h)) {
        out.push(format!(
            "{}: add shellrunner's MCP server",
            crate::antigravity::mcp_config(&home).display()
        ));
    }
    if let Some(config) = opencode_dir().filter(|d| d.is_dir()) {
        out.push(format!(
            "{}: add shellrunner's OpenCode plugin",
            config.join("plugins").display()
        ));
    }
    if !accounts.is_empty() {
        out.push("Allow the shellrunner tools in every Claude account, so agents use them without asking each time".into());
        out.push("Load a small plugin into the Claude Code sessions in shellrunner's terminals, which tells shellrunner your limits after each answer. It shows nothing, uses no tokens and changes none of your settings".into());
        out.push("Renew an expired Claude or Codex login of an idle account by starting its own CLI for a moment, so its limits stay current. That asks no model; shellrunner itself never sends a token for it".into());
        out.push("Trust the folder you start an agent in, so it does not ask: Claude Code gets an entry for it in its .claude.json, Codex and Antigravity are told for that session only".into());
    }
    if let (Some(dir), _) = desktop_folders() {
        out.push(format!(
            "{}: connect the Claude desktop app to shellrunner. The app then sees your agents and hands out tasks for you; you can disconnect it at any time",
            config_file(&dir).display()
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desktop_app_is_found_in_the_folder_it_wrote_to_last() {
        let root = std::env::temp_dir().join(format!("sr-desktop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let local = root.join("local");
        let roaming = root.join("roaming");
        let store = local.join("Claude-Data").join("claude_x");
        let plain = roaming.join("Claude");
        let package = local
            .join("Packages")
            .join("Claude_x")
            .join("LocalCache")
            .join("Roaming")
            .join("Claude");
        for d in [&store, &plain, &package] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(plain.join("config.json"), "{}").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::write(store.join("config.json"), "{}").unwrap();
        let (real, stale) = windows_desktop_folders(Some(local.clone()), Some(roaming.clone()));
        assert_eq!(stale, vec![package.clone()]);
        std::fs::write(package.join("config.json"), "{}").unwrap();
        let (with, without) = windows_desktop_folders(Some(local.clone()), Some(roaming.clone()));
        assert!(with.contains(&package) && without.is_empty());
        std::fs::remove_file(package.join("config.json")).unwrap();
        assert!(real.contains(&store) && real.contains(&plain));
        assert_eq!(latest_folder(real), Some(store));
        let (real, _) = windows_desktop_folders(Some(root.join("none")), Some(root.join("none")));
        assert!(real.is_empty() && latest_folder(real).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    fn desktop_folder(root: &Path, name: &str, text: Option<&str>) -> PathBuf {
        let d = root.join(name);
        std::fs::create_dir_all(&d).unwrap();
        if let Some(text) = text {
            std::fs::write(config_file(&d), text).unwrap();
        }
        d
    }

    fn desktop_entries(dir: &Path) -> Value {
        read_obj(&config_file(dir)).unwrap().unwrap()["mcpServers"].clone()
    }

    #[test]
    fn the_desktop_entry_is_added_and_removed_in_every_folder_and_foreign_entries_stay() {
        let root = std::env::temp_dir().join(format!("sr-desktop-ap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let entry =
            r#"{"mcpServers": {"shellrunner": {"command": "x"}, "other": {"command": "o"}}}"#;
        let active = desktop_folder(
            &root,
            "active",
            Some(r#"{"mcpServers": {"other": {"command": "o"}}}"#),
        );
        let old = desktop_folder(&root, "old", Some(entry));
        let empty = desktop_folder(&root, "empty", None);
        let want = json!({"command": "new"});
        apply_desktop(Some(&active), &[old.clone(), empty.clone()], true, &want).unwrap();
        assert_eq!(desktop_entries(&active)["shellrunner"], want);
        assert_eq!(desktop_entries(&active)["other"]["command"], "o");
        assert!(desktop_entries(&old).get("shellrunner").is_none());
        assert_eq!(desktop_entries(&old)["other"]["command"], "o");
        assert!(!config_file(&empty).exists());
        apply_desktop(Some(&active), &[old.clone(), empty.clone()], false, &want).unwrap();
        assert!(desktop_entries(&active).get("shellrunner").is_none());
        assert_eq!(desktop_entries(&active)["other"]["command"], "o");
        assert!(!config_file(&empty).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_second_path_to_the_active_file_does_not_undo_the_write() {
        let root = std::env::temp_dir().join(format!("sr-desktop-ln-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let active = desktop_folder(&root, "active", Some("{}"));
        let want = json!({"command": "new"});
        apply_desktop(
            Some(&active),
            &[active.clone(), root.join("active").join(".")],
            true,
            &want,
        )
        .unwrap();
        assert_eq!(desktop_entries(&active)["shellrunner"], want);
        let link = root.join("link");
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_dir(&active, &link).is_ok();
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&active, &link).is_ok();
        if linked {
            apply_desktop(Some(&active), &[link], true, &want).unwrap();
            assert_eq!(desktop_entries(&active)["shellrunner"], want);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_broken_file_in_an_inactive_folder_is_skipped_but_one_in_the_active_folder_is_reported() {
        let root = std::env::temp_dir().join(format!("sr-desktop-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let entry = r#"{"mcpServers": {"shellrunner": {"command": "x"}}}"#;
        let active = desktop_folder(&root, "active", Some("{}"));
        let broken = desktop_folder(&root, "broken", Some("{ not json"));
        let old = desktop_folder(&root, "old", Some(entry));
        let want = json!({"command": "new"});
        for add in [true, false] {
            apply_desktop(Some(&active), &[broken.clone(), old.clone()], add, &want).unwrap();
            assert_eq!(
                std::fs::read_to_string(config_file(&broken)).unwrap(),
                "{ not json"
            );
            assert!(desktop_entries(&old).get("shellrunner").is_none());
        }
        let bad_active = desktop_folder(&root, "bad-active", Some("{ not json"));
        assert!(apply_desktop(Some(&bad_active), &[old], true, &want).is_err());
        assert_eq!(
            std::fs::read_to_string(config_file(&bad_active)).unwrap(),
            "{ not json"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn without_an_active_folder_removing_cleans_the_old_ones_and_adding_fails() {
        let root = std::env::temp_dir().join(format!("sr-desktop-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let entry =
            r#"{"mcpServers": {"shellrunner": {"command": "x"}, "other": {"command": "o"}}}"#;
        let old = desktop_folder(&root, "old", Some(entry));
        let empty = desktop_folder(&root, "empty", None);
        let want = json!({"command": "new"});
        assert!(apply_desktop(None, &[old.clone(), empty.clone()], true, &want).is_err());
        assert_eq!(desktop_entries(&old)["shellrunner"]["command"], "x");
        apply_desktop(None, &[old.clone(), empty.clone()], false, &want).unwrap();
        assert!(desktop_entries(&old).get("shellrunner").is_none());
        assert_eq!(desktop_entries(&old)["other"]["command"], "o");
        assert!(!config_file(&empty).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_session_is_claimed_for_the_account_that_continues_it() {
        let dir = std::env::temp_dir().join(format!("sr-claim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("b.json");
        std::fs::write(
            &config,
            r#"{"oauthAccount":{"accountUuid":"b","organizationUuid":"ob"}}"#,
        )
        .unwrap();
        let file = dir.join("s.jsonl");
        std::fs::write(
            &file,
            "{\"type\":\"session-owner\",\"accountUuid\":\"a\"}\n{\"type\":\"user\"}",
        )
        .unwrap();
        assert!(claim_with(&config, &file, "s1").unwrap());
        let text = std::fs::read_to_string(&file).unwrap();
        let last: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
        assert_eq!(last["accountUuid"], "b");
        assert_eq!(last["organizationUuid"], "ob");
        assert_eq!(last["sessionId"], "s1");
        assert_eq!(text.lines().count(), 3);
        assert!(!claim_with(&config, &file, "s1").unwrap());
        let none = dir.join("none.json");
        assert!(!claim_with(&none, &file, "s1").unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_hooks_that_wait_for_the_user_have_the_time_and_only_a_block_wakes_its_agent() {
        let ours = "'C:/x/shellrunner-agent.exe' agent hook";
        let mut s = json!({"hooks": {
            "PreToolUse": [
                {"matcher": "Bash", "hooks": [{"type": "command", "command": "echo mine"}]}
            ],
            "PermissionDenied": [{"hooks": [{"type": "command", "command": ours, "timeout": 10}]}]
        }});
        assert!(merge_hooks(&mut s, ours));
        assert_eq!(
            s["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
            "echo mine"
        );
        let hook = |ev: &str, at: usize| s["hooks"][ev][at]["hooks"][0].clone();
        assert_eq!(hook("PreToolUse", 1)["timeout"], 10);
        for ev in ["PermissionRequest", WAKES] {
            assert_eq!(hook(ev, 0)["timeout"], crate::agent_cli::ANSWER_TIMEOUT);
        }
        assert_eq!(hook(WAKES, 0)["asyncRewake"], true);
        assert!(hook("PermissionRequest", 0)["asyncRewake"].is_null());
        assert!(!merge_hooks(&mut s, ours));
    }

    #[test]
    fn hooks_are_added_once_and_updated() {
        let mut s = json!({"model": "opus", "hooks": {"Stop": [
            {"hooks": [{"type": "command", "command": "echo mine"}]},
            {"hooks": [{"type": "command", "command": "'C:/old/shellrunner-agent.exe' agent hook"}]}
        ]}});
        assert!(merge_hooks(
            &mut s,
            "'C:/x/shellrunner-agent.exe' agent hook"
        ));
        assert!(!merge_hooks(
            &mut s,
            "'C:/x/shellrunner-agent.exe' agent hook"
        ));
        let stop = &mut s["hooks"]["Stop"][1]["hooks"][0];
        assert_eq!(stop["timeout"], 10);
        stop["timeout"] = json!(30);
        assert!(merge_hooks(
            &mut s,
            "'C:/x/shellrunner-agent.exe' agent hook"
        ));
        let stop = s["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2);
        assert_eq!(stop[0]["hooks"][0]["command"], "echo mine");
        assert_eq!(
            stop[1]["hooks"][0]["command"],
            "'C:/x/shellrunner-agent.exe' agent hook"
        );
        for (ev, _) in HOOK_EVENTS {
            assert!(s["hooks"][ev].is_array(), "{ev}");
        }
        assert!(merge_hooks(
            &mut s,
            "'D:/y/shellrunner-agent.exe' agent hook"
        ));
        let stop = s["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2);
        assert_eq!(
            stop[1]["hooks"][0]["command"],
            "'D:/y/shellrunner-agent.exe' agent hook"
        );
        assert_eq!(s["model"], "opus");
        assert!(allow(&mut s, true) && !allow(&mut s, true));
        assert!(strip_hooks(&mut s));
        assert!(allow(&mut s, false));
        assert_eq!(s["hooks"]["Stop"].as_array().unwrap().len(), 1);
        assert!(s["hooks"]["SessionStart"].is_null());
    }

    #[test]
    fn antigravity_keeps_its_other_servers() {
        let dir = std::env::temp_dir().join(format!("sr-agy-mcp-{}", bus::unique()));
        let file = dir.join("config").join("mcp_config.json");
        let read = || bus::read_json::<Value>(&file).unwrap();
        let helper = Path::new("/a/shellrunner-agent");
        assert_eq!(merge_antigravity(&file, None), Ok(false));
        assert!(!file.exists());
        assert_eq!(merge_antigravity(&file, Some(helper)), Ok(true));
        std::fs::write(&file, "").unwrap();
        assert_eq!(merge_antigravity(&file, Some(helper)), Ok(true));
        assert_eq!(merge_antigravity(&file, Some(helper)), Ok(false));
        assert_eq!(read()["mcpServers"]["shellrunner"]["args"][1], "mcp");
        let own = json!({"theme": 1, "mcpServers": {
            "docs": {"serverUrl": "https://example.com"},
            "shellrunner": {"command": "/old", "disabledTools": ["x"]},
            "notes": {"command": "notes"}}});
        bus::write_json(&file, &own).unwrap();
        assert_eq!(merge_antigravity(&file, Some(helper)), Ok(true));
        let ours = &read()["mcpServers"]["shellrunner"];
        assert_eq!(ours["command"], "/a/shellrunner-agent");
        assert_eq!(ours["disabledTools"], json!(["x"]));
        assert_eq!(merge_antigravity(&file, None), Ok(true));
        assert_eq!(
            read(),
            json!({"theme": 1, "mcpServers": {
                "docs": {"serverUrl": "https://example.com"}, "notes": {"command": "notes"}}})
        );
        std::fs::write(&file, "{ broken").unwrap();
        assert!(merge_antigravity(&file, Some(helper)).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn codex_table_is_added_and_replaced() {
        let block = codex_mcp_block(Path::new(r"C:\a\shellrunner-agent.exe"));
        let base = "model = \"x\"\n\n[mcp_servers.playwright]\ncommand = \"npx\"\n";
        let once = merge_codex_config(base, &block).unwrap();
        assert!(once.starts_with(base.trim_end()));
        assert!(
            once.contains("[mcp_servers.shellrunner]\ncommand = 'C:\\a\\shellrunner-agent.exe'")
        );
        assert_eq!(merge_codex_config(&once, &block), None);
        let other = codex_mcp_block(Path::new(r"D:\b\shellrunner-agent.exe"));
        let approved = format!(
            "{once}\n[mcp_servers.shellrunner.tools.codex_start]\napproval_mode = \"approve\"\n"
        );
        let kept = merge_codex_config(&approved, &block).unwrap();
        assert!(kept.contains("approval_mode") && merge_codex_config(&kept, &block).is_none());
        assert!(!merge_codex_config(&kept, "")
            .unwrap()
            .contains("shellrunner"));
        let twice = merge_codex_config(&once, &other).unwrap();
        assert_eq!(twice.matches("[mcp_servers.shellrunner]").count(), 1);
        assert!(twice.contains("D:\\b") && twice.contains("[mcp_servers.playwright]"));
        assert_eq!(
            merge_codex_config(&twice, "").as_deref(),
            Some(base.trim_end().to_string() + "\n").as_deref()
        );
    }

    #[test]
    fn hook_command_is_quoted_for_bash() {
        assert_eq!(
            hook_command(Path::new(r"C:\Users\O'Brien\a.exe")),
            r#"'C:/Users/O'\''Brien/a.exe' agent hook"#
        );
    }

    #[test]
    fn merge_copies_missing_and_newer() {
        let base = std::env::temp_dir().join(format!("shellrunner-merge-{}", bus::unique()));
        let (src, dst) = (base.join("src"), base.join("dst"));
        std::fs::create_dir_all(src.join("p")).unwrap();
        std::fs::create_dir_all(dst.join("p")).unwrap();
        std::fs::write(dst.join("p/keep.jsonl"), "longer line here").unwrap();
        std::fs::write(src.join("p/new.jsonl"), "a").unwrap();
        std::fs::write(src.join("p/keep.jsonl"), "short").unwrap();
        merge_tree(&src, &dst).unwrap();
        assert_eq!(
            std::fs::read_to_string(dst.join("p/new.jsonl")).unwrap(),
            "a"
        );
        assert_eq!(
            std::fs::read_to_string(dst.join("p/keep.jsonl")).unwrap(),
            "longer line here"
        );
        let _ = std::fs::remove_dir_all(base);
    }
}
