//! Claude accounts (one config folder each: ~/.claude, ~/.claude2, ~/.claude-xyz)
//! and their usage limits (5 h / 7 days).
//!
//! The limits come from the same endpoint Claude Code uses for /usage.
//! winmux only reads the access token from `.credentials.json` and never refreshes it:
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

fn is_config_dir(name: &str) -> bool {
    name == ".claude"
        || name.strip_prefix(".claude").is_some_and(|s| {
            !s.is_empty()
                && (s.starts_with('-')
                    || s.starts_with('_')
                    || s.chars().all(|c| c.is_ascii_digit()))
        })
}

/// Config folders with credentials in a home folder: (folder name, path)
fn scan(home: &Path) -> Vec<(String, PathBuf)> {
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
fn drvfs_path(path: &Path) -> Option<String> {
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

/// Accounts from the WSL home (preferred, Claude runs there) and the Windows home.
/// `wsl_unc_home` is the Linux home as a Windows path, `wsl_home` the same folder as a Linux path.
/// Async, so reading over \\wsl.localhost does not block the main thread.
#[tauri::command]
pub async fn list_accounts(
    wsl_unc_home: Option<String>,
    wsl_home: Option<String>,
) -> Result<Vec<Account>, String> {
    let linux_home = wsl_home.filter(|h| h.starts_with('/'));
    // (folder name, Windows path, CLAUDE_CONFIG_DIR in WSL)
    let mut found: Vec<(String, PathBuf, Option<String>)> = Vec::new();
    if let Some(unc) = wsl_unc_home.as_deref().filter(|u| u.starts_with(r"\\")) {
        for (name, path) in scan(Path::new(unc)) {
            // ~/.claude is the default in WSL, so CLAUDE_CONFIG_DIR stays unset
            let linux = linux_home
                .as_ref()
                .filter(|_| name != ".claude")
                .map(|h| format!("{h}/{name}"));
            found.push((name, path, linux));
        }
    }
    for (name, path) in scan(&home()?) {
        if !found.iter().any(|(n, ..)| *n == name) {
            // Logged in on Windows only: WSL uses the same folder via /mnt,
            // so the terminal and the limits belong to the same account
            let linux = linux_home.as_ref().and_then(|_| drvfs_path(&path));
            found.push((name, path, linux));
        }
    }

    let mut out: Vec<Account> = found
        .into_iter()
        .map(|(name, path, linux_config_dir)| {
            let config_dir = path.to_string_lossy().into_owned();
            let subscription = read_credentials(&config_dir).ok().and_then(|v| {
                v["claudeAiOauth"]["subscriptionType"]
                    .as_str()
                    .map(str::to_owned)
            });
            Account {
                linux_config_dir,
                name: display_name(&name),
                is_default: name == ".claude",
                id: name,
                config_dir,
                subscription,
            }
        })
        .collect();
    out.sort_by(|a, b| b.is_default.cmp(&a.is_default).then(a.id.cmp(&b.id)));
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
        .header("User-Agent", "winmux")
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

/// Limits as Claude Code last passed them to the statusline, if the statusline writes them
/// to `winmux-limits.json` in the config folder: `{"at": <unix seconds>, "rate_limits": {…}}`.
/// Costs no API request, so it can be read as often as needed.
/// If both file names exist, the newer content (higher `at`) wins, so a stale file left over
/// under one name never hides a fresh one under the other.
#[tauri::command]
pub async fn read_statusline_limits(config_dir: String) -> Option<Value> {
    let dir = Path::new(&config_dir);
    STATUSLINE_FILES
        .iter()
        .filter_map(|f| std::fs::read_to_string(dir.join(f)).ok())
        .filter_map(|text| serde_json::from_str::<Value>(&text).ok())
        .max_by(|a, b| at(a).total_cmp(&at(b)))
}

fn at(v: &Value) -> f64 {
    v.get("at").and_then(Value::as_f64).unwrap_or(0.0)
}

/// The second name is from before the rename to winmux, so older statuslines keep working
const STATUSLINE_FILES: [&str; 2] = ["winmux-limits.json", "wslmux-limits.json"];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAccount {
    id: String,
    config_dir: String,
    linux_config_dir: Option<String>,
}

/// Folder name for a new account: ".claude-" plus the name in lowercase letters, digits and dashes
fn folder_for(name: &str) -> Option<String> {
    let mut slug = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    (!slug.is_empty()).then(|| format!(".claude-{slug}"))
}

/// Creates the config folder for a new account (in WSL when available, otherwise in the
/// Windows home). Claude Code fills it when the user logs in with CLAUDE_CONFIG_DIR set to it.
#[tauri::command]
pub async fn create_account(
    name: String,
    wsl_unc_home: Option<String>,
    wsl_home: Option<String>,
) -> Result<NewAccount, String> {
    let id = folder_for(&name).ok_or("Use letters or digits in the name")?;
    let linux_home = wsl_home.filter(|h| h.starts_with('/'));
    let (base, linux) = match (wsl_unc_home.filter(|u| u.starts_with(r"\\")), &linux_home) {
        (Some(unc), Some(h)) => (PathBuf::from(unc), Some(format!("{h}/{id}"))),
        _ => {
            let home = home()?;
            let linux = linux_home
                .as_ref()
                .and_then(|_| drvfs_path(&home.join(&id)));
            (home, linux)
        }
    };
    let dir = base.join(&id);
    if dir.join(".credentials.json").is_file() {
        return Err("An account with this name exists already".into());
    }
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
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
