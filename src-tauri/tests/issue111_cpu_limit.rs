#![cfg(windows)]

mod common;

use common::*;
use serde_json::json;
use shellrunner_lib::proto::Client;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{
    GetPriorityClass, GetProcessAffinityMask, OpenProcess, BELOW_NORMAL_PRIORITY_CLASS as BELOW,
    IDLE_PRIORITY_CLASS as IDLE, NORMAL_PRIORITY_CLASS as NORMAL,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

/// The threads a process may use, those of the computer, and its priority.
fn read(pid: u64) -> (usize, usize, u32) {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32);
        assert!(!process.is_null(), "process {pid} is gone");
        let (mut own, mut all) = (0, 0);
        GetProcessAffinityMask(process, &mut own, &mut all);
        let priority = GetPriorityClass(process);
        CloseHandle(process);
        (own, all, priority)
    }
}

fn all() -> usize {
    read(u64::from(std::process::id())).1
}

/// The mask of the first `n` threads.
fn first(n: u32) -> usize {
    (1 << n) - 1
}

async fn expect(what: &str, pid: u64, mask: usize, priority: u32) {
    let as_wanted = || {
        let (own, _, class) = read(pid);
        own == mask && class == priority
    };
    assert!(
        eventually(20, as_wanted).await,
        "{what}: wanted {mask:#x} and {priority:#x}, got {:#x?}",
        read(pid)
    );
}

const CHILD: &str = r#"param($name, [switch]$own)
if ($own) { $me = Get-Process -Id $PID; $me.ProcessorAffinity = 1; $me.PriorityClass = 'Idle' }
Set-Content "$name.tmp" $PID
Move-Item "$name.tmp" "$name.pid"
Start-Sleep 180
"#;

/// Starts a program that starts another one, and returns the process id of the latter.
async fn started(h: &Host, c: &mut Client, tab: &str, name: &str, through: &str) -> u64 {
    std::fs::write(h.work().join("child.ps1"), CHILD).unwrap();
    let line =
        format!("{through} powershell -NoProfile -ExecutionPolicy Bypass -File child.ps1 {name}");
    type_line(c, tab, &line).await;
    written(h, name.split(' ').next().unwrap()).await
}

async fn written(h: &Host, name: &str) -> u64 {
    let file = h.work().join(format!("{name}.pid"));
    assert!(
        eventually(60, || file.exists()).await,
        "{name} did not start"
    );
    std::fs::read_to_string(file)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

/// `cmd` waits for the program.
const BELOW_CMD: &str = "cmd /c";
/// `cmd` ends at once, so nothing leads from the shell to the program any more.
const ORPHAN: &str = "cmd /c start /b";

#[tokio::test]
async fn what_a_program_in_a_terminal_starts_has_the_limit_and_the_host_has_not() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    let child = started(&h, &mut c, &tab, "child", BELOW_CMD).await;
    let threads = all().count_ones();
    expect("the child", child, first(threads * 3 / 4), BELOW).await;
    let status = c.request("background.status", json!({})).await.unwrap();
    for part in ["host", "keeper"] {
        expect(part, status[part]["pid"].as_u64().unwrap(), all(), NORMAL).await;
    }
    let settings = state(&mut c).await["settings"].clone();
    assert_eq!(settings["cpuLimit"], json!(threads * 3 / 4));
    assert_eq!(settings["cpuAll"], json!(threads));
}

#[tokio::test]
async fn a_changed_limit_reaches_what_already_runs_also_after_a_restart() {
    let mut h = Host::start();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    let shell = shell_pid(&mut c, &tab).await;
    let orphan = started(&h, &mut c, &tab, "orphan", ORPHAN).await;
    let own = started(&h, &mut c, &tab, "own -own", ORPHAN).await;
    let child = started(&h, &mut c, &tab, "child", BELOW_CMD).await;
    let ours = [
        ("the shell", shell),
        ("the orphan", orphan),
        ("the child", child),
    ];

    c.request("settings.set", json!({"cpuThreads": 2}))
        .await
        .unwrap();
    for (what, pid) in ours {
        expect(what, pid, first(2), BELOW).await;
    }
    expect("its own limit", own, first(1), IDLE).await;

    drop(c);
    h.kill();
    h.run();
    let mut c = h.connect().await;
    until(&mut c, "the tab is back", |s| !s["tabs"][&tab].is_null()).await;
    for (what, pid) in ours {
        expect(what, pid, first(2), BELOW).await;
    }
    let (_, new) = workspace(&h, &mut c).await;
    let new = shell_pid(&mut c, &new).await;
    expect("a new shell", new, first(2), BELOW).await;

    c.request("settings.set", json!({"cpuLimit": false}))
        .await
        .unwrap();
    for (what, pid) in ours {
        expect(what, pid, all(), NORMAL).await;
    }
    expect("a new shell", new, all(), NORMAL).await;
    expect("its own limit", own, first(1), IDLE).await;
    let (_, unlimited) = workspace(&h, &mut c).await;
    let unlimited = shell_pid(&mut c, &unlimited).await;
    expect("a shell without a limit", unlimited, all(), NORMAL).await;
}

#[tokio::test]
async fn a_shellrunner_started_in_a_terminal_frees_itself_and_stays_free() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    let line = format!(
        "$env:SHELLRUNNER_DATA = '{}'; $p = Start-Process -PassThru -NoNewWindow '{EXE}' host; Set-Content second.tmp $p.Id; Move-Item second.tmp second.pid",
        h.root.join("second").display()
    );
    type_line(&mut c, &tab, &line).await;
    let second = written(&h, "second").await;
    expect("the second host", second, all(), NORMAL).await;
    c.request("settings.set", json!({"cpuThreads": 1}))
        .await
        .unwrap();
    let shell = shell_pid(&mut c, &tab).await;
    expect("the shell", shell, first(1), BELOW).await;
    expect("the second host", second, all(), NORMAL).await;
}
