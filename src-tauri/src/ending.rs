//! Ends background processes that do not answer any more. Only for what the user decided.

use std::path::Path;
use std::time::{Duration, Instant};

/// The processes that run from the copy of the program in `dir`.
fn running_from(dir: &Path) -> Vec<u32> {
    let dir = dir.to_string_lossy().to_lowercase();
    let mine = |pid: u32| {
        crate::bus::exe_path(pid).is_some_and(|exe| {
            let folder = Path::new(&exe).parent().map(|p| p.to_string_lossy());
            folder.is_some_and(|f| f.to_lowercase() == dir)
        })
    };
    let own = std::process::id();
    let named = |name: &str| name.to_lowercase().starts_with("shellrunner");
    crate::processes::Processes::now()
        .iter()
        .filter(|(pid, p)| *pid != own && named(&p.name) && mine(*pid))
        .map(|(pid, _)| pid)
        .collect()
}

#[cfg(windows)]
fn kill(pid: u32) {
    use windows_sys::Win32::System::Threading::{TerminateProcess, PROCESS_TERMINATE};
    if let Some(process) = crate::cpu::Handle::process(pid, PROCESS_TERMINATE) {
        unsafe { TerminateProcess(process.0, 1) };
    }
}

#[cfg(unix)]
fn kill(pid: u32) {
    if let Ok(pid) = i32::try_from(pid) {
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
}

fn is_ours(pid: u32) -> bool {
    pid != std::process::id()
        && crate::bus::exe_path(pid).is_some_and(|exe| {
            let name = Path::new(&exe).file_name().map(|n| n.to_string_lossy());
            name.is_some_and(|n| n.to_lowercase().starts_with("shellrunner"))
        })
}

/// Ends the process behind an endpoint, `pid` if it is known, and what else runs from `dir`.
fn end(what: &str, pid: Option<u32>, dir: &Path) {
    let mut pids = running_from(dir);
    pids.extend(pid.filter(|pid| is_ours(*pid)));
    pids.sort_unstable();
    pids.dedup();
    for pid in &pids {
        crate::log::note(&format!("ends the {what} {pid}, which does not answer"));
        kill(*pid);
    }
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until && pids.iter().any(|pid| is_ours(*pid)) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The process behind an endpoint that still lets somebody in.
async fn behind(endpoint: &str) -> Option<u32> {
    crate::ipc::reach(endpoint).await.ok()?.1
}

/// Ends the session host by force; the terminals stay with the keeper. With `everything` the keeper
/// and its terminals end too.
pub async fn by_force(everything: bool) {
    let host = behind(&crate::paths::endpoint()).await;
    let keeper = match everything {
        true => behind(&crate::paths::keeper_endpoint()).await,
        false => None,
    };
    let _ = tokio::task::spawn_blocking(move || {
        end_host(host);
        if everything {
            end_keeper(keeper);
        }
    })
    .await;
}

pub fn end_keeper(pid: Option<u32>) {
    end("terminal keeper", pid, &crate::paths::keeper_dir());
}

fn end_host(pid: Option<u32>) {
    end("session host", pid, &crate::paths::host_dir());
}
