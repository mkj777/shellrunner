//! How busy this computer is and what the terminals need of it. It measures only when asked, and a
//! value that cannot be read is left out.

use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

/// A share of the CPU is what was used between two looks; closer together they say nothing, and
/// further apart they say nothing about now.
const APART: std::ops::RangeInclusive<Duration> =
    Duration::from_millis(500)..=Duration::from_secs(10);

/// How long an answer waits for the drives.
const DISK_WAIT: Duration = Duration::from_millis(200);

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Memory {
    used: u64,
    total: u64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Disk {
    /// The letter of the drive; none where drives have no letters.
    name: Option<String>,
    free: u64,
    total: u64,
}

/// What some processes use: percent of the whole CPU and bytes of memory.
#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Need {
    cpu: Option<f64>,
    memory: Option<u64>,
}

#[derive(Serialize, Debug, PartialEq)]
struct Workspace {
    id: String,
    #[serde(flatten)]
    need: Need,
}

#[derive(Serialize, Debug, PartialEq)]
struct Terminals {
    #[serde(flatten)]
    need: Need,
    workspaces: Vec<Workspace>,
}

#[derive(Serialize)]
pub struct Load {
    cpu: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gpu: Option<f64>,
    memory: Option<Memory>,
    disk: Option<Disk>,
    #[serde(skip_serializing_if = "Option::is_none")]
    terminals: Option<Terminals>,
}

/// CPU time in nanoseconds: what all threads worked and what they could have.
#[derive(Clone, Copy)]
struct Times {
    busy: u64,
    all: u64,
}

struct Process {
    started: u64,
    /// CPU time in nanoseconds since it started.
    cpu: u64,
    memory: Option<u64>,
}

/// A process, told apart from a later one with the same id.
type Known = HashMap<(u32, u64), u64>;

struct Looks {
    times: Option<(Instant, Times)>,
    cpu: Option<f64>,
    processes: Option<(Instant, Known)>,
}

static LAST: Mutex<Looks> = Mutex::new(Looks {
    times: None,
    cpu: None,
    processes: None,
});

static DISK: Mutex<Option<Disk>> = Mutex::new(None);
static ASKING: AtomicBool = AtomicBool::new(false);

fn percent(part: u64, whole: u64) -> Option<f64> {
    (whole > 0).then(|| (part as f64 * 100.0 / whole as f64).clamp(0.0, 100.0))
}

fn cpu(last: &mut Looks) -> Option<f64> {
    let (now, times) = (Instant::now(), system::times()?);
    if let Some((at, before)) = &last.times {
        let apart = now - *at;
        if apart < *APART.start() {
            return last.cpu;
        }
        let busy = times.busy.saturating_sub(before.busy);
        let all = times.all.saturating_sub(before.all);
        last.cpu = percent(busy, all).filter(|_| APART.contains(&apart));
    }
    last.times = Some((now, times));
    last.cpu
}

/// What each process used of `whole` since the last look. One that was not there then is new.
fn needs(before: Option<&Known>, now: &HashMap<u32, Process>, whole: u64) -> HashMap<u32, Need> {
    let need = |(pid, p): (&u32, &Process)| {
        let cpu = before.and_then(|known| {
            let earlier = known.get(&(*pid, p.started)).copied().unwrap_or(0);
            percent(p.cpu.saturating_sub(earlier), whole)
        });
        let memory = p.memory;
        (*pid, Need { cpu, memory })
    };
    now.iter().map(need).collect()
}

fn sum(needs: impl Iterator<Item = Need> + Clone) -> Need {
    let cpu: Vec<f64> = needs.clone().filter_map(|n| n.cpu).collect();
    let memory: Vec<u64> = needs.filter_map(|n| n.memory).collect();
    Need {
        cpu: (!cpu.is_empty()).then(|| cpu.iter().sum::<f64>().min(100.0)),
        memory: (!memory.is_empty()).then(|| memory.iter().sum()),
    }
}

/// Adds up the processes of the terminals by workspace. `processes` is in the order of `terminals`.
fn by_workspace(
    terminals: &[(Option<String>, u32)],
    processes: &[Vec<u32>],
    needs: &HashMap<u32, Need>,
) -> Terminals {
    let mut counted = HashSet::new();
    let mut all = Vec::new();
    let mut workspaces: Vec<(&String, Vec<Need>)> = Vec::new();
    for ((workspace, _), pids) in terminals.iter().zip(processes) {
        let new = pids.iter().filter(|pid| counted.insert(**pid));
        let found: Vec<Need> = new.filter_map(|pid| needs.get(pid).copied()).collect();
        all.extend(&found);
        let Some(id) = workspace else { continue };
        match workspaces.iter_mut().find(|(w, _)| *w == id) {
            Some((_, needs)) => needs.extend(found),
            None => workspaces.push((id, found)),
        }
    }
    Terminals {
        need: sum(all.into_iter()),
        workspaces: workspaces
            .into_iter()
            .map(|(id, needs)| Workspace {
                id: id.clone(),
                need: sum(needs.into_iter()),
            })
            .collect(),
    }
}

fn terminals(last: &mut Looks, terminals: &[(Option<String>, u32)]) -> Terminals {
    let shells: Vec<u32> = terminals.iter().map(|(_, shell)| *shell).collect();
    let processes = crate::cpu::each(crate::keeper::pid(), &shells);
    let now = Instant::now();
    let read: HashMap<u32, Process> = processes
        .iter()
        .flatten()
        .filter_map(|pid| Some((*pid, system::process(*pid)?)))
        .collect();
    let apart = last.processes.as_ref().map(|(at, _)| now - *at);
    let before = last.processes.as_ref().map(|(_, known)| known);
    let before = before.filter(|_| apart.is_some_and(|apart| APART.contains(&apart)));
    let whole = apart.unwrap_or_default().as_nanos() as u64 * crate::cpu::threads() as u64;
    let needs = needs(before, &read, whole);
    if apart.is_none_or(|apart| apart >= *APART.start()) {
        let known = read.iter().map(|(pid, p)| ((*pid, p.started), p.cpu));
        last.processes = Some((now, known.collect()));
    }
    by_workspace(terminals, &processes, &needs)
}

/// Of the drives the folders lie on, the one with the least space left.
fn disk(folders: &[String]) -> Option<Disk> {
    let disks = system::disks(folders).into_iter();
    disks.min_by_key(|disk| disk.free)
}

/// Asks the drives on a thread of their own and waits `DISK_WAIT` for it. Without an answer by then
/// the last one counts, and no second thread asks while one is still out.
fn disk_soon(folders: &[String]) -> Option<Disk> {
    let (done, answered) = mpsc::channel();
    if !ASKING.swap(true, Ordering::SeqCst) {
        let folders = folders.to_vec();
        std::thread::spawn(move || {
            let found = disk(&folders);
            *DISK.lock().unwrap_or_else(|e| e.into_inner()) = found;
            ASKING.store(false, Ordering::SeqCst);
            let _ = done.send(());
        });
    } else {
        drop(done);
    }
    let _ = answered.recv_timeout(DISK_WAIT);
    DISK.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Looks at the computer and, if they are given, at the terminals: the workspace and shell of each.
pub fn measure(folders: &[String], of: Option<&Vec<(Option<String>, u32)>>) -> Load {
    let disk = disk_soon(folders);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    Load {
        cpu: cpu(&mut last),
        gpu: crate::gpu::percent(),
        memory: system::memory(),
        disk,
        terminals: of.map(|of| terminals(&mut last, of)),
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use crate::cpu::Handle;
    use std::path::{Component, Path, Prefix};
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, GetSystemTimes, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    fn ticks(time: &FILETIME) -> u64 {
        u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
    }

    /// The time of the kernel contains the idle one.
    pub fn times() -> Option<Times> {
        let mut times = [FILETIME::default(); 3];
        let [idle, kernel, user] = &mut times;
        let ok = unsafe { GetSystemTimes(idle, kernel, user) } != 0;
        let [idle, kernel, user] = times.each_ref().map(|t| ticks(t) * 100);
        let all = kernel + user;
        ok.then(|| Times {
            busy: all.saturating_sub(idle),
            all,
        })
    }

    /// What is available contains the file cache, as in the Task Manager.
    pub fn memory() -> Option<Memory> {
        let mut status = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let ok = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
        ok.then(|| Memory {
            used: status.ullTotalPhys.saturating_sub(status.ullAvailPhys),
            total: status.ullTotalPhys,
        })
    }

    fn letter(folder: &str) -> Option<char> {
        match Path::new(folder).components().next()? {
            Component::Prefix(p) => match p.kind() {
                Prefix::Disk(l) | Prefix::VerbatimDisk(l) => Some(l.to_ascii_uppercase().into()),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn disks(folders: &[String]) -> Vec<Disk> {
        let letters: HashSet<char> = folders.iter().filter_map(|f| letter(f)).collect();
        let look = |letter: char| {
            let root: Vec<u16> = format!("{letter}:\\\0").encode_utf16().collect();
            let (mut free, mut total) = (0, 0);
            let none = std::ptr::null_mut();
            let ok = unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, none) };
            (ok != 0).then(|| Disk {
                name: Some(format!("{letter}:")),
                free,
                total,
            })
        };
        letters.into_iter().filter_map(look).collect()
    }

    /// The memory is the private working set, which the Task Manager shows too.
    pub fn process(pid: u32) -> Option<Process> {
        let process = Handle::process(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        let mut times = [FILETIME::default(); 4];
        let [start, end, kernel, user] = &mut times;
        if unsafe { GetProcessTimes(process.0, start, end, kernel, user) } == 0 {
            return None;
        }
        let [start, _, kernel, user] = times.each_ref().map(ticks);
        let mut memory = PROCESS_MEMORY_COUNTERS_EX2::default();
        let size = size_of_val(&memory) as u32;
        let read = unsafe { GetProcessMemoryInfo(process.0, (&raw mut memory).cast(), size) } != 0;
        Some(Process {
            started: start,
            cpu: (kernel + user) * 100,
            memory: read.then_some(memory.PrivateWorkingSetSize as u64),
        })
    }
}

#[cfg(target_os = "macos")]
#[allow(deprecated)]
mod system {
    use super::*;
    use std::ffi::CString;
    use std::sync::OnceLock;

    /// Every call of `mach_host_self` counts as another user of the port, so it is asked for once.
    fn host() -> libc::mach_port_t {
        static HOST: OnceLock<libc::mach_port_t> = OnceLock::new();
        *HOST.get_or_init(|| unsafe { libc::mach_host_self() })
    }

    /// The system counts in hundredths of a second.
    pub fn times() -> Option<Times> {
        let mut load: libc::host_cpu_load_info = unsafe { std::mem::zeroed() };
        let mut count = libc::HOST_CPU_LOAD_INFO_COUNT as libc::mach_msg_type_number_t;
        let info = (&raw mut load).cast();
        let ok = unsafe {
            libc::host_statistics(host(), libc::HOST_CPU_LOAD_INFO as _, info, &mut count)
        } == 0;
        let all: u64 = load.cpu_ticks.iter().map(|t| u64::from(*t)).sum();
        let idle = u64::from(load.cpu_ticks[libc::CPU_STATE_IDLE as usize]);
        ok.then_some(Times {
            busy: (all - idle) * 10_000_000,
            all: all * 10_000_000,
        })
    }

    fn installed() -> Option<u64> {
        let mut total = 0u64;
        let mut size = size_of::<u64>();
        let value = (&raw mut total).cast();
        let ok = unsafe {
            libc::sysctlbyname(
                c"hw.memsize".as_ptr(),
                value,
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        } == 0;
        ok.then_some(total)
    }

    /// Used is what the Activity Monitor adds up: memory of apps, wired and compressed memory.
    pub fn memory() -> Option<Memory> {
        let total = installed()?;
        let mut stat: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
        let mut count = libc::HOST_VM_INFO64_COUNT;
        let info = (&raw mut stat).cast();
        let ok =
            unsafe { libc::host_statistics64(host(), libc::HOST_VM_INFO64 as _, info, &mut count) }
                == 0;
        let page = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;
        let apps =
            u64::from(stat.internal_page_count).saturating_sub(u64::from(stat.purgeable_count));
        let pages = apps + u64::from(stat.wire_count) + u64::from(stat.compressor_page_count);
        ok.then(|| Memory {
            used: (pages * page).min(total),
            total,
        })
    }

    pub fn disks(folders: &[String]) -> Vec<Disk> {
        let folders: HashSet<&String> = folders.iter().collect();
        let look = |folder: &String| {
            let path = CString::new(folder.as_str()).ok()?;
            let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
            let ok = unsafe { libc::statvfs(path.as_ptr(), &mut stat) } == 0;
            let block = stat.f_frsize as u64;
            (ok && stat.f_blocks > 0).then(|| Disk {
                name: None,
                free: stat.f_bavail as u64 * block,
                total: stat.f_blocks as u64 * block,
            })
        };
        folders.into_iter().filter_map(look).collect()
    }

    /// How many nanoseconds the unit is in which the system counts the time of processes.
    fn unit() -> (u64, u64) {
        static UNIT: OnceLock<(u64, u64)> = OnceLock::new();
        *UNIT.get_or_init(|| {
            let mut base = libc::mach_timebase_info { numer: 0, denom: 0 };
            let ok = unsafe { libc::mach_timebase_info(&mut base) } == 0 && base.denom != 0;
            if ok {
                (base.numer.into(), base.denom.into())
            } else {
                (1, 1)
            }
        })
    }

    /// The memory is the footprint, which the Activity Monitor shows too.
    pub fn process(pid: u32) -> Option<Process> {
        let mut usage: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
        let into = (&raw mut usage).cast();
        let ok = unsafe { libc::proc_pid_rusage(pid as _, libc::RUSAGE_INFO_V2, into) } == 0;
        let (numer, denom) = unit();
        let worked = u128::from(usage.ri_user_time) + u128::from(usage.ri_system_time);
        ok.then(|| Process {
            started: usage.ri_proc_start_abstime,
            cpu: (worked * u128::from(numer) / u128::from(denom)) as u64,
            memory: Some(usage.ri_phys_footprint),
        })
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::*;

    pub fn times() -> Option<Times> {
        None
    }

    pub fn memory() -> Option<Memory> {
        None
    }

    pub fn disks(_: &[String]) -> Vec<Disk> {
        Vec::new()
    }

    pub fn process(_: u32) -> Option<Process> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn need(cpu: f64, memory: u64) -> Need {
        Need {
            cpu: Some(cpu),
            memory: Some(memory),
        }
    }

    #[test]
    fn a_workspace_has_what_all_its_terminals_started() {
        let a = Some("a".to_string());
        let terminals = [(a.clone(), 10), (Some("b".into()), 20), (a, 30), (None, 40)];
        let processes = [vec![10, 11, 12], vec![20], vec![30, 31, 12], vec![40, 99]];
        let needs = HashMap::from([
            (10, need(1.0, 10)),
            (11, need(20.0, 100)),
            (12, need(4.0, 5)),
            (20, need(2.0, 20)),
            (30, need(0.0, 1)),
            (31, need(5.0, 1000)),
            (40, need(3.0, 7)),
        ]);
        let found = by_workspace(&terminals, &processes, &needs);
        let of = |id: &str, need| Workspace {
            id: id.into(),
            need,
        };
        assert_eq!(
            found.workspaces,
            [of("a", need(30.0, 1116)), of("b", need(2.0, 20))]
        );
        assert_eq!(found.need, need(35.0, 1143));
    }

    #[test]
    fn what_cannot_be_read_is_left_out() {
        let found = by_workspace(&[(Some("a".into()), 10)], &[vec![10]], &HashMap::new());
        assert_eq!(found.need, Need::default());
        assert_eq!(found.workspaces[0].need, Need::default());
    }

    #[test]
    fn a_process_counts_from_the_last_look_and_a_new_one_from_its_start() {
        let process = |started, cpu| Process {
            started,
            cpu,
            memory: None,
        };
        let now = HashMap::from([
            (1, process(5, 300)),
            (2, process(9, 50)),
            (3, process(7, 400)),
        ]);
        let before = Known::from([((1, 5), 100), ((2, 3), 9000), ((3, 7), 400)]);
        let found = needs(Some(&before), &now, 1000);
        assert_eq!([1, 2, 3].map(|p| found[&p].cpu), [20.0, 5.0, 0.0].map(Some));
        assert_eq!(needs(None, &now, 1000)[&1].cpu, None);
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn this_computer_can_be_read() {
        let home = dirs::home_dir().unwrap().to_string_lossy().into_owned();
        let first = system::times().unwrap();
        let memory = system::memory().unwrap();
        assert!(0 < memory.used && memory.used < memory.total);
        let disk = disk(&[home, "/nowhere/at/all".into()]).unwrap();
        assert!(disk.free <= disk.total && disk.total > 0);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(300) {}
        let own = system::process(std::process::id()).unwrap();
        assert!(own.cpu > 100_000_000 && own.cpu < 600_000_000_000);
        assert!(own.memory.is_some_and(|m| m > 100_000 && m < memory.total));
        let then = system::times().unwrap();
        assert!(then.all > first.all && then.busy >= first.busy);
    }
}
