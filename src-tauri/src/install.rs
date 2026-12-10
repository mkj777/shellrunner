//! Sets up every Claude account for agents in shellrunner, on every start (only what is missing or out
//! of date is written):
//!
//! - copies shellrunner's own exe to `%LOCALAPPDATA%\shellrunner-agents\agent\shellrunner-agent.exe`, so hooks and MCP
//!   servers never lock the installed app (an update could not replace it otherwise). A running
//!   old copy is renamed out of the way, which Windows allows.
//! - adds the hook to `settings.json` (SessionStart, UserPromptSubmit, Stop, StopFailure,
//!   SessionEnd). Claude Code runs hooks in Git Bash on Windows and in bash in WSL; the command
//!   picks the right spelling of the helper's path, so an account folder works from both.
//! - registers the MCP server `shellrunner` in the account's `.claude.json`.
//! - gives all accounts of a home one `projects` folder (the default account's), so every account
//!   can resume every session: a junction on Windows, a symlink in WSL. Sessions the account had
//!   are merged in first; its old folder stays as `projects.shellrunner-backup`.

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

use crate::accounts::{drvfs_path, scan};
use crate::bus;

const HOOK_EVENTS: [&str; 5] = [
    "SessionStart",
    "UserPromptSubmit",
    "Stop",
    "StopFailure",
    "SessionEnd",
];

pub fn helper_path() -> PathBuf {
    bus::app_dir().join("agent").join("shellrunner-agent.exe")
}

/// Copies the running exe to the helper path unless it is already identical
fn install_helper() -> Result<PathBuf, String> {
    let target = helper_path();
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if me == target {
        return Ok(target);
    }
    let dir = target.parent().ok_or("No folder")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // Old copies that no hook or MCP server runs any more
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.path().extension().is_some_and(|x| x == "old") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let mine = std::fs::read(&me).map_err(|e| e.to_string())?;
    if std::fs::read(&target).is_ok_and(|t| t == mine) {
        return Ok(target);
    }
    if target.exists() {
        // A running exe cannot be overwritten, but it can be renamed
        let old = dir.join(format!("shellrunner-agent-{}.old", bus::unique()));
        std::fs::rename(&target, &old).map_err(|e| format!("helper busy: {e}"))?;
    }
    let tmp = target.with_extension("exe.tmp");
    std::fs::write(&tmp, &mine).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
    Ok(target)
}

/// Hook command for bash: the /mnt path in WSL, the Windows path in Git Bash
pub fn hook_command(helper: &Path) -> String {
    // Single quotes for bash; a ' in the path (C:\Users\O'Brien) ends and reopens them
    let q = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    let win = q(&helper.to_string_lossy().replace('\\', "/"));
    match drvfs_path(helper) {
        Some(mnt) => format!("p={}; [ -x \"$p\" ] || p={win}; \"$p\" agent hook", q(&mnt)),
        None => format!("{win} agent hook"),
    }
}

fn is_ours(command: &str) -> bool {
    command.contains("shellrunner-agent") || command.contains(".config/shellrunner/agent.py")
}

/// Adds or updates shellrunner's hook for every event; returns whether anything changed
pub fn merge_hooks(settings: &mut Value, command: &str) -> bool {
    let Some(obj) = settings.as_object_mut() else {
        return false;
    };
    let hooks = obj.entry("hooks").or_insert_with(|| json!({}));
    let Some(hooks) = hooks.as_object_mut() else {
        return false;
    };
    let mut changed = false;
    for ev in HOOK_EVENTS {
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
                // Keep exactly one current entry of ours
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
        if !found {
            groups.push(json!({"hooks": [{"type": "command", "command": command, "timeout": 10}]}));
            changed = true;
        }
    }
    changed
}

fn read_obj(path: &Path) -> Result<Option<Value>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}'))
            .ok()
            .filter(Value::is_object)
            .map(Some)
            // Never overwrite a file we cannot read
            .ok_or_else(|| format!("{} is not valid JSON, left alone", path.display())),
        Err(_) => Ok(None),
    }
}

fn modified(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Reads a JSON object, lets `change` edit it and writes it back if it changed. A symlinked file
/// (dotfiles) is written through the link. If someone else (Claude Code) wrote the file in
/// between, it is read again, so their change is not lost.
fn update_obj(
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
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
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

fn install_hooks(config_dir: &Path, command: &str) -> Result<bool, String> {
    update_obj(&config_dir.join("settings.json"), true, |s| {
        merge_hooks(s, command)
    })
}

/// Registers the MCP server in a .claude.json (only if the file exists: Claude Code creates it on
/// the first start, and a file with nothing but our entry could skip its first-run setup)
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

/// The `[mcp_servers.shellrunner]` table for Codex. Codex passes MCP servers only some variables, so
/// the pane's id and the bus are listed in env_vars.
pub fn codex_mcp_block(helper: &Path) -> String {
    let exe = helper.to_string_lossy().replace('\'', "");
    format!(
        "[mcp_servers.shellrunner]\ncommand = '{exe}'\nargs = [\"agent\", \"mcp\"]\nenv_vars = [\"SHELLRUNNER_PANE\", \"SHELLRUNNER_BUS\", \"WSL_DISTRO_NAME\", \"CODEX_HOME\"]\n"
    )
}

/// Puts shellrunner's table into a Codex config.toml, replacing an older one; None if unchanged
pub fn merge_codex_config(toml: &str, block: &str) -> Option<String> {
    let mut out: Vec<&str> = Vec::new();
    let mut skipping = false;
    for line in toml.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            skipping =
                t == "[mcp_servers.shellrunner]" || t.starts_with("[mcp_servers.shellrunner.");
        }
        if !skipping {
            out.push(line);
        }
    }
    let mut kept = out.join("\n");
    while kept.ends_with('\n') {
        kept.pop();
    }
    let merged = if kept.is_empty() {
        block.to_string()
    } else {
        format!("{kept}\n\n{block}")
    };
    let normalized = toml.replace("\r\n", "\n");
    (merged.trim_end() != normalized.trim_end()).then_some(merged)
}

fn install_codex(helper: &Path, log: &mut Vec<String>) {
    let block = codex_mcp_block(helper);
    for (name, dir) in crate::codex::homes() {
        let path = dir.join("config.toml");
        let current = std::fs::read_to_string(&path).unwrap_or_default();
        let Some(merged) = merge_codex_config(&current, &block) else {
            continue;
        };
        let tmp = path.with_extension(format!("shellrunner-{}.tmp", bus::unique()));
        let res = std::fs::write(&tmp, merged).and_then(|_| std::fs::rename(&tmp, &path));
        match res {
            Ok(()) => log.push(format!("{name}: MCP server registered in config.toml")),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                log.push(format!("{name}: config.toml: {e}"));
            }
        }
    }
}

/// Copies what `dst` lacks, and files that are newer and not shorter there (transcripts only grow)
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
    // Junctions count as symlinks here too
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

fn junction(link: &Path, target: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new(crate::shells::cmd());
    cmd.arg("/C").arg("mklink").arg("/J").arg(link).arg(target);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// The account whose projects folder all others share: .claude if there, else the first
fn owner(accounts: &[(String, PathBuf)]) -> Option<&(String, PathBuf)> {
    accounts
        .iter()
        .find(|(n, _)| n == ".claude")
        .or_else(|| accounts.first())
}

fn share_projects_windows(accounts: &[(String, PathBuf)], log: &mut Vec<String>) {
    let Some((_, owner_dir)) = owner(accounts) else {
        return;
    };
    if accounts.len() < 2 {
        return;
    }
    let shared = owner_dir.join("projects");
    if std::fs::create_dir_all(&shared).is_err() {
        return;
    }
    for (name, dir) in accounts {
        let p = dir.join("projects");
        if dir == owner_dir || is_link(&p) {
            continue;
        }
        if p.is_dir() {
            // Move it away first: a Claude still writing to it fails the rename (and is retried
            // next start) instead of writing lines that would miss the merged copy
            let mut backup = dir.join("projects.shellrunner-backup");
            if backup.exists() {
                backup = dir.join(format!("projects.shellrunner-backup-{}", bus::unique()));
            }
            if let Err(e) = std::fs::rename(&p, &backup) {
                log.push(format!("{name}: projects folder busy: {e}"));
                continue;
            }
            if let Err(e) = merge_tree(&backup, &shared) {
                log.push(format!("{name}: could not merge sessions: {e}"));
                let _ = std::fs::rename(&backup, &p);
                continue;
            }
        }
        match junction(&p, &shared) {
            Ok(()) => log.push(format!("{name}: shares sessions with {}", shared.display())),
            Err(e) => log.push(format!("{name}: could not link projects: {e}")),
        }
    }
}

/// The same in WSL, with a symlink; runs as a shell script in the distro
const SHARE_WSL: &str = r#"shared="$1"; shift
mkdir -p "$shared" || exit 1
for p in "$@"; do
  [ -L "$p" ] && continue
  if [ -d "$p" ]; then
    b="$p.shellrunner-backup"; [ -e "$b" ] && b="$b-$(date +%Y%m%d%H%M%S)"
    mv "$p" "$b" || continue
    cp -ru "$b/." "$shared/" || { mv "$b" "$p"; continue; }
  fi
  ln -s "$shared" "$p" && echo "linked $p"
done"#;

pub struct WslHome {
    pub distro: String,
    /// Linux home as a Windows path (\\wsl.localhost\…)
    pub unc_home: PathBuf,
    /// The same as a Linux path
    pub home: String,
}

fn install_account(
    label: &str,
    config_dir: &Path,
    claude_jsons: &[PathBuf],
    hook: &str,
    mcp_command: &str,
    log: &mut Vec<String>,
) {
    match install_hooks(config_dir, hook) {
        Ok(true) => log.push(format!("{label}: hooks added")),
        Ok(false) => {}
        Err(e) => log.push(format!("{label}: {e}")),
    }
    for f in claude_jsons {
        match install_mcp(f, mcp_command) {
            Ok(true) => log.push(format!("{label}: MCP server registered in {}", f.display())),
            Ok(false) => {}
            Err(e) => log.push(format!("{label}: {e}")),
        }
    }
}

/// Sets up all accounts; returns what it did, for the log
pub fn install(wsl: Option<WslHome>) -> Vec<String> {
    let mut log = Vec::new();
    let helper = match install_helper() {
        Ok(h) => h,
        Err(e) => {
            log.push(format!("helper: {e}"));
            helper_path()
        }
    };
    if !helper.is_file() {
        return log;
    }
    let hook = hook_command(&helper);

    if let Some(home) = dirs::home_dir() {
        let accounts = scan(&home);
        for (name, dir) in &accounts {
            // The default account keeps its global config in ~/.claude.json; with
            // CLAUDE_CONFIG_DIR set to it, in the folder itself
            let mut jsons = vec![dir.join(".claude.json")];
            if name == ".claude" {
                jsons.push(home.join(".claude.json"));
            }
            install_account(
                name,
                dir,
                &jsons,
                &hook,
                &helper.to_string_lossy(),
                &mut log,
            );
        }
        share_projects_windows(&accounts, &mut log);
    }
    install_codex(&helper, &mut log);

    if let Some(w) = wsl.filter(|w| crate::pty::valid_distro(&w.distro)) {
        let accounts = scan(&w.unc_home);
        let Some(mnt) = drvfs_path(&helper) else {
            return log;
        };
        for (name, dir) in &accounts {
            let mut jsons = vec![dir.join(".claude.json")];
            if name == ".claude" {
                jsons.push(w.unc_home.join(".claude.json"));
            }
            install_account(&format!("WSL {name}"), dir, &jsons, &hook, &mnt, &mut log);
        }
        if accounts.len() >= 2 {
            if let Some((owner_name, _)) = owner(&accounts) {
                let mut args: Vec<String> = vec![
                    "-d".into(),
                    w.distro.clone(),
                    "--exec".into(),
                    "sh".into(),
                    "-c".into(),
                    SHARE_WSL.into(),
                    "shellrunner".into(),
                    format!("{}/{owner_name}/projects", w.home),
                ];
                args.extend(
                    accounts
                        .iter()
                        .filter(|(n, _)| n != owner_name)
                        .map(|(n, _)| format!("{}/{n}/projects", w.home)),
                );
                let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                if let Ok(out) = crate::wsl::wsl(&refs) {
                    for l in String::from_utf8_lossy(&out.stdout).lines() {
                        log.push(format!("WSL: {l}"));
                    }
                }
            }
        }
    }
    log
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hooks_are_added_once_and_updated() {
        let mut s = json!({"model": "opus", "hooks": {"Stop": [
            {"hooks": [{"type": "command", "command": "echo mine"}]},
            {"hooks": [{"type": "command", "command": "python3 /home/m/.config/shellrunner/agent.py hook"}]}
        ]}});
        assert!(merge_hooks(
            &mut s,
            "'C:/x/shellrunner-agent.exe' agent hook"
        ));
        assert!(!merge_hooks(
            &mut s,
            "'C:/x/shellrunner-agent.exe' agent hook"
        ));
        let stop = s["hooks"]["Stop"].as_array().unwrap();
        // The user's hook stays, the old python hook is gone, ours is there once
        assert_eq!(stop.len(), 2);
        assert_eq!(stop[0]["hooks"][0]["command"], "echo mine");
        assert_eq!(
            stop[1]["hooks"][0]["command"],
            "'C:/x/shellrunner-agent.exe' agent hook"
        );
        for ev in HOOK_EVENTS {
            assert!(s["hooks"][ev].is_array(), "{ev}");
        }
        // A new helper path replaces the old entry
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
        // A new helper path replaces the table, the rest stays
        let other = codex_mcp_block(Path::new(r"D:\b\shellrunner-agent.exe"));
        let twice = merge_codex_config(&once, &other).unwrap();
        assert_eq!(twice.matches("[mcp_servers.shellrunner]").count(), 1);
        assert!(twice.contains("D:\\b") && twice.contains("[mcp_servers.playwright]"));
    }

    #[test]
    fn hook_command_works_in_both_bashes() {
        let c = hook_command(Path::new(
            r"C:\Users\max\AppData\Local\shellrunner\agent\shellrunner-agent.exe",
        ));
        assert_eq!(
            c,
            "p='/mnt/c/Users/max/AppData/Local/shellrunner/agent/shellrunner-agent.exe'; [ -x \"$p\" ] || p='C:/Users/max/AppData/Local/shellrunner/agent/shellrunner-agent.exe'; \"$p\" agent hook"
        );
        let c = hook_command(Path::new(r"C:\Users\O'Brien\a.exe"));
        assert_eq!(
            c,
            r#"p='/mnt/c/Users/O'\''Brien/a.exe'; [ -x "$p" ] || p='C:/Users/O'\''Brien/a.exe'; "$p" agent hook"#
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
