use std::path::PathBuf;

/// Development builds keep folders of their own. A test may ask for those of a released version, to
/// go on from one.
fn suffix() -> &'static str {
    let released = is_isolated() && std::env::var_os("SHELLRUNNER_RELEASE_FOLDERS").is_some();
    if cfg!(debug_assertions) && !released {
        "-dev"
    } else {
        ""
    }
}

#[cfg(test)]
thread_local! {
    /// Stands in for `SHELLRUNNER_DATA` and `SHELLRUNNER_HOME` in the test of this thread.
    pub static TEST_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn env_dir(name: &str) -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(root) = TEST_ROOT.with_borrow(Clone::clone) {
        return Some(root.join(name));
    }
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// The folder for everything shellrunner stores.
pub fn data_dir() -> PathBuf {
    env_dir("SHELLRUNNER_DATA").unwrap_or_else(|| {
        dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("shellrunner-agents")
    })
}

/// Whether a test or tool pointed shellrunner at its own folders.
pub fn is_isolated() -> bool {
    env_dir("SHELLRUNNER_DATA").is_some()
}

/// The user folder that holds the agent accounts.
pub fn home() -> Option<PathBuf> {
    env_dir("SHELLRUNNER_HOME").or_else(dirs::home_dir)
}

/// The file in which the window app notes where it is installed, for the start at login.
pub fn app_file() -> PathBuf {
    data_dir().join(format!("app-path{}.txt", suffix()))
}

/// Where the copy of the program that the host runs from is kept.
pub fn host_dir() -> PathBuf {
    data_dir().join(format!("host{}", suffix()))
}

/// Where the helper that the accounts' hooks and MCP entry point to is kept.
pub fn agent_dir() -> PathBuf {
    data_dir().join(format!("agent{}", suffix()))
}

/// A development build outside a test: it must leave the real accounts alone.
pub fn is_dev_on_real_accounts() -> bool {
    cfg!(debug_assertions) && !is_isolated()
}

pub fn state_dir() -> PathBuf {
    data_dir().join(format!("state{}", suffix()))
}

/// The settings with which an Antigravity the user typed trusts its folder for one session.
pub fn trust_file(pane: &str) -> PathBuf {
    state_dir().join("start").join(format!("{pane}.trust.json"))
}

pub fn bus_dir() -> PathBuf {
    data_dir().join(format!("bus{}", suffix()))
}

fn endpoint_of(kind: &str) -> String {
    use sha2::{Digest, Sha256};
    let dir = state_dir();
    let hash = Sha256::digest(dir.to_string_lossy().to_lowercase().as_bytes());
    let tag: String = hash[..8].iter().map(|b| format!("{b:02x}")).collect();
    if cfg!(windows) {
        format!(r"\\.\pipe\shellrunner-{kind}{tag}")
    } else {
        std::env::temp_dir()
            .join(format!("shellrunner-{kind}{tag}.sock"))
            .to_string_lossy()
            .into_owned()
    }
}

/// The pipe or socket the session host of this data folder listens on.
pub fn endpoint() -> String {
    endpoint_of("")
}

/// The pipe or socket the terminal keeper of this data folder listens on.
pub fn keeper_endpoint() -> String {
    endpoint_of("keeper-")
}

/// Where the copy of the program that the keeper runs from is kept.
pub fn keeper_dir() -> PathBuf {
    data_dir().join(format!("keeper{}", suffix()))
}

/// Where the background processes keep their logs.
pub fn log_dir() -> PathBuf {
    data_dir().join(format!("logs{}", suffix()))
}

/// Seconds between two questions about the pull requests agents wait for.
pub fn pull_request_secs() -> f64 {
    std::env::var("SHELLRUNNER_PULL_REQUEST_SECS")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|v| v.parse().ok())
        .unwrap_or(10.0)
}

/// Seconds between two questions about the issues that are to start.
pub fn issue_secs() -> f64 {
    std::env::var("SHELLRUNNER_ISSUE_SECS")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|v| v.parse().ok())
        .unwrap_or(60.0)
}

/// Seconds a commit must stand red or green, without anything running, before that counts.
pub fn checks_quiet_secs() -> f64 {
    std::env::var("SHELLRUNNER_CHECKS_QUIET_SECS")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|v| v.parse().ok())
        .unwrap_or(60.0)
}

/// Seconds after its last turn from which a fresh agent goes on in place of the earlier one: Claude
/// keeps a conversation in its cache for an hour.
pub fn fresh_secs() -> f64 {
    std::env::var("SHELLRUNNER_FRESH_SECS")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|v| v.parse().ok())
        .unwrap_or(3600.0)
}

/// Seconds an agent that handed in is idle before it sleeps, so that no message on its way is lost.
pub fn rested_secs() -> f64 {
    std::env::var("SHELLRUNNER_RESTED_SECS")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|v| v.parse().ok())
        .unwrap_or(10.0)
}

/// Seconds after which a switch to another account counts as done if the new start neither works
/// nor asks anything.
pub fn switched_secs() -> f64 {
    std::env::var("SHELLRUNNER_SWITCHED_SECS")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|v| v.parse().ok())
        .unwrap_or(20.0)
}

/// Seconds after a reset before an agent that waited for it is told to go on.
pub fn reset_settles_secs() -> f64 {
    std::env::var("SHELLRUNNER_RESET_SETTLES")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|v| v.parse().ok())
        .unwrap_or(60.0)
}

/// Seconds without a sign of a new agent after which its start counts as hanging.
pub fn start_secs() -> f64 {
    std::env::var("SHELLRUNNER_START_SECS")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|v| v.parse().ok())
        .unwrap_or(45.0)
}

/// Seconds without anything to do after which a background process ends itself.
pub fn idle_secs() -> u64 {
    std::env::var("SHELLRUNNER_IDLE_SECS")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|v| v.parse().ok())
        .unwrap_or(60)
}
