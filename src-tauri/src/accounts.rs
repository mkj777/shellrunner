//! Claude accounts (one config folder each: ~/.claude, ~/.claude2, ~/.claude-xyz), Codex accounts
//! (one CODEX_HOME each: ~/.codex, ~/.codex-xyz, see codex.rs) and their usage limits (5 h / 7 days).
//!
//! The limits come from the same endpoint Claude Code uses for /usage.
//! shellrunner only reads the access token from `.credentials.json` and never refreshes it:
//! that is left to Claude Code, so the two never rotate each other's refresh token away.

use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    id: String,
    name: String,
    /// claude or codex
    kind: &'static str,
    /// Where the folder lives: windows (user folder) or wsl (Linux home). Sessions are shared
    /// between the accounts of one home only.
    home: &'static str,
    /// Folder with the credentials (for the limits), as a Windows path
    config_dir: String,
    /// The same account in WSL as CLAUDE_CONFIG_DIR, e.g. /home/max/.claude2;
    /// logged in on Windows only: /mnt/c/Users/max/.claude2. None = Linux default (~/.claude)
    linux_config_dir: Option<String>,
    is_default: bool,
    subscription: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    utilization: Option<f64>,
    resets_at: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    five_hour: Option<UsageWindow>,
    seven_day: Option<UsageWindow>,
}

fn home() -> Result<PathBuf, String> {
    dirs::home_dir().ok_or_else(|| "User folder not found".into())
}

fn read_credentials(config_dir: &str) -> Result<Value, String> {
    let path = PathBuf::from(config_dir).join(".credentials.json");
    let text = std::fs::read_to_string(&path).map_err(|_| "Not logged in".to_string())?;
    serde_json::from_str(&text).map_err(|_| "Credentials unreadable".to_string())
}

fn display_name(dir_name: &str) -> String {
    let suffix = dir_name
        .trim_start_matches(".claude")
        .trim_start_matches(['-', '_']);
    if suffix.is_empty() {
        "Claude 1".into()
    } else {
        format!("Claude {suffix}")
    }
}

pub(crate) fn is_config_dir(name: &str) -> bool {
    name == ".claude"
        || name.strip_prefix(".claude").is_some_and(|s| {
            !s.is_empty()
                && (s.starts_with('-')
                    || s.starts_with('_')
                    || s.chars().all(|c| c.is_ascii_digit()))
        })
}

/// Config folders with credentials in a home folder: (folder name, path)
pub(crate) fn scan(home: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(home) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            (is_config_dir(&name) && path.join(".credentials.json").is_file())
                .then_some((name, path))
        })
        .collect()
}

/// Windows path as seen from WSL (drives under /mnt), e.g. C:\Users\max → /mnt/c/Users/max
pub(crate) fn drvfs_path(path: &Path) -> Option<String> {
    let s = path.to_str()?;
    let mut chars = s.chars();
    let drive = chars.next().filter(char::is_ascii_alphabetic)?;
    if chars.next() != Some(':') {
        return None;
    }
    Some(format!(
        "/mnt/{}{}",
        drive.to_ascii_lowercase(),
        chars.as_str().replace('\\', "/")
    ))
}

/// Accounts from the Windows home (preferred: Claude Code runs best in PowerShell 7 and Git Bash)
/// and accounts that only exist in the WSL home, then the Codex accounts.
/// `wsl_unc_home` is the Linux home as a Windows path, `wsl_home` the same folder as a Linux path.
/// Async, so reading over \\wsl.localhost does not block the main thread.
#[tauri::command]
pub async fn list_accounts(
    wsl_unc_home: Option<String>,
    wsl_home: Option<String>,
) -> Result<Vec<Account>, String> {
    let linux_home = wsl_home.filter(|h| h.starts_with('/'));
    // (folder name, Windows path, CLAUDE_CONFIG_DIR in WSL, home)
    let mut found: Vec<(String, PathBuf, Option<String>, &'static str)> = Vec::new();
    for (name, path) in scan(&home()?) {
        // In WSL the same folder via /mnt, so the terminal and the limits belong to one account
        let linux = linux_home.as_ref().and_then(|_| drvfs_path(&path));
        found.push((name, path, linux, "windows"));
    }
    if let Some(unc) = wsl_unc_home.as_deref().filter(|u| u.starts_with(r"\\")) {
        for (name, path) in scan(Path::new(unc)) {
            if found.iter().any(|(n, ..)| *n == name) {
                continue;
            }
            // ~/.claude is the default in WSL, so CLAUDE_CONFIG_DIR stays unset
            let linux = linux_home
                .as_ref()
                .filter(|_| name != ".claude")
                .map(|h| format!("{h}/{name}"));
            found.push((name, path, linux, "wsl"));
        }
    }

    let mut out: Vec<Account> = found
        .into_iter()
        .map(|(name, path, linux_config_dir, home)| {
            let config_dir = path.to_string_lossy().into_owned();
            let subscription = read_credentials(&config_dir).ok().and_then(|v| {
                v["claudeAiOauth"]["subscriptionType"]
                    .as_str()
                    .map(str::to_owned)
            });
            Account {
                linux_config_dir,
                name: display_name(&name),
                kind: "claude",
                home,
                is_default: name == ".claude",
                id: name,
                config_dir,
                subscription,
            }
        })
        .collect();
    out.sort_by(|a, b| b.is_default.cmp(&a.is_default).then(a.id.cmp(&b.id)));
    for (name, path) in crate::codex::homes() {
        out.push(Account {
            name: crate::bus::account_name(Some(&name)),
            kind: "codex",
            home: "windows",
            is_default: false,
            linux_config_dir: None,
            config_dir: path.to_string_lossy().into_owned(),
            subscription: None,
            id: name,
        });
    }
    Ok(out)
}

fn window(v: &Value) -> Option<UsageWindow> {
    if !v.is_object() {
        return None;
    }
    Some(UsageWindow {
        utilization: v["utilization"].as_f64(),
        resets_at: v["resets_at"].as_str().map(str::to_owned),
    })
}

#[tauri::command]
pub async fn fetch_usage(config_dir: String) -> Result<Usage, String> {
    let creds = read_credentials(&config_dir)?;
    let oauth = &creds["claudeAiOauth"];
    let token = oauth["accessToken"].as_str().ok_or("Not logged in")?;

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    if oauth["expiresAt"].as_i64().is_some_and(|exp| exp < now_ms) {
        return Err("Token expired – start claude once".into());
    }

    let resp = reqwest::Client::new()
        .get(USAGE_URL)
        .bearer_auth(token)
        .header("anthropic-beta", "oauth-2025-04-20")
        .header("User-Agent", "shellrunner")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|_| "Offline".to_string())?;

    match resp.status().as_u16() {
        200 => {}
        401 | 403 => return Err("Token expired – start claude once".into()),
        429 => return Err("Too many requests".into()),
        s => return Err(format!("Error {s}")),
    }

    let v: Value = resp.json().await.map_err(|e| e.to_string())?;
    Ok(Usage {
        five_hour: window(&v["five_hour"]),
        seven_day: window(&v["seven_day"]),
    })
}

/// Limits of a Codex account (CODEX_HOME), in the same shape as Claude's
#[tauri::command]
pub async fn fetch_codex_usage(config_dir: String) -> Result<Usage, String> {
    let [five, week] = crate::codex::fetch_usage(Path::new(&config_dir)).await?;
    let w = |x: Option<(f64, Option<String>)>| {
        x.map(|(utilization, resets_at)| UsageWindow {
            utilization: Some(utilization),
            resets_at,
        })
    };
    Ok(Usage {
        five_hour: w(five),
        seven_day: w(week),
    })
}

/// Limits as Claude Code last passed them to the statusline, if the statusline writes them
/// to `shellrunner-limits.json` in the config folder: `{"at": <unix seconds>, "rate_limits": {…}}`.
/// Costs no API request, so it can be read as often as needed.
#[tauri::command]
pub async fn read_statusline_limits(config_dir: String) -> Option<Value> {
    let text = std::fs::read_to_string(Path::new(&config_dir).join(STATUSLINE_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

const STATUSLINE_FILE: &str = "shellrunner-limits.json";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAccount {
    id: String,
    config_dir: String,
    linux_config_dir: Option<String>,
}

/// A name in lowercase letters, digits and dashes
pub(crate) fn slug(name: &str) -> Option<String> {
    let mut slug = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    (!slug.is_empty()).then(|| slug.to_string())
}

/// Folder name for a new Claude account: ".claude-" plus the name as a slug
fn folder_for(name: &str) -> Option<String> {
    slug(name).map(|s| format!(".claude-{s}"))
}

/// Creates the config folder for a new account in the Windows home. Claude Code fills it when
/// the user logs in with CLAUDE_CONFIG_DIR set to it, Codex with CODEX_HOME (`codex login`).
#[tauri::command]
pub async fn create_account(
    name: String,
    kind: Option<String>,
    wsl_home: Option<String>,
) -> Result<NewAccount, String> {
    let codex = kind.as_deref() == Some("codex");
    let id = if codex {
        crate::codex::folder_for(&name)
    } else {
        folder_for(&name)
    }
    .ok_or("Use letters or digits in the name")?;
    let dir = home()?.join(&id);
    let marker = if codex {
        "auth.json"
    } else {
        ".credentials.json"
    };
    if dir.join(marker).is_file() {
        return Err("An account with this name exists already".into());
    }
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let linux = wsl_home
        .filter(|h| h.starts_with('/') && !codex)
        .and_then(|_| drvfs_path(&dir));
    Ok(NewAccount {
        id,
        config_dir: dir.to_string_lossy().into_owned(),
        linux_config_dir: linux,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_folder_names() {
        assert_eq!(folder_for("Work").as_deref(), Some(".claude-work"));
        assert_eq!(
            folder_for("  My Team 2! ").as_deref(),
            Some(".claude-my-team-2")
        );
        assert!(is_config_dir(&folder_for("Work").unwrap()));
        assert_eq!(folder_for("!!"), None);
    }

    #[test]
    fn windows_paths_map_to_mnt() {
        assert_eq!(
            drvfs_path(Path::new(r"C:\Users\max\.claude3")).as_deref(),
            Some("/mnt/c/Users/max/.claude3")
        );
        assert_eq!(drvfs_path(Path::new(r"\\server\share")), None);
    }
}
