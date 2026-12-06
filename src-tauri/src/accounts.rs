//! Claude-Accounts (je ein Config-Ordner ~/.claude, ~/.claude2, ~/.claude-xyz)
//! und deren Nutzungslimits (5 h / 7 Tage).
//!
//! Die Limits kommen vom selben Endpunkt, den Claude Code für /usage nutzt.
//! wmux liest den Access-Token nur aus `.credentials.json` und erneuert ihn nie:
//! das bleibt Claude Code überlassen, damit sich beide nicht den Refresh-Token wegrotieren.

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
    /// Ordner mit den Zugangsdaten (für die Limits), aus Windows-Sicht
    config_dir: String,
    /// Derselbe Account in WSL als CLAUDE_CONFIG_DIR, z. B. /home/max/.claude2;
    /// nur unter Windows angemeldet: /mnt/c/Users/max/.claude2. None = Linux-Standard (~/.claude)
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

fn is_config_dir(name: &str) -> bool {
    name == ".claude"
        || name.strip_prefix(".claude").is_some_and(|s| {
            !s.is_empty()
                && (s.starts_with('-')
                    || s.starts_with('_')
                    || s.chars().all(|c| c.is_ascii_digit()))
        })
}

/// Config-Ordner mit Zugangsdaten in einem Home-Verzeichnis: (Ordnername, Pfad)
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

/// Windows-Pfad aus WSL-Sicht (Laufwerke unter /mnt), z. B. C:\Users\max → /mnt/c/Users/max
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

/// Accounts aus dem WSL-Home (bevorzugt, dort läuft Claude) und dem Windows-Home.
/// `wsl_unc_home` ist das Linux-Home aus Windows-Sicht, `wsl_home` derselbe Ordner als Linux-Pfad.
/// Async, damit das Lesen über \\wsl.localhost nicht den Hauptthread blockiert.
#[tauri::command]
pub async fn list_accounts(
    wsl_unc_home: Option<String>,
    wsl_home: Option<String>,
) -> Result<Vec<Account>, String> {
    let linux_home = wsl_home.filter(|h| h.starts_with('/'));
    // (Ordnername, Pfad aus Windows-Sicht, CLAUDE_CONFIG_DIR in WSL)
    let mut found: Vec<(String, PathBuf, Option<String>)> = Vec::new();
    if let Some(unc) = wsl_unc_home.as_deref().filter(|u| u.starts_with(r"\\")) {
        for (name, path) in scan(Path::new(unc)) {
            // ~/.claude ist in WSL der Standard, dafür bleibt CLAUDE_CONFIG_DIR leer
            let linux = linux_home
                .as_ref()
                .filter(|_| name != ".claude")
                .map(|h| format!("{h}/{name}"));
            found.push((name, path, linux));
        }
    }
    for (name, path) in scan(&home()?) {
        if !found.iter().any(|(n, ..)| *n == name) {
            // Nur unter Windows angemeldet: WSL nutzt denselben Ordner über /mnt,
            // damit Terminal und Limits zum selben Account gehören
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_paths_map_to_mnt() {
        assert_eq!(
            drvfs_path(Path::new(r"C:\Users\max\.claude3")).as_deref(),
            Some("/mnt/c/Users/max/.claude3")
        );
        assert_eq!(drvfs_path(Path::new(r"\\server\share")), None);
    }
}
