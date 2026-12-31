use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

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
    /// The same on every computer with this login; `None` if the login does not say whose it is.
    pub owner: Option<String>,
}

/// A name for a login that tells nothing about it.
pub(crate) fn owner(kind: &str, account: &str, organization: &str) -> Option<String> {
    use sha2::{Digest, Sha256};
    if account.is_empty() || organization.is_empty() {
        return None;
    }
    let hash = Sha256::digest(format!(
        "shellrunner-limits\n{kind}\n{account}\n{organization}"
    ));
    Some(hash.iter().map(|b| format!("{b:02x}")).collect())
}

/// Whose login the credentials are; they name it next to the token.
fn owner_of(credentials: &Value) -> Option<String> {
    let oauth = &credentials["claudeAiOauth"];
    owner(
        "claude",
        oauth["accountUuid"].as_str()?,
        oauth["organizationUuid"].as_str()?,
    )
}

fn read_credentials(config_dir: &Path) -> Result<Value, String> {
    let path = config_dir.join(".credentials.json");
    let text = std::fs::read_to_string(path)
        .ok()
        .or_else(|| keychain(config_dir, true))
        .ok_or("Not logged in")?;
    serde_json::from_str(&text).map_err(|_| "Credentials unreadable".to_string())
}

pub(crate) fn logged_in(config_dir: &Path) -> bool {
    config_dir.join(".credentials.json").is_file() || in_keychain(config_dir)
}

/// Whether the Keychain has a login for this folder, cached 10 s when not and 60 s when so.
fn in_keychain(config_dir: &Path) -> bool {
    static SEEN: LazyLock<Mutex<HashMap<PathBuf, (bool, Instant)>>> = LazyLock::new(Mutex::default);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&(found, at)) = seen.get(config_dir) {
        if at.elapsed() < Duration::from_secs(if found { 60 } else { 10 }) {
            return found;
        }
    }
    let found = keychain(config_dir, false).is_some();
    seen.insert(config_dir.to_path_buf(), (found, Instant::now()));
    found
}

/// The Keychain entry Claude Code uses: suffixed by a hash of every folder but `~/.claude`.
#[cfg(target_os = "macos")]
fn keychain_service(config_dir: &Path) -> String {
    use sha2::{Digest, Sha256};

    let name = "Claude Code-credentials";
    if dirs::home_dir().is_some_and(|h| h.join(".claude") == config_dir) {
        return name.into();
    }
    let hash = Sha256::digest(config_dir.as_os_str().as_encoded_bytes());
    let suffix: String = hash.iter().take(4).map(|b| format!("{b:02x}")).collect();
    format!("{name}-{suffix}")
}

/// The stored login, or an empty text if `secret` is off and there is one.
#[cfg(target_os = "macos")]
fn keychain(config_dir: &Path, secret: bool) -> Option<String> {
    let mut command = crate::proc::command("/usr/bin/security");
    command.args(["find-generic-password", "-s", &keychain_service(config_dir)]);
    if secret {
        command.arg("-w");
    }
    let out = command.output().ok().filter(|o| o.status.success())?;
    if !secret {
        return Some(String::new());
    }
    String::from_utf8(out.stdout).ok()
}

#[cfg(not(target_os = "macos"))]
fn keychain(_: &Path, _: bool) -> Option<String> {
    None
}

/// What an account's login says besides the token.
#[derive(Clone, Default)]
struct Login {
    subscription: Option<String>,
    tier: Option<String>,
    owner: Option<String>,
}

struct Known {
    login: Login,
    at: Instant,
    changed: Option<SystemTime>,
}

static KNOWN: LazyLock<Mutex<HashMap<PathBuf, Known>>> = LazyLock::new(Mutex::default);

/// When the file with the login last changed; `None` for one in the Keychain.
fn changed(config_dir: &Path) -> Option<SystemTime> {
    let file = std::fs::metadata(config_dir.join(".credentials.json")).ok()?;
    file.modified().ok()
}

/// Reads the credentials and remembers whose they are.
fn read_login(config_dir: &Path) -> Result<(Value, Login), String> {
    let changed = changed(config_dir);
    let credentials = read_credentials(config_dir)?;
    let login = Login {
        subscription: credentials["claudeAiOauth"]["subscriptionType"]
            .as_str()
            .map(str::to_owned),
        tier: credentials["claudeAiOauth"]["rateLimitTier"]
            .as_str()
            .map(str::to_owned),
        owner: owner_of(&credentials),
    };
    let known = Known {
        login: login.clone(),
        at: Instant::now(),
        changed,
    };
    let mut all = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    all.insert(config_dir.to_path_buf(), known);
    Ok((credentials, login))
}

/// The login of an account, read again when its file changed and every 5 minutes.
fn login(config_dir: &Path) -> Login {
    let changed = changed(config_dir);
    {
        let all = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        let last = all.get(config_dir);
        if let Some(known) =
            last.filter(|k| k.changed == changed && k.at.elapsed() < Duration::from_secs(300))
        {
            return known.login.clone();
        }
    }
    read_login(config_dir).map(|l| l.1).unwrap_or_default()
}

/// The plan of an account as the model overview names it: the two Team seats differ only in tier.
pub(crate) fn plan(config_dir: &Path) -> Option<String> {
    let login = login(config_dir);
    match (login.subscription.as_deref(), login.tier.as_deref()) {
        (Some("team"), Some("default_claude_max_5x")) => Some("team-premium".into()),
        _ => login.subscription,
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
    out.retain(|(_, dir)| logged_in(dir));
    out
}

/// Every logged-in Claude and Codex account and the one of Antigravity.
pub fn list() -> Vec<Account> {
    let Some(home) = crate::paths::home() else {
        return Vec::new();
    };
    let claude = scan(&home).into_iter().map(|(id, config_dir)| {
        let login = login(&config_dir);
        Account {
            subscription: login.subscription,
            owner: login.owner,
            kind: "claude",
            is_default: id == ".claude",
            id,
            config_dir,
        }
    });
    let codex = crate::codex::homes()
        .into_iter()
        .map(|(id, config_dir)| Account {
            kind: "codex",
            is_default: false,
            subscription: None,
            owner: crate::codex::owner(&config_dir),
            id,
            config_dir,
        });
    let antigravity = crate::antigravity::account().map(|config_dir| Account {
        id: crate::antigravity::ID.into(),
        kind: "antigravity",
        config_dir,
        is_default: false,
        subscription: None,
        owner: None,
    });
    claude.chain(codex).chain(antigravity).collect()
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

/// 5-hour and weekly window of a Claude account, and whose login they were fetched with.
pub async fn fetch_usage(
    config_dir: &Path,
) -> Result<([Option<Window>; 2], Option<String>), String> {
    let (creds, login) = read_login(config_dir)?;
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
    Ok((
        [window(&v["five_hour"]), window(&v["seven_day"])],
        login.owner,
    ))
}

/// Limits a statusline wrote into the account folder, with their time.
pub fn statusline(config_dir: &Path) -> Option<([Option<Window>; 2], f64)> {
    let text = std::fs::read_to_string(config_dir.join(STATUSLINE_FILE)).ok()?;
    statusline_reading(&text)
}

fn statusline_reading(text: &str) -> Option<([Option<Window>; 2], f64)> {
    let v: Value = serde_json::from_str(text).ok()?;
    let at = v["at"].as_f64()?;
    let one = |w: &Value| {
        Some(Window {
            utilization: Some(w["used_percentage"].as_f64()?),
            resets_at: w["resets_at"].as_i64().map(crate::codex::iso),
        })
    };
    let limits = v.get("rate_limits")?;
    let windows = [one(&limits["five_hour"]), one(&limits["seven_day"])];
    windows.iter().any(Option::is_some).then_some((windows, at))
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
    let taken = if codex {
        dir.join("auth.json").is_file()
    } else {
        logged_in(&dir)
    };
    if taken {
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
    fn a_login_is_known_by_its_account_and_organization_only() {
        let of = |account: &str, organization: &str, token: &str| {
            owner_of(&serde_json::json!({"claudeAiOauth": {
                "accessToken": token, "accountUuid": account, "organizationUuid": organization}}))
        };
        let one = of("acc-1", "org-1", "token-1").unwrap();
        assert_eq!(of("acc-1", "org-1", "token-2").as_ref(), Some(&one));
        assert_ne!(of("acc-2", "org-1", "token-1").as_ref(), Some(&one));
        assert_ne!(of("acc-1", "org-2", "token-1").as_ref(), Some(&one));
        assert!(!one.contains("acc-1") && !one.contains("token"));
        assert_eq!(of("", "org-1", "token-1"), None);
        assert_eq!(owner_of(&serde_json::json!({"claudeAiOauth": {}})), None);
    }

    #[test]
    fn statusline_requires_at_least_one_reading() {
        let empty = r#"{"at": 1000, "rate_limits": {"five_hour": {"resets_at": 2000}}}"#;
        assert!(statusline_reading(empty).is_none());
        let week = r#"{"at": 1000, "rate_limits": {"seven_day": {"used_percentage": 35, "resets_at": 2000}}}"#;
        let ([five, week], at) = statusline_reading(week).unwrap();
        assert_eq!(at, 1000.0);
        assert!(five.is_none());
        assert_eq!(week.unwrap().utilization, Some(35.0));
    }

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
