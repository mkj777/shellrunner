#![cfg(windows)]

mod common;

use common::*;
use serde_json::json;
use std::path::Path;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, CreateThread, GetCurrentProcess, InitializeProcThreadAttributeList,
    OpenProcess, ResumeThread, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
    CREATE_NO_WINDOW, CREATE_SUSPENDED, EXTENDED_STARTUPINFO_PRESENT, INFINITE,
    PROCESS_CREATE_PROCESS, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS,
    STACK_SIZE_PARAM_IS_A_RESERVATION, STARTUPINFOEXW,
};

/// Waits for the file `go`, types a word into a terminal and writes down the answer.
const TYPE_INTO: &str = r#"param($pipe, $tab, $word, $go, $out)
foreach ($i in 1..900) { if (Test-Path -LiteralPath $go) { break }; Start-Sleep -Milliseconds 100 }
$p = [System.IO.Pipes.NamedPipeClientStream]::new('.', $pipe.Replace('\\.\pipe\', ''), [System.IO.Pipes.PipeDirection]::InOut)
$p.Connect(10000)
$body = [Text.Encoding]::UTF8.GetBytes('{"id":7,"method":"term.input","params":{"tab":"' + $tab + '","data":"' + $word + '","user":true}}')
$p.Write([BitConverter]::GetBytes([int]($body.Length + 1)), 0, 4)
$p.WriteByte(0)
$p.Write($body, 0, $body.Length)
$p.Flush()
function Fill($n) { $b = New-Object byte[] $n; $at = 0; while ($at -lt $n) { $r = $p.Read($b, $at, $n - $at); if ($r -le 0) { exit 1 }; $at += $r }; $b }
while ($true) {
  $len = [BitConverter]::ToInt32((Fill 4), 0)
  $frame = Fill $len
  if ($frame[0] -eq 0) {
    $text = [Text.Encoding]::UTF8.GetString($frame, 1, $len - 1)
    if ($text.Contains('"id":7')) { Set-Content -LiteralPath $out $text; break }
  }
}
"#;

struct Started(PROCESS_INFORMATION);

impl Started {
    /// A process that does not run yet, as a child of `parent`.
    fn below(parent: HANDLE, line: &str) -> Started {
        let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
        unsafe {
            let mut size = 0;
            InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size);
            let mut list = vec![0usize; size.div_ceil(size_of::<usize>())];
            let mut startup: STARTUPINFOEXW = std::mem::zeroed();
            startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            startup.lpAttributeList = list.as_mut_ptr().cast();
            InitializeProcThreadAttributeList(startup.lpAttributeList, 1, 0, &mut size);
            UpdateProcThreadAttribute(
                startup.lpAttributeList,
                0,
                PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize,
                (&raw const parent).cast(),
                size_of::<HANDLE>(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            let mut process: PROCESS_INFORMATION = std::mem::zeroed();
            let made = CreateProcessW(
                std::ptr::null(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                CREATE_SUSPENDED | CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT,
                std::ptr::null(),
                std::ptr::null(),
                (&raw const startup).cast(),
                &mut process,
            );
            assert_ne!(made, 0, "{}", std::io::Error::last_os_error());
            Started(process)
        }
    }

    fn go(&self) {
        unsafe { ResumeThread(self.0.hThread) };
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        unsafe {
            TerminateProcess(self.0.hProcess, 1);
            CloseHandle(self.0.hThread);
            CloseHandle(self.0.hProcess);
        }
    }
}

/// The id of a thread that has ended by now.
fn thread() -> u32 {
    unsafe extern "system" fn nothing(_: *mut std::ffi::c_void) -> u32 {
        0
    }
    let (own, given, mut id) = (std::ptr::null(), std::ptr::null(), 0);
    let flags = STACK_SIZE_PARAM_IS_A_RESERVATION;
    unsafe {
        let thread = CreateThread(own, 65536, Some(nothing), given, flags, &mut id);
        assert!(!thread.is_null(), "{}", std::io::Error::last_os_error());
        WaitForSingleObject(thread, INFINITE);
        CloseHandle(thread);
    }
    id
}

fn own() -> HANDLE {
    unsafe { GetCurrentProcess() }
}

/// How many processes lose their parent, so that one of the free ids is surely met.
const ORPHANS: usize = 40;

/// Starts `line` below `parent` until it gets one of the free `ids`. Threads and processes share
/// their ids, and the one that is free the longest is given away next. So threads take one after
/// the other until they meet the first of `ids`; the rest is right behind it and goes to processes.
fn with_id_of(ids: &[u32], parent: u32, line: &str) -> Started {
    let until = Instant::now() + Duration::from_secs(60);
    let parent = unsafe { OpenProcess(PROCESS_CREATE_PROCESS, 0, parent) };
    assert!(!parent.is_null());
    while Instant::now() < until {
        while !ids.contains(&thread()) && Instant::now() < until {}
        for _ in 0..2 * ORPHANS {
            let new = Started::below(parent, line);
            if ids.contains(&new.0.dwProcessId) {
                unsafe { CloseHandle(parent) };
                return new;
            }
        }
    }
    panic!("the system did not give any of the ids away again");
}

async fn answer(file: &Path) -> String {
    let there = || std::fs::read_to_string(file).is_ok_and(|t| !t.is_empty());
    eventually(30, there).await;
    std::fs::read_to_string(file).unwrap_or_default()
}

/// The window's parent ended, and a program in a terminal got its process id.
#[tokio::test]
async fn a_reused_process_id_makes_no_window_a_program_in_a_terminal() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    let shell = shell_pid(&mut c, &tab).await as u32;
    let script = h.work().join("type-into.ps1");
    std::fs::write(&script, TYPE_INTO).unwrap();
    let typing = |word: &str| {
        let [go, out] = ["go", "out"].map(|end| h.work().join(format!("{word}.{end}")));
        let line = format!(
            "powershell -NoProfile -ExecutionPolicy Bypass -File {} {} {tab} {word} {} {}",
            script.display(),
            h.endpoint(),
            go.display(),
            out.display()
        );
        (line, go, out)
    };

    let (line, go, out) = typing("WINDOW");
    // Parents that never ran leave nothing behind that still holds their ids.
    let (parents, mut clients): (Vec<_>, Vec<_>) = (0..ORPHANS)
        .map(|_| {
            let parent = Started::below(own(), "cmd /d");
            let client = Started::below(parent.0.hProcess, &line);
            (parent, client)
        })
        .unzip();
    let ids: Vec<u32> = parents.iter().map(|p| p.0.dwProcessId).collect();
    drop(parents);

    let (line, intruder_go, intruder_out) = typing("INTRUDER");
    let intruder = with_id_of(&ids, shell, &line);
    let at = ids.iter().position(|id| *id == intruder.0.dwProcessId);
    let client = clients.swap_remove(at.unwrap());
    drop(clients);
    client.go();
    intruder.go();

    std::fs::write(&go, "").unwrap();
    let window = answer(&out).await;
    std::fs::write(&intruder_go, "").unwrap();
    let refused = answer(&intruder_out).await;
    assert!(
        refused.contains("Only shellrunner's window"),
        "a program in a terminal types into none: {refused}"
    );
    assert!(window.contains("\"ok\""), "the window types: {window}");
    let shown = expect_text(&mut c, &tab, "WINDOW").await;
    assert!(!shown.contains("INTRUDER"), "{shown}");
    drop((client, intruder));
    let _ = c.request("background.quit", json!({})).await;
}
