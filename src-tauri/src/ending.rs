//! Ends what this installation runs, also what does not answer any more. Only for what the user decided.

use crate::cpu::Crew;
use crate::processes::Processes;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

/// How long what ran in a terminal may take to end by itself once the terminal is gone.
const GRACE: Duration = Duration::from_millis(1500);

/// What the background processes started and what runs in the terminals, down to what an agent left
/// in the background. Told by who started it, never by its name.
pub struct Everything {
    crew: Crew,
    shells: Vec<u32>,
    /// With the time it started, as an id can belong to another process later.
    known: HashMap<u32, Option<u64>>,
}

impl Everything {
    /// Has to be asked for while the background processes still run.
    pub fn of(hosts: &[u32], keepers: &[u32]) -> Everything {
        let procs = Processes::now();
        let started_by = |by: &[u32]| -> Vec<u32> {
            // An id kept from an earlier connection can belong to any program by now.
            let by = by.iter().copied();
            let by = by.filter(|by| *by == std::process::id() || is_ours(*by));
            let theirs = by.flat_map(|by| procs.children(by));
            let own = |pid: &u32| procs.get(*pid).is_some_and(|p| crate::cpu::is_own(&p.name));
            theirs.filter(|pid| !own(pid)).collect()
        };
        let shells = started_by(keepers);
        let roots = started_by(hosts).into_iter().chain(shells.iter().copied());
        let known = roots.filter_map(|pid| Some((pid, procs.get(pid)?.started)));
        let mut all = Everything {
            known: known.collect(),
            crew: Crew::of(keepers, &shells),
            shells,
        };
        all.look();
        all
    }

    /// Takes in what was started since and returns what still runs.
    fn look(&mut self) -> &HashMap<u32, Option<u64>> {
        let (crew, windows, procs) = (self.crew.pids(), with_window(), Processes::now());
        self.known = still(&procs, &self.known, &self.shells, &crew, &windows);
        &self.known
    }

    /// Ends all of it: what has not ended by itself after a moment is ended by force.
    pub fn end(mut self) {
        self.look();
        #[cfg(unix)]
        for pid in self.known.keys() {
            signal(*pid, libc::SIGTERM);
        }
        let until = Instant::now() + GRACE;
        while !self.look().is_empty() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        // What is ended may have started something else just before.
        for _ in 0..30 {
            let left = self.look();
            if left.is_empty() {
                return;
            }
            for (pid, started) in left {
                kill(*pid, *started);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        crate::log::note(&format!("{} processes did not end", self.known.len()));
    }
}

/// Of `known`, of the `crew` and of what they started all that runs, but no other shellrunner and no
/// program that the user sees in a window of its own.
fn still(
    procs: &Processes,
    known: &HashMap<u32, Option<u64>>,
    shells: &[u32],
    crew: &HashSet<u32>,
    windows: &HashSet<u32>,
) -> HashMap<u32, Option<u64>> {
    let same =
        |pid: &u32, started: &Option<u64>| procs.get(*pid).is_some_and(|p| p.started == *started);
    let roots = known.iter().filter(|(pid, started)| same(pid, started));
    let roots: Vec<u32> = roots.map(|(pid, _)| *pid).collect();
    let mut found = crate::cpu::members(procs, &roots, |pid| crew.contains(&pid));
    let seen = |pid: &u32| windows.contains(pid) && !shells.contains(pid);
    let stays = procs.below(found.iter().copied().filter(seen), &HashSet::new());
    found.retain(|pid| !stays.contains(pid) && *pid != std::process::id());
    let of = |pid: u32| Some((pid, procs.get(pid)?.started));
    found.into_iter().filter_map(of).collect()
}

/// The processes that have a window the user can see. One that is minimized counts.
#[cfg(windows)]
fn with_window() -> HashSet<u32> {
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible,
    };
    unsafe extern "system" fn note(window: HWND, found: LPARAM) -> BOOL {
        let mut pid = 0;
        if IsWindowVisible(window) != 0 && GetWindowThreadProcessId(window, &mut pid) != 0 {
            (*(found as *mut HashSet<u32>)).insert(pid);
        }
        1
    }
    let mut found = HashSet::new();
    unsafe { EnumWindows(Some(note), &raw mut found as LPARAM) };
    found
}

/// The processes that have a window among those of the programs, not of the system.
#[cfg(target_os = "macos")]
fn with_window() -> HashSet<u32> {
    use std::ffi::c_void;
    type Ref = *const c_void;
    #[link(name = "CoreGraphics", kind = "framework")]
    #[allow(non_upper_case_globals)]
    extern "C" {
        fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> Ref;
        static kCGWindowOwnerPID: Ref;
        static kCGWindowLayer: Ref;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFArrayGetCount(array: Ref) -> isize;
        fn CFArrayGetValueAtIndex(array: Ref, at: isize) -> Ref;
        fn CFDictionaryGetValue(dictionary: Ref, key: Ref) -> Ref;
        fn CFNumberGetValue(number: Ref, kind: isize, value: *mut c_void) -> u8;
        fn CFRelease(what: Ref);
    }
    const ALL: u32 = 0;
    const SINT32: isize = 3;
    unsafe {
        let list = CGWindowListCopyWindowInfo(ALL, 0);
        if list.is_null() {
            return HashSet::new();
        }
        let number = |window: Ref, key: Ref| {
            let (number, mut value) = (CFDictionaryGetValue(window, key), 0i32);
            let read =
                !number.is_null() && CFNumberGetValue(number, SINT32, (&raw mut value).cast()) != 0;
            read.then_some(value)
        };
        let found = (0..CFArrayGetCount(list))
            .map(|at| CFArrayGetValueAtIndex(list, at))
            .filter(|window| number(*window, kCGWindowLayer) == Some(0))
            .filter_map(|window| u32::try_from(number(window, kCGWindowOwnerPID)?).ok())
            .collect();
        CFRelease(list);
        found
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn with_window() -> HashSet<u32> {
    HashSet::new()
}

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
    Processes::now()
        .iter()
        .filter(|(pid, p)| *pid != own && named(&p.name) && mine(*pid))
        .map(|(pid, _)| pid)
        .collect()
}

/// Ends a process unless its id belongs to another one by now.
#[cfg(windows)]
fn kill(pid: u32, started: Option<u64>) {
    use windows_sys::Win32::System::Threading::{TerminateProcess, PROCESS_TERMINATE};
    // The id cannot be given away as long as the process is held open.
    if let Some(process) = crate::cpu::Handle::process(pid, PROCESS_TERMINATE) {
        if started.is_none() || crate::cpu::started(pid) == started {
            unsafe { TerminateProcess(process.0, 1) };
        }
    }
}

#[cfg(unix)]
fn kill(pid: u32, _: Option<u64>) {
    signal(pid, libc::SIGKILL);
}

#[cfg(unix)]
fn signal(pid: u32, signal: i32) {
    if let Ok(pid) = i32::try_from(pid) {
        unsafe { libc::kill(pid, signal) };
    }
}

fn is_ours(pid: u32) -> bool {
    pid != std::process::id()
        && crate::bus::exe_path(pid).is_some_and(|exe| {
            let name = Path::new(&exe).file_name().map(|n| n.to_string_lossy());
            name.is_some_and(|n| n.to_lowercase().starts_with("shellrunner"))
        })
}

/// The process behind an endpoint, `pid` if it is known, and what else runs from `dir`. One that hangs
/// may let nobody in any more who could ask for its id.
fn serving(pid: Option<u32>, dir: &Path) -> Vec<u32> {
    let mut pids = running_from(dir);
    pids.extend(pid.filter(|pid| is_ours(*pid)));
    pids.sort_unstable();
    pids.dedup();
    pids
}

/// Ends processes of this installation that do not answer.
fn end(what: &str, pids: &[u32]) {
    for pid in pids {
        crate::log::note(&format!("ends the {what} {pid}, which does not answer"));
        kill(*pid, None);
    }
    wait_until_gone(pids);
}

/// Waits a moment for background processes that are ending, so that whoever comes next does not
/// meet them any more.
pub fn wait_until_gone(pids: &[u32]) {
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until && pids.iter().any(|pid| is_ours(*pid)) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The process behind an endpoint that still lets somebody in.
async fn behind(endpoint: &str) -> Option<u32> {
    crate::ipc::reach(endpoint).await.ok()?.1
}

/// Ends the session host by force; the terminals stay with the keeper. With `everything` the keeper,
/// its terminals and what runs in them end too.
pub async fn by_force(everything: bool) {
    let host = behind(&crate::paths::endpoint()).await;
    let keeper = match everything {
        true => behind(&crate::paths::keeper_endpoint()).await,
        false => None,
    };
    let _ = tokio::task::spawn_blocking(move || {
        let hosts = serving(host, &crate::paths::host_dir());
        if !everything {
            return end("session host", &hosts);
        }
        let keepers = serving(keeper, &crate::paths::keeper_dir());
        let all = Everything::of(&hosts, &keepers);
        end("session host", &hosts);
        end("terminal keeper", &keepers);
        all.end();
    })
    .await;
}

pub fn end_keeper(pid: Option<u32>) {
    end(
        "terminal keeper",
        &serving(pid, &crate::paths::keeper_dir()),
    );
}

/// Development builds that `SHELLRUNNER_OWNER` names a process for end with it: a test or
/// `tauri dev` that is ended leaves nothing behind.
pub fn with_owner(then: impl FnOnce() + Send + 'static) {
    let owner = std::env::var("SHELLRUNNER_OWNER").ok();
    let owner = owner.filter(|_| cfg!(debug_assertions));
    if let Some(pid) = owner.and_then(|pid| pid.parse().ok()) {
        std::thread::spawn(move || {
            wait_for(pid);
            crate::log::note("ends with the process it was started for");
            then();
        });
    }
}

#[cfg(windows)]
fn wait_for(pid: u32) {
    use windows_sys::Win32::System::Threading::{
        WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE,
    };
    if let Some(process) = crate::cpu::Handle::process(pid, PROCESS_SYNCHRONIZE) {
        unsafe { WaitForSingleObject(process.0, INFINITE) };
    }
}

#[cfg(unix)]
fn wait_for(pid: u32) {
    while i32::try_from(pid).is_ok_and(|pid| unsafe { libc::kill(pid, 0) } == 0) {
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_agents_left_ends_but_no_window_of_another_program_and_no_other_shellrunner() {
        let procs = Processes::of(&[
            (1, 0, "explorer.exe", 1),
            (2, 1, "shellrunner-host.exe", 2),
            (3, 2, "shellrunner-keeper.exe", 3),
            (4, 2, "node.exe", 4),
            (10, 3, "pwsh.exe", 10),
            (11, 10, "claude.exe", 11),
            (12, 11, "shellrunner-agent.exe", 12),
            (13, 99, "vite.exe", 13),
            (20, 10, "code.exe", 20),
            (21, 20, "code.exe", 21),
            (30, 11, "shellrunner.exe", 30),
            (31, 30, "msedgewebview2.exe", 31),
            (40, 1, "claude.exe", 40),
            (41, 40, "shellrunner-agent.exe", 41),
            (50, 1, "node.exe", 50),
        ]);
        let known = HashMap::from([(4, Some(4)), (10, Some(10)), (50, Some(5))]);
        let crew = HashSet::from([10, 11, 13, 20, 21, 30]);
        let windows = HashSet::from([1, 10, 20, 30, 40]);
        let mut left: Vec<u32> = still(&procs, &known, &[10], &crew, &windows)
            .into_keys()
            .collect();
        left.sort();
        assert_eq!(left, [4, 10, 11, 12, 13]);
    }
}
