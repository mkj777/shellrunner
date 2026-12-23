//! The processes of this computer and who started whom. The system gives the id of a process that
//! ended to a new one, so a parent only counts as long as it is not younger than its child.

use std::collections::{HashMap, HashSet};

pub struct Process {
    pub parent: u32,
    pub name: String,
    /// When it started; none on systems that give an orphan another parent at once.
    pub started: Option<u64>,
}

/// All processes as they were at one moment.
#[derive(Default)]
pub struct Processes(HashMap<u32, Process>);

impl Processes {
    pub fn now() -> Processes {
        Processes(system::all())
    }

    #[cfg(test)]
    pub fn of(processes: &[(u32, u32, &str, u64)]) -> Processes {
        let process = |(pid, parent, name, started): &(u32, u32, &str, u64)| {
            let (name, started) = (name.to_string(), Some(*started));
            let parent = *parent;
            (
                *pid,
                Process {
                    parent,
                    name,
                    started,
                },
            )
        };
        Processes(processes.iter().map(process).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, pid: u32) -> Option<&Process> {
        self.0.get(&pid)
    }

    pub fn iter(&self) -> impl Iterator<Item = (u32, &Process)> {
        self.0.iter().map(|(pid, process)| (*pid, process))
    }

    /// Whether the process that has the id of the parent can be the parent.
    fn is_child(&self, child: &Process) -> bool {
        let parent = self.get(child.parent).and_then(|p| p.started);
        !matches!((child.started, parent), (Some(child), Some(parent)) if child < parent)
    }

    /// A process and those above it with their names, up to the first one that `ends`. With
    /// `claimed` the ids count as they stand, also those that belong to another process by now.
    pub fn up(&self, pid: u32, ends: impl Fn(u32) -> bool, claimed: bool) -> Vec<(u32, String)> {
        let mut chain: Vec<(u32, String)> = Vec::new();
        let mut at = pid;
        while let Some(process) = self.get(at) {
            if chain.iter().any(|(p, _)| *p == at) || chain.len() >= 32 {
                break;
            }
            chain.push((at, process.name.clone()));
            if ends(at) || process.parent == 0 || !claimed && !self.is_child(process) {
                break;
            }
            at = process.parent;
        }
        chain
    }

    /// The processes that one started itself.
    pub fn children(&self, of: u32) -> Vec<u32> {
        let is = |(pid, p): &(u32, &Process)| *pid != of && p.parent == of && self.is_child(p);
        self.iter().filter(is).map(|(pid, _)| pid).collect()
    }

    /// The `roots` and everything below them, without what is in `skip` and only below that.
    pub fn below(&self, roots: impl IntoIterator<Item = u32>, skip: &HashSet<u32>) -> HashSet<u32> {
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        for (pid, process) in self.iter() {
            if pid != process.parent && self.is_child(process) {
                children.entry(process.parent).or_default().push(pid);
            }
        }
        let mut found = HashSet::new();
        let mut open: Vec<u32> = roots.into_iter().collect();
        while let Some(pid) = open.pop() {
            if !skip.contains(&pid) && found.insert(pid) {
                open.extend(children.get(&pid).into_iter().flatten());
            }
        }
        found
    }

    /// Whether a program of that name runs below a process.
    pub fn runs_below(&self, root: u32, name: &str) -> bool {
        let below = self.below([root], &HashSet::new());
        let is = |pid: &u32| {
            self.get(*pid)
                .is_some_and(|p| p.name.eq_ignore_ascii_case(name))
        };
        below.iter().filter(|pid| **pid != root).any(is)
    }
}

/// This process and those above it, without itself.
pub fn ancestors() -> Vec<(u32, String)> {
    let mut chain = Processes::now().up(std::process::id(), |_| false, false);
    if !chain.is_empty() {
        chain.remove(0);
    }
    chain
}

#[cfg(windows)]
mod system {
    use super::*;
    use windows_sys::Wdk::System::SystemInformation::{
        NtQuerySystemInformation, SystemProcessInformation,
    };
    use windows_sys::Win32::Foundation::{STATUS_INFO_LENGTH_MISMATCH, UNICODE_STRING};

    /// The head of what the system tells about a process; its threads follow.
    #[repr(C)]
    struct Entry {
        next: u32,
        threads: u32,
        _private: i64,
        _faults: [u32; 2],
        _cycles: u64,
        started: i64,
        _user: i64,
        _kernel: i64,
        name: UNICODE_STRING,
        _priority: i32,
        pid: usize,
        parent: usize,
    }

    /// Asks for all of it at once: read one by one, an id could belong to another process by then.
    pub fn all() -> HashMap<u32, Process> {
        let mut found = HashMap::new();
        let mut buffer: Vec<u64> = vec![0; 128 * 1024];
        let mut used = 0;
        for _ in 0..8 {
            let status = unsafe {
                NtQuerySystemInformation(
                    SystemProcessInformation,
                    buffer.as_mut_ptr().cast(),
                    size_of_val(&buffer[..]) as u32,
                    &mut used,
                )
            };
            match status {
                0 => break,
                STATUS_INFO_LENGTH_MISMATCH => {
                    buffer.resize((buffer.len() * 2).max(used as usize / 8 + 8192), 0);
                }
                _ => return found,
            }
            used = 0;
        }
        let mut at = 0;
        while at + size_of::<Entry>() <= used as usize {
            let entry = unsafe { &*buffer.as_ptr().byte_add(at).cast::<Entry>() };
            let name = if entry.name.Buffer.is_null() {
                String::new()
            } else {
                let len = usize::from(entry.name.Length) / 2;
                let name = unsafe { std::slice::from_raw_parts(entry.name.Buffer, len) };
                String::from_utf16_lossy(name)
            };
            let process = Process {
                parent: entry.parent as u32,
                name,
                started: Some(entry.started as u64),
            };
            found.insert(entry.pid as u32, process);
            if entry.next == 0 {
                break;
            }
            at += entry.next as usize;
        }
        found
    }
}

#[cfg(unix)]
mod system {
    use super::*;

    pub fn all() -> HashMap<u32, Process> {
        let Ok(out) = crate::proc::command("ps")
            .args(["-axo", "pid=,ppid=,stat=,comm="])
            .output()
        else {
            return HashMap::new();
        };
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let pid = parts.next()?.parse().ok()?;
                let parent = parts.next()?.parse().ok()?;
                if parts.next()?.starts_with('Z') {
                    return None;
                }
                let command = parts.collect::<Vec<_>>().join(" ");
                let name = command.rsplit('/').next().unwrap_or("").to_string();
                let started = None;
                Some((
                    pid,
                    Process {
                        parent,
                        name,
                        started,
                    },
                ))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window (50) was started by 20, which ended; a program in the terminal of shell 10 got
    /// that id.
    fn reused() -> Processes {
        Processes::of(&[
            (1, 0, "explorer.exe", 1),
            (2, 1, "shellrunner-keeper.exe", 5),
            (10, 2, "pwsh.exe", 60),
            (20, 10, "node.exe", 70),
            (21, 20, "git.exe", 70),
            (50, 20, "shellrunner.exe", 30),
        ])
    }

    fn ids(chain: &[(u32, String)]) -> Vec<u32> {
        chain.iter().map(|(pid, _)| *pid).collect()
    }

    #[test]
    fn a_parent_that_is_younger_than_its_child_is_none() {
        let procs = reused();
        let shell = |pid| pid == 10;
        assert_eq!(ids(&procs.up(50, shell, false)), [50]);
        assert_eq!(ids(&procs.up(50, shell, true)), [50, 20, 10]);
        assert_eq!(ids(&procs.up(21, shell, false)), [21, 20, 10]);
    }

    #[test]
    fn what_runs_below_a_shell_is_what_it_started() {
        let procs = reused();
        let mut below: Vec<u32> = procs.below([10], &HashSet::new()).into_iter().collect();
        below.sort();
        assert_eq!(below, [10, 20, 21]);
        assert!(procs.runs_below(10, "GIT.exe") && !procs.runs_below(10, "shellrunner.exe"));
        assert!(!procs.runs_below(10, "pwsh.exe"));
    }

    #[test]
    fn the_system_tells_name_parent_and_start() {
        let procs = Processes::now();
        let own = procs.get(std::process::id()).unwrap();
        let exe = std::env::current_exe().unwrap();
        let exe = exe.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            exe.starts_with(own.name.as_str()) || cfg!(unix),
            "{}",
            own.name
        );
        assert_eq!(own.started.is_some(), cfg!(windows));
        #[cfg(windows)]
        assert_eq!(own.started, crate::cpu::started(std::process::id()));
        assert!(!ancestors().is_empty(), "the test runner has a parent");
    }

    #[cfg(unix)]
    #[test]
    fn a_process_that_ended_but_nobody_waited_for_is_gone() {
        let mut child = crate::proc::command("sleep").arg("300").spawn().unwrap();
        child.kill().unwrap();
        let listed = || Processes::now().get(child.id()).is_some();
        let gone = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            !listed()
        });
        child.wait().unwrap();
        assert!(gone);
    }
}
