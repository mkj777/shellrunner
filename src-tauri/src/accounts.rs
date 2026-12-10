use serde_json::Value;
use std::path::{Path, PathBuf};

use crate::limits::Window;

const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
const STATUSLINE_FILE: &str = "shellrunner-limits.json";

#[derive(Clone, Debug)]
pub struct Account {
    pub id: String,
    pub kind: &'static str,
    pub config_dir: PathBuf,
    pub is_default: bool,
    pub subscription: Option<String>,
}

fn read_credentials(config_dir: &Path) -> Result<Value, String> {
    let path = config_dir.join(".credentials.json");
    let text = std::fs::read_to_string(path).map_err(|_| "Not logged in".to_string())?;
    serde_json::from_str(&text).map_err(|_| "Credentials unreadable".to_string())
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

/// All Claude config folders, logged in or not, the default one first.
pub(crate) fn config_dirs(home: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(home) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            (is_config_dir(&name) && path.is_dir()).then_some((name, path))
        })
        .collect();
    out.sort_by(|a, b| {
        (a.0 != ".claude")
            .cmp(&(b.0 != ".claude"))
            .then(a.0.cmp(&b.0))
    });
    out
}

/// The logged-in Claude accounts.
pub(crate) fn scan(home: &Path) -> Vec<(String, PathBuf)> {
    let mut out = config_dirs(home);
    out.retain(|(_, dir)| dir.join(".credentials.json").is_file());
    out
}

/// Every logged-in Claude and Codex account.
pub fn list() -> Vec<Account> {
    let Some(home) = crate::paths::home() else {
        return Vec::new();
    };
    let claude = scan(&home).into_iter().map(|(id, config_dir)| Account {
        subscription: read_credentials(&config_dir).ok().and_then(|v| {
            v["claudeAiOauth"]["subscriptionType"]
                .as_str()
                .map(str::to_owned)
        }),
        kind: "claude",
        is_default: id == ".claude",
        id,
        config_dir,
    });
    let codex = crate::codex::homes()
        .into_iter()
        .map(|(id, config_dir)| Account {
            kind: "codex",
            is_default: false,
            subscription: None,
            id,
            config_dir,
        });
    claude.chain(codex).collect()
}

fn url() -> String {
    std::env::var("SHELLRUNNER_USAGE_URL")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .unwrap_or_else(|| USAGE_URL.into())
}

fn window(v: &Value) -> Option<Window> {
    v.is_object().then(|| Window {
        utilization: v["utilization"].as_f64(),
        resets_at: v["resets_at"].as_str().map(str::to_owned),
    })
}

/// 5-hour and weekly window of a Claude account; the token is never refreshed.
pub async fn fetch_usage(config_dir: &Path) -> Result<[Option<Window>; 2], String> {
    let creds = read_credentials(config_dir)?;
    let oauth = &creds["claudeAiOauth"];
    let token = oauth["accessToken"].as_str().ok_or("Not logged in")?;

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    if oauth["expiresAt"].as_i64().is_some_and(|exp| exp < now_ms) {
        return Err("Token expired – start claude once".into());
    }

    let resp = reqwest::Client::new()
        .get(url())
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
    Ok([window(&v["five_hour"]), window(&v["seven_day"])])
}

/// Limits a statusline wrote into the account folder, with their time.
pub fn statusline(config_dir: &Path) -> Option<([Option<Window>; 2], f64)> {
    let text = std::fs::read_to_string(config_dir.join(STATUSLINE_FILE)).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let at = v["at"].as_f64()?;
    let one = |w: &Value| {
        Some(Window {
            utilization: Some(w["used_percentage"].as_f64()?),
            resets_at: w["resets_at"].as_i64().map(crate::codex::iso),
        })
    };
    let limits = v.get("rate_limits")?;
    Some(([one(&limits["five_hour"]), one(&limits["seven_day"])], at))
}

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

fn folder_for(name: &str) -> Option<String> {
    slug(name).map(|s| format!(".claude-{s}"))
}

/// Creates the folder of a new account; returns its id.
pub fn create(name: &str, codex: bool) -> Result<String, String> {
    let id = if codex {
        crate::codex::folder_for(name)
    } else {
        folder_for(name)
    }
    .ok_or("Use letters or digits in the name")?;
    let dir = crate::paths::home()
        .ok_or("User folder not found")?
        .join(&id);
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
    Ok(id)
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
}
