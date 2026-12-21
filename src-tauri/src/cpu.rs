//! The CPU limit that everything in the terminals shares: a part of the threads and a lower
//! priority. Processes inherit both from their shell; a changed limit is set on each of them.

use std::collections::{HashMap, HashSet};

/// How many threads the terminals may use together; none without a limit.
pub type Limit = Option<usize>;

/// shellrunner's own processes; what runs below them is the business of that shellrunner.
const OWN: [&str; 3] = ["shellrunner", "shellrunner-host", "shellrunner-keeper"];

fn is_own(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    OWN.contains(&name.strip_suffix(".exe").unwrap_or(&name))
}

/// The processes of the terminals: the shells, what `belongs` names, and everything below them.
/// `follows` tells whether a process is really the child of the other one and not of an earlier
/// one with the same id.
fn members(
    procs: &[(u32, u32, String)],
    shells: &[u32],
    belongs: impl Fn(u32) -> bool,
    follows: impl Fn(u32, u32) -> bool,
) -> Vec<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for (pid, parent, _) in procs {
        if pid != parent {
            children.entry(*parent).or_default().push(*pid);
        }
    }
    let below = |roots: Vec<u32>, skip: &HashSet<u32>| {
        let mut found = HashSet::new();
        let mut open = roots;
        while let Some(pid) = open.pop() {
            if skip.contains(&pid) || !found.insert(pid) {
                continue;
            }
            for child in children.get(&pid).into_iter().flatten() {
                if follows(*child, pid) {
                    open.push(*child);
                }
            }
        }
        found
    };
    let own = procs.iter().filter(|(_, _, name)| is_own(name));
    let own = below(
        own.map(|(pid, _, _)| *pid).collect(),
        &shells.iter().copied().collect(),
    );
    let roots = procs
        .iter()
        .map(|(pid, _, _)| *pid)
        .filter(|pid| shells.contains(pid) || belongs(*pid))
        .collect();
    below(roots, &own).into_iter().collect()
}

/// Sets the limit on every process of the terminals. As a process can start another one in between, it
/// looks again until nothing is left to change.
pub fn change(keeper: Option<u32>, shells: &[u32], before: Limit, now: Limit) {
    for _ in 0..10 {
        if !system::pass(keeper, shells, before, now) {
            break;
        }
    }
}

pub use system::{begin, threads, unhinder};

#[cfg(windows)]
mod system {
    use super::*;
    use windows_sys::Win32::Foundation::{
        CloseHandle, DuplicateHandle, DUPLICATE_SAME_ACCESS, FILETIME, HANDLE,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob,
        JobObjectExtendedLimitInformation, OpenJobObjectW, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetPriorityClass, GetProcessAffinityMask, GetProcessTimes, OpenProcess,
        SetPriorityClass, SetProcessAffinityMask, BELOW_NORMAL_PRIORITY_CLASS, IDLE_PRIORITY_CLASS,
        NORMAL_PRIORITY_CLASS, PROCESS_DUP_HANDLE, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SET_INFORMATION, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
    };

    const JOB_OBJECT_ALL_ACCESS: u32 = 0x1F003F;

    struct Handle(HANDLE);

    impl Handle {
        fn of(raw: HANDLE) -> Option<Handle> {
            (!raw.is_null()).then_some(Handle(raw))
        }

        fn process(pid: u32, access: u32) -> Option<Handle> {
            Handle::of(unsafe { OpenProcess(access, 0, pid) })
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    /// The threads a process may use and those the system has.
    fn affinity(process: HANDLE) -> Option<(usize, usize)> {
        let (mut own, mut all) = (0, 0);
        let ok = unsafe { GetProcessAffinityMask(process, &mut own, &mut all) } != 0;
        (ok && own != 0).then_some((own, all))
    }

    fn all() -> usize {
        affinity(unsafe { GetCurrentProcess() }).map_or(0, |(_, all)| all)
    }

    /// How many threads the terminals could use.
    pub fn threads() -> usize {
        (all().count_ones() as usize).max(1)
    }

    /// The first threads of `all`, as many as the limit allows.
    pub(super) fn mask(limit: Limit, all: usize) -> usize {
        let bits = (0..usize::BITS).map(|b| 1usize << b);
        bits.filter(|bit| all & bit != 0)
            .take(limit.unwrap_or(usize::MAX))
            .fold(0, |mask, bit| mask | bit)
    }

    /// The threads a process gets. One that was given fewer by its own project keeps to those.
    pub(super) fn next_mask(current: usize, before: usize, now: usize) -> usize {
        match current & now {
            _ if current == before => now,
            0 => now,
            both => both,
        }
    }

    /// The priority a process gets. One that made itself idle stays so.
    pub(super) fn next_priority(current: u32, before: Limit, now: Limit) -> u32 {
        match (before, now) {
            (_, Some(_)) if current != IDLE_PRIORITY_CLASS => BELOW_NORMAL_PRIORITY_CLASS,
            (Some(_), None) if current == BELOW_NORMAL_PRIORITY_CLASS => NORMAL_PRIORITY_CLASS,
            _ => current,
        }
    }

    fn set(
        process: HANDLE,
        mask: impl Fn(usize, usize) -> usize,
        priority: impl Fn(u32) -> u32,
    ) -> bool {
        let mut changed = false;
        unsafe {
            let current = GetPriorityClass(process);
            let wanted = priority(current);
            if current != 0 && wanted != current {
                changed |= SetPriorityClass(process, wanted) != 0;
            }
            if let Some((current, all)) = affinity(process) {
                let wanted = mask(current, all);
                if wanted != current {
                    changed |= SetProcessAffinityMask(process, wanted) != 0;
                }
            }
        }
        changed
    }

    /// Frees this process of a limit it inherited, as when it was started in a terminal.
    pub fn unhinder() {
        let free = |priority| match priority {
            BELOW_NORMAL_PRIORITY_CLASS | IDLE_PRIORITY_CLASS => NORMAL_PRIORITY_CLASS,
            other => other,
        };
        set(unsafe { GetCurrentProcess() }, |_, all| all, free);
    }

    /// The job that names the processes of all terminals, also those whose parent is gone. It
    /// limits nothing itself: a limit of the job would overrule what a project set for itself.
    /// The keeper holds a handle on it, so that the next host finds it by its name.
    fn job(keeper: u32) -> Option<Handle> {
        let name: Vec<u16> = format!("Local\\shellrunner-terminals-{keeper}")
            .encode_utf16()
            .chain([0])
            .collect();
        unsafe {
            if let Some(job) = Handle::of(OpenJobObjectW(JOB_OBJECT_ALL_ACCESS, 0, name.as_ptr())) {
                return Some(job);
            }
            let holder = Handle::process(keeper, PROCESS_DUP_HANDLE)?;
            let job = Handle::of(CreateJobObjectW(std::ptr::null(), name.as_ptr()))?;
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_BREAKAWAY_OK;
            let ready = SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                std::mem::size_of_val(&info) as u32,
            ) != 0
                && DuplicateHandle(
                    GetCurrentProcess(),
                    job.0,
                    holder.0,
                    std::ptr::null_mut(),
                    0,
                    0,
                    DUPLICATE_SAME_ACCESS,
                ) != 0;
            ready.then_some(job)
        }
    }

    fn holds(job: &Handle, pid: u32) -> bool {
        let mut inside = 0;
        Handle::process(pid, PROCESS_QUERY_LIMITED_INFORMATION)
            .is_some_and(|p| unsafe { IsProcessInJob(p.0, job.0, &mut inside) } != 0 && inside != 0)
    }

    fn started(pid: u32) -> Option<u64> {
        let process = Handle::process(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        let mut times = [FILETIME::default(); 4];
        let [start, end, kernel, user] = &mut times;
        let ok = unsafe { GetProcessTimes(process.0, start, end, kernel, user) } != 0;
        ok.then(|| u64::from(start.dwHighDateTime) << 32 | u64::from(start.dwLowDateTime))
    }

    const CHANGE: u32 = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION;
    const ADD: u32 = PROCESS_SET_QUOTA | PROCESS_TERMINATE;

    fn add(job: &Handle, pid: u32) {
        if let Some(process) = Handle::process(pid, ADD) {
            unsafe { AssignProcessToJobObject(job.0, process.0) };
        }
    }

    /// Gives a shell that was just started the limit, whatever it inherited from the keeper.
    pub fn begin(keeper: Option<u32>, shell: u32, limit: Limit) {
        if let Some(job) = keeper.and_then(job) {
            add(&job, shell);
        }
        let priority = match limit {
            Some(_) => BELOW_NORMAL_PRIORITY_CLASS,
            None => NORMAL_PRIORITY_CLASS,
        };
        if let Some(process) = Handle::process(shell, CHANGE) {
            set(process.0, |_, all| mask(limit, all), |_| priority);
        }
    }

    pub(super) fn pass(keeper: Option<u32>, shells: &[u32], before: Limit, now: Limit) -> bool {
        let job = keeper.and_then(job);
        let procs = crate::bus::processes();
        let inside: HashSet<u32> = job
            .iter()
            .flat_map(|job| procs.iter().map(|p| p.0).filter(|pid| holds(job, *pid)))
            .collect();
        let follows = |child, parent| match (started(child), started(parent)) {
            (Some(child), Some(parent)) => child >= parent,
            _ => false,
        };
        let mut changed = false;
        for pid in members(&procs, shells, |pid| inside.contains(&pid), follows) {
            if let Some(job) = job.as_ref().filter(|_| !inside.contains(&pid)) {
                add(job, pid);
            }
            if let Some(process) = Handle::process(pid, CHANGE) {
                changed |= set(
                    process.0,
                    |current, all| next_mask(current, mask(before, all), mask(now, all)),
                    |current| next_priority(current, before, now),
                );
            }
        }
        changed
    }
}

#[cfg(unix)]
mod system {
    use super::*;

    const LOWER: i32 = 10;

    pub fn threads() -> usize {
        std::thread::available_parallelism().map_or(1, |n| n.get())
    }

    /// Only the system's administrator may raise a priority again.
    pub fn unhinder() {}

    fn lower(pid: u32) -> bool {
        unsafe {
            libc::getpriority(libc::PRIO_PROCESS as _, pid as _) < LOWER
                && libc::setpriority(libc::PRIO_PROCESS as _, pid as _, LOWER) == 0
        }
    }

    pub fn begin(_: Option<u32>, shell: u32, limit: Limit) {
        if limit.is_some() {
            let before = unsafe { libc::getpriority(libc::PRIO_PROCESS as _, shell as _) };
            let done = lower(shell);
            let error = std::io::Error::last_os_error();
            let after = unsafe { libc::getpriority(libc::PRIO_PROCESS as _, shell as _) };
            eprintln!("TEMP begin {shell} limit {limit:?} before {before} done {done} {error} after {after}");
        }
    }

    pub(super) fn pass(_: Option<u32>, shells: &[u32], _: Limit, now: Limit) -> bool {
        if now.is_none() {
            return false;
        }
        let session = |pid: u32| unsafe { libc::getsid(pid as _) };
        let belongs = |pid| u32::try_from(session(pid)).is_ok_and(|s| shells.contains(&s));
        let procs = crate::bus::processes();
        members(&procs, shells, belongs, |_, _| true)
            .into_iter()
            .filter(|pid| lower(*pid))
            .count()
            > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(shells: &[u32], in_job: &[u32]) -> Vec<u32> {
        let procs: Vec<(u32, u32, String)> = [
            (1, 0, "explorer.exe"),
            (2, 1, "shellrunner-keeper.exe"),
            (10, 2, "pwsh.exe"),
            (11, 10, "node.exe"),
            (12, 11, "shellrunner-agent.exe"),
            (13, 12, "codex.exe"),
            (20, 99, "cargo.exe"),
            (21, 20, "rustc.exe"),
            (30, 10, "shellrunner.exe"),
            (31, 30, "msedgewebview2.exe"),
            (40, 10, "older.exe"),
        ]
        .map(|(pid, parent, name)| (pid, parent, name.to_string()))
        .into();
        let mut out = members(
            &procs,
            shells,
            |pid| in_job.contains(&pid),
            |child, _| child != 40,
        );
        out.sort();
        out
    }

    #[test]
    fn the_terminals_are_the_shells_with_everything_below_but_no_shellrunner() {
        assert_eq!(found(&[10], &[]), [10, 11, 12, 13]);
        assert_eq!(found(&[], &[]), [0u32; 0]);
    }

    #[test]
    fn a_process_whose_parent_is_gone_is_found_through_the_job() {
        assert_eq!(
            found(&[10], &[10, 11, 20, 30, 31]),
            [10, 11, 12, 13, 20, 21]
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_limit_takes_the_first_threads_and_leaves_what_a_project_set() {
        use super::system::{mask, next_mask};
        assert_eq!(mask(Some(12), 0xFFFF), 0xFFF);
        assert_eq!(mask(Some(2), 0b1011_0000), 0b0011_0000);
        assert_eq!(mask(None, 0xFFFF), 0xFFFF);
        assert_eq!(next_mask(0xFFFF, 0xFFFF, 0xFFF), 0xFFF);
        assert_eq!(next_mask(0xFFF, 0xFFF, 0xFF), 0xFF);
        assert_eq!(next_mask(0xFF, 0xFF, 0xFFFF), 0xFFFF);
        assert_eq!(next_mask(0x3, 0xFFF, 0xFFFF), 0x3);
        assert_eq!(next_mask(0xF000, 0xFFFF, 0xFFF), 0xFFF);
    }

    #[cfg(windows)]
    #[test]
    fn a_limit_lowers_the_priority_and_gives_it_back() {
        use super::system::next_priority;
        use windows_sys::Win32::System::Threading::{
            BELOW_NORMAL_PRIORITY_CLASS as BELOW, HIGH_PRIORITY_CLASS as HIGH,
            IDLE_PRIORITY_CLASS as IDLE, NORMAL_PRIORITY_CLASS as NORMAL,
        };
        assert_eq!(next_priority(NORMAL, None, Some(4)), BELOW);
        assert_eq!(next_priority(HIGH, Some(4), Some(4)), BELOW);
        assert_eq!(next_priority(IDLE, None, Some(4)), IDLE);
        assert_eq!(next_priority(BELOW, Some(4), None), NORMAL);
        assert_eq!(next_priority(IDLE, Some(4), None), IDLE);
        assert_eq!(next_priority(HIGH, None, None), HIGH);
    }
}
