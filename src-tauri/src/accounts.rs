//! Claude-Accounts (je ein Config-Ordner ~/.claude, ~/.claude2, ~/.claude-xyz)
//! und deren Nutzungslimits (5 h / 7 Tage).
//!
//! Die Limits kommen vom selben Endpunkt, den Claude Code für /usage nutzt.
//! wmux liest den Access-Token nur aus `.credentials.json` und erneuert ihn nie:
//! das bleibt Claude Code überlassen, damit sich beide nicht den Refresh-Token wegrotieren.

use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    id: String,
    name: String,
    config_dir: String,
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
    dirs::home_dir().ok_or_else(|| "Benutzerordner nicht gefunden".into())
}

fn read_credentials(config_dir: &str) -> Result<Value, String> {
    let path = PathBuf::from(config_dir).join(".credentials.json");
    let text = std::fs::read_to_string(&path).map_err(|_| "Nicht angemeldet".to_string())?;
    serde_json::from_str(&text).map_err(|_| "Zugangsdaten unlesbar".to_string())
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

#[tauri::command]
pub fn home_dir() -> Result<String, String> {
    Ok(home()?.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn list_accounts() -> Result<Vec<Account>, String> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(home()?)
        .map_err(|e| e.to_string())?
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_cfg = name == ".claude"
            || name
                .strip_prefix(".claude")
                .map(|s| {
                    !s.is_empty()
                        && (s.starts_with('-')
                            || s.starts_with('_')
                            || s.chars().all(|c| c.is_ascii_digit()))
                })
                .unwrap_or(false);
        let path = entry.path();
        if !is_cfg || !path.join(".credentials.json").is_file() {
            continue;
        }
        let config_dir = path.to_string_lossy().into_owned();
        let subscription = read_credentials(&config_dir).ok().and_then(|v| {
            v["claudeAiOauth"]["subscriptionType"]
                .as_str()
                .map(str::to_owned)
        });
        out.push(Account {
            id: name.clone(),
            name: display_name(&name),
            is_default: name == ".claude",
            config_dir,
            subscription,
        });
    }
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
    let token = oauth["accessToken"].as_str().ok_or("Nicht angemeldet")?;

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    if oauth["expiresAt"].as_i64().is_some_and(|exp| exp < now_ms) {
        return Err("Token abgelaufen – claude einmal starten".into());
    }

    let resp = reqwest::Client::new()
        .get(USAGE_URL)
        .bearer_auth(token)
        .header("anthropic-beta", "oauth-2025-04-20")
        .header("User-Agent", "wmux")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|_| "Offline".to_string())?;

    match resp.status().as_u16() {
        200 => {}
        401 | 403 => return Err("Token abgelaufen – claude einmal starten".into()),
        429 => return Err("Zu viele Abfragen".into()),
        s => return Err(format!("Fehler {s}")),
    }

    let v: Value = resp.json().await.map_err(|e| e.to_string())?;
    Ok(Usage {
        five_hour: window(&v["five_hour"]),
        seven_day: window(&v["seven_day"]),
    })
}
