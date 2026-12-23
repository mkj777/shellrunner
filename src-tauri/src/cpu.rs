//! The CPU limit that everything in the terminals shares: a part of the threads and a lower
//! priority. Processes inherit both from their shell; a changed limit is set on each of them.

use crate::processes::Processes;
use std::collections::HashSet;

/// How many threads the terminals may use together; none without a limit.
pub type Limit = Option<usize>;

/// shellrunner's own processes; what runs below them is the business of that shellrunner.
const OWN: [&str; 3] = ["shellrunner", "shellrunner-host", "shellrunner-keeper"];

pub fn is_own(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    OWN.contains(&name.strip_suffix(".exe").unwrap_or(&name))
}

/// The processes of the terminals: the shells, what `belongs` names, and everything below them.
pub fn members(procs: &Processes, shells: &[u32], belongs: impl Fn(u32) -> bool) -> HashSet<u32> {
    let own = procs.iter().filter(|(_, p)| is_own(&p.name));
    let own = procs.below(own.map(|(pid, _)| pid), &shells.iter().copied().collect());
    let roots = procs.iter().map(|(pid, _)| pid);
    procs.below(
        roots.filter(|pid| shells.contains(pid) || belongs(*pid)),
        &own,
    )
}

/// Sets the limit on every process of the terminals. As a process can start another one in between, it
/// looks again until nothing is left to change.
pub fn change(keeper: Option<u32>, shells: &[u32], before: Limit, now: Limit) {
    for _ in 0..10 {
        if !system::pass(keeper, shells, before, now) {
            break;
        }
    }
    system::group(keeper, shells);
}

pub use system::{begin, each, is_inside, threads, unhinder, Crew};
#[cfg(windows)]
pub use system::{started, Handle};

#[cfg(windows)]
mod system {
    use super::*;
    use windows_sys::Win32::Foundation::{
        CloseHandle, DuplicateHandle, DUPLICATE_SAME_ACCESS, FILETIME, HANDLE,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JobObjectBasicProcessIdList,
        JobObjectExtendedLimitInformation, OpenJobObjectW, QueryInformationJobObject,
        SetInformationJobObject, JOBOBJECT_BASIC_PROCESS_ID_LIST,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetPriorityClass, GetProcessAffinityMask, GetProcessTimes, OpenProcess,
        SetPriorityClass, SetProcessAffinityMask, BELOW_NORMAL_PRIORITY_CLASS, IDLE_PRIORITY_CLASS,
        NORMAL_PRIORITY_CLASS, PROCESS_DUP_HANDLE, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SET_INFORMATION, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
    };

    const JOB_OBJECT_ALL_ACCESS: u32 = 0x1F003F;

    pub struct Handle(pub HANDLE);

    impl Handle {
        fn of(raw: HANDLE) -> Option<Handle> {
            (!raw.is_null()).then_some(Handle(raw))
        }

        pub fn process(pid: u32, access: u32) -> Option<Handle> {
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

    /// The job that names the processes of all terminals, also those whose parent is gone.
    fn job(keeper: u32) -> Option<Handle> {
        named_job(keeper, &format!("Local\\shellrunner-terminals-{keeper}"))
    }

    /// The job inside that one that names the processes of a single terminal.
    fn own_job(keeper: u32, shell: u32) -> Option<Handle> {
        let since = started(shell)?;
        named_job(
            keeper,
            &format!("Local\\shellrunner-terminal-{keeper}-{shell}-{since}"),
        )
    }

    /// A job that limits nothing itself. The keeper holds a handle on it.
    fn named_job(keeper: u32, name: &str) -> Option<Handle> {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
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

    /// The processes in a job and in the jobs inside it.
    fn inside(job: &Handle) -> HashSet<u32> {
        const HEAD: usize = std::mem::offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList)
            / size_of::<usize>();
        let mut list = vec![0usize; HEAD + 4096];
        unsafe {
            QueryInformationJobObject(
                job.0,
                JobObjectBasicProcessIdList,
                list.as_mut_ptr().cast(),
                size_of_val(&list[..]) as u32,
                std::ptr::null_mut(),
            );
        }
        let pids = list[HEAD..].iter().map(|pid| *pid as u32);
        pids.take_while(|pid| *pid != 0).collect()
    }

    /// When a process started, which tells it apart from a later one with the same id.
    pub fn started(pid: u32) -> Option<u64> {
        let process = Handle::process(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        let mut times = [FILETIME::default(); 4];
        let [start, end, kernel, user] = &mut times;
        let ok = unsafe { GetProcessTimes(process.0, start, end, kernel, user) } != 0;
        ok.then(|| u64::from(start.dwHighDateTime) << 32 | u64::from(start.dwLowDateTime))
    }

    const CHANGE: u32 = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION;
    const ADD: u32 = PROCESS_SET_QUOTA | PROCESS_TERMINATE;

    fn add(job: &Handle, pid: u32) -> bool {
        Handle::process(pid, ADD)
            .is_some_and(|process| unsafe { AssignProcessToJobObject(job.0, process.0) } != 0)
    }

    /// Puts the terminals that have no job of their own yet into one. It has to lie inside the
    /// job of all terminals, so a process has to be in that one first.
    pub(super) fn group(keeper: Option<u32>, shells: &[u32]) {
        let Some((keeper, all)) = keeper.and_then(|k| Some((k, job(k)?))) else {
            return;
        };
        let procs = Processes::now();
        for shell in shells.iter().filter(|shell| holds(&all, **shell)) {
            let Some(own) = own_job(keeper, *shell).filter(|own| !holds(own, *shell)) else {
                continue;
            };
            if add(&own, *shell) {
                for pid in members(&procs, &[*shell], |_| false) {
                    if pid != *shell && holds(&all, pid) {
                        add(&own, pid);
                    }
                }
            }
        }
    }

    /// The processes the system counts to the terminals of these keepers, also once those have ended.
    pub struct Crew(Vec<Handle>);

    impl Crew {
        pub fn of(keepers: &[u32], _: &[u32]) -> Crew {
            Crew(keepers.iter().filter_map(|keeper| job(*keeper)).collect())
        }

        pub fn pids(&self) -> HashSet<u32> {
            self.0.iter().flat_map(inside).collect()
        }
    }

    /// Whether the system counts a process to a terminal, whatever became of its parents.
    pub fn is_inside(keeper: Option<u32>, shell: u32, pid: u32) -> bool {
        let own = keeper.and_then(|keeper| own_job(keeper, shell));
        own.is_some_and(|own| holds(&own, pid))
    }

    /// The processes of each terminal, in the order of the shells.
    pub fn each(keeper: Option<u32>, shells: &[u32]) -> Vec<Vec<u32>> {
        let procs = Processes::now();
        let of = |shell: &u32| {
            let own = keeper.and_then(|keeper| own_job(keeper, *shell));
            let own = own.as_ref().map(inside).unwrap_or_default();
            members(&procs, &[*shell], |pid| own.contains(&pid))
                .into_iter()
                .collect()
        };
        shells.iter().map(of).collect()
    }

    /// Gives a shell that was just started the limit, whatever it inherited from the keeper.
    pub fn begin(keeper: Option<u32>, shell: u32, limit: Limit) {
        if let Some((keeper, all)) = keeper.and_then(|k| Some((k, job(k)?))) {
            if add(&all, shell) {
                let _ = own_job(keeper, shell).map(|own| add(&own, shell));
            }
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
        let procs = Processes::now();
        let inside: HashSet<u32> = job
            .iter()
            .flat_map(|job| {
                procs
                    .iter()
                    .map(|(pid, _)| pid)
                    .filter(|pid| holds(job, *pid))
            })
            .collect();
        let mut changed = false;
        // A job that is still empty is put below the job its first process is in, for good. Agents
        // keep their children in a job that ends all in it with the agent, so a shell goes first.
        let found = members(&procs, shells, |pid| inside.contains(&pid));
        let mut found: Vec<u32> = found.into_iter().collect();
        found.sort_by_key(|pid| !shells.contains(pid));
        let mut has_shell = shells.iter().any(|shell| inside.contains(shell));
        for pid in found {
            if let Some(job) = job.as_ref().filter(|_| !inside.contains(&pid)) {
                let shell = shells.contains(&pid);
                if shell || has_shell {
                    has_shell |= add(job, pid) && shell;
                }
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

    /// A priority set while the shell's `exec` still runs can get lost, so the host sets it
    /// again with `change` once the shell reports.
    pub fn begin(_: Option<u32>, shell: u32, limit: Limit) {
        if limit.is_some() {
            lower(shell);
        }
    }

    /// Nothing to prepare: a process names the session of its shell.
    pub(super) fn group(_: Option<u32>, _: &[u32]) {}

    /// The processes the system counts to the terminals of these keepers, also once those have ended.
    pub struct Crew(HashSet<u32>);

    impl Crew {
        pub fn of(_: &[u32], shells: &[u32]) -> Crew {
            Crew(shells.iter().copied().collect())
        }

        /// Those of the sessions the shells lead, and those that left them but still carry what a
        /// terminal of this data folder gave them.
        pub fn pids(&self) -> HashSet<u32> {
            let session = |pid: u32| unsafe { libc::getsid(pid as _) };
            let ours = |pid: &u32| {
                u32::try_from(session(*pid)).is_ok_and(|session| self.0.contains(&session))
            };
            let procs = Processes::now();
            let inside = procs.iter().map(|(pid, _)| pid).filter(ours);
            inside.chain(carrying(&crate::paths::bus_dir())).collect()
        }
    }

    /// The processes with this folder as `SHELLRUNNER_BUS` in their environment.
    fn carrying(bus: &std::path::Path) -> Vec<u32> {
        let out = crate::proc::command("ps")
            .args(["-axEww", "-o", "pid=,command="])
            .output();
        let text = out.map(|out| out.stdout).unwrap_or_default();
        let mark = format!(" SHELLRUNNER_BUS={}", bus.display());
        let carries = |line: &&str| {
            let mut after = line.match_indices(&mark).map(|(at, _)| at + mark.len());
            after.any(|end| line[end..].is_empty() || line[end..].starts_with(' '))
        };
        String::from_utf8_lossy(&text)
            .lines()
            .filter(carries)
            .filter_map(|line| line.split_whitespace().next()?.parse().ok())
            .collect()
    }

    /// Whether the system counts a process to a terminal, whatever became of its parents.
    pub fn is_inside(_: Option<u32>, shell: u32, pid: u32) -> bool {
        u32::try_from(unsafe { libc::getsid(pid as _) }).is_ok_and(|session| session == shell)
    }

    /// The processes of each terminal, in the order of the shells.
    pub fn each(_: Option<u32>, shells: &[u32]) -> Vec<Vec<u32>> {
        let procs = Processes::now();
        let session = |pid: u32| unsafe { libc::getsid(pid as _) };
        let of = |shell: &u32| {
            let belongs = |pid| u32::try_from(session(pid)).is_ok_and(|s| s == *shell);
            members(&procs, &[*shell], belongs).into_iter().collect()
        };
        shells.iter().map(of).collect()
    }

    pub(super) fn pass(_: Option<u32>, shells: &[u32], _: Limit, now: Limit) -> bool {
        if now.is_none() {
            return false;
        }
        let session = |pid: u32| unsafe { libc::getsid(pid as _) };
        let belongs = |pid| u32::try_from(session(pid)).is_ok_and(|s| shells.contains(&s));
        let procs = Processes::now();
        members(&procs, shells, belongs)
            .into_iter()
            .filter(|pid| lower(*pid))
            .count()
            > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(found: HashSet<u32>) -> Vec<u32> {
        let mut found: Vec<u32> = found.into_iter().collect();
        found.sort();
        found
    }

    fn found(shells: &[u32], in_job: &[u32]) -> Vec<u32> {
        let procs = Processes::of(&[
            (1, 0, "explorer.exe", 1),
            (2, 1, "shellrunner-keeper.exe", 2),
            (10, 2, "pwsh.exe", 10),
            (11, 10, "node.exe", 11),
            (12, 11, "shellrunner-agent.exe", 12),
            (13, 12, "codex.exe", 13),
            (20, 99, "cargo.exe", 20),
            (21, 20, "rustc.exe", 21),
            (30, 10, "shellrunner.exe", 30),
            (31, 30, "msedgewebview2.exe", 31),
            (40, 10, "older.exe", 9),
        ]);
        sorted(members(&procs, shells, |pid| in_job.contains(&pid)))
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

    #[test]
    fn the_processes_of_one_terminal_are_not_those_of_another() {
        let procs = Processes::of(&[
            (2, 1, "shellrunner-keeper", 1),
            (10, 2, "pwsh", 10),
            (11, 10, "claude", 11),
            (12, 11, "cargo", 12),
            (20, 2, "zsh", 20),
            (21, 20, "node", 21),
            (30, 99, "rustc", 30),
            (31, 30, "link", 31),
        ]);
        let of =
            |shell: u32, inside: &[u32]| sorted(members(&procs, &[shell], |p| inside.contains(&p)));
        assert_eq!(of(10, &[10, 11, 12, 30]), [10, 11, 12, 30, 31]);
        assert_eq!(of(20, &[20, 21]), [20, 21]);
    }

    /// Git Bash leaves processes behind whose parent is gone.
    #[cfg(windows)]
    #[test]
    fn a_process_stays_with_its_terminal_when_its_parent_is_gone() {
        use std::process::{Command, Stdio};
        let sleeper = "ping -n 30 127.0.0.1";
        let shell = |line: &str| {
            let mut c = Command::new("cmd");
            c.args(["/d", "/q", "/k", line]);
            c.stdin(Stdio::piped()).stdout(Stdio::null());
            c.spawn().unwrap()
        };
        let mut shells = [shell("rem"), shell("rem")];
        let ids = [shells[0].id(), shells[1].id()];
        let keeper = Some(std::process::id());
        for id in ids {
            begin(keeper, id, None);
        }
        use std::io::Write;
        let line = format!("cmd /d /c start /b {sleeper}\r\n");
        let mut typed = shells[0].stdin.take().unwrap();
        typed.write_all(line.as_bytes()).unwrap();
        typed.flush().unwrap();
        let pings = |pids: &[u32]| {
            let procs = Processes::now();
            let orphan = |pid: &u32| {
                procs.get(*pid).is_some_and(|p| {
                    p.name.eq_ignore_ascii_case("ping.exe") && procs.get(p.parent).is_none()
                })
            };
            pids.iter().copied().filter(orphan).collect::<Vec<_>>()
        };
        let mut orphans = Vec::new();
        for _ in 0..100 {
            orphans = pings(&each(keeper, &ids)[0]);
            if !orphans.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let other = each(keeper, &ids)[1].clone();
        for pid in &orphans {
            let _ = Command::new("taskkill")
                .args(["/f", "/pid", &pid.to_string()])
                .output();
        }
        for shell in &mut shells {
            let _ = shell.kill();
            let _ = shell.wait();
        }
        assert_eq!(orphans.len(), 1);
        assert!(!other.contains(&orphans[0]) && other.contains(&ids[1]));
    }

    /// Agents hold their children in a job that ends them with the agent.
    #[cfg(windows)]
    #[test]
    fn what_ends_with_one_terminal_does_not_end_the_others() {
        use std::process::{Child, Command, Stdio};
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        use windows_sys::Win32::System::Threading::PROCESS_ALL_ACCESS;
        let shell = |args: &[&str]| {
            let mut c = Command::new("cmd");
            c.args(["/d", "/q"]).args(args);
            c.stdin(Stdio::piped()).stdout(Stdio::null());
            c.spawn().unwrap()
        };
        let ping = "ping -n 60 127.0.0.1 >nul";
        let line = vec![format!("start /b {ping}"); 8].join(" & ");
        let mut keeper = shell(&["/k", "rem"]);
        let mut shells = [shell(&["/k", &line]), shell(&["/k", "rem"])];
        let ids = [shells[0].id(), shells[1].id()];
        let below = || {
            let procs = Processes::now();
            let all = members(&procs, &[ids[0]], |_| false);
            all.into_iter()
                .filter(|pid| *pid != ids[0])
                .collect::<Vec<_>>()
        };
        for _ in 0..100 {
            if below().len() >= 8 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let children = below();
        let agent = unsafe {
            let job = Handle(CreateJobObjectW(std::ptr::null(), std::ptr::null()));
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of_val(&info) as u32,
            );
            for pid in &children {
                let child = Handle::process(*pid, PROCESS_ALL_ACCESS).unwrap();
                assert_ne!(AssignProcessToJobObject(job.0, child.0), 0);
            }
            job
        };
        change(Some(keeper.id()), &ids, None, None);
        drop(agent);
        std::thread::sleep(std::time::Duration::from_secs(1));
        let runs = |c: &mut Child| c.try_wait().unwrap().is_none();
        let left = [runs(&mut shells[0]), runs(&mut shells[1])];
        let gone = below().is_empty();
        for c in shells.iter_mut().chain([&mut keeper]) {
            let _ = c.kill();
            let _ = c.wait();
        }
        assert!(children.len() >= 8 && gone);
        assert_eq!(left, [true, true]);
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
