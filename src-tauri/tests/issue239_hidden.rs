#![cfg(windows)]

mod common;

use common::*;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::StationsAndDesktops::{
    GetThreadDesktop, GetUserObjectInformationW, UOI_NAME,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW};

/// A folder for one test, gone when it ends.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("sr-hidden-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }

    fn script(&self, text: &str) -> PathBuf {
        let path = self.0.join("child.ps1");
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Reports the desktop the script runs on as `$desktop`.
const DESKTOP: &str = r#"Add-Type -Namespace N -Name D -MemberDefinition '
[DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
[DllImport("user32.dll")] public static extern IntPtr GetThreadDesktop(uint id);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool GetUserObjectInformation(IntPtr h, int i, System.Text.StringBuilder s, int n, out int need);'
$name = [System.Text.StringBuilder]::new(256)
$need = 0
$null = [N.D]::GetUserObjectInformation([N.D]::GetThreadDesktop([N.D]::GetCurrentThreadId()), 2, $name, 512, [ref]$need)
$desktop = "$name"
"#;

fn hidden(args: &[&str]) -> Command {
    let mut cmd = Command::new(EXE);
    cmd.arg("run-hidden").args(args).stdin(Stdio::null());
    cmd
}

fn run(args: &[&str]) -> Output {
    hidden(args).output().unwrap()
}

fn script_args(script: &Path) -> [&str; 6] {
    [
        "--",
        "pwsh",
        "-NoProfile",
        "-NonInteractive",
        "-File",
        script.to_str().unwrap(),
    ]
}

fn own_desktop() -> String {
    let mut name = [0u16; 256];
    let mut need = 0u32;
    let asked = unsafe {
        GetUserObjectInformationW(
            GetThreadDesktop(GetCurrentThreadId()),
            UOI_NAME,
            name.as_mut_ptr().cast(),
            std::mem::size_of_val(&name) as u32,
            &mut need,
        )
    };
    assert_ne!(asked, 0);
    let end = name.iter().position(|c| *c == 0).unwrap();
    String::from_utf16_lossy(&name[..end])
}

unsafe extern "system" fn title(window: HWND, found: LPARAM) -> i32 {
    let mut text = [0u16; 256];
    let length = unsafe { GetWindowTextW(window, text.as_mut_ptr(), 256) };
    let found = unsafe { &mut *(found as *mut Vec<String>) };
    found.push(String::from_utf16_lossy(&text[..length.max(0) as usize]));
    1
}

/// The titles of the windows on the desktop of this test.
fn windows_here() -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    unsafe { EnumWindows(Some(title), &raw mut found as LPARAM) };
    found
}

fn pid(file: &Path) -> u64 {
    std::fs::read_to_string(file)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

/// Starts a process that would outlive its parent and writes its id into `file`.
fn starts_one_that_stays(file: &Path) -> String {
    format!(
        "$p = Start-Process pwsh -ArgumentList '-NoProfile','-Command','Start-Sleep 120' -PassThru\n\
         Set-Content -LiteralPath '{}' $p.Id\n",
        file.display()
    )
}

#[test]
fn the_program_keeps_its_output_and_exit_code() {
    let out = run(&["--", "cmd", "/d", "/c", "echo seen& exit 7"]);
    assert_eq!(out.status.code(), Some(7), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("seen"));

    let missing = run(&["--", "no-such-program-of-shellrunner"]);
    assert_eq!(missing.status.code(), Some(125), "{missing:?}");
    assert_eq!(run(&["pwsh"]).status.code(), Some(2));
}

#[test]
fn a_window_of_the_program_stays_off_this_desktop() {
    let folder = Folder::new("window");
    let (shown, close) = (folder.0.join("shown"), folder.0.join("close"));
    let window = format!("shellrunner test window {}", std::process::id());
    let script = folder.script(&format!(
        "{DESKTOP}\n\
         if ($desktop -notlike 'shellrunner-hidden-*') {{ exit 9 }}\n\
         Add-Type -AssemblyName System.Windows.Forms\n\
         $form = [System.Windows.Forms.Form]::new()\n\
         $form.Text = '{window}'\n\
         $form.Show()\n\
         Set-Content -LiteralPath '{}' $desktop\n\
         while (-not (Test-Path -LiteralPath '{}')) {{\n\
           [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 50\n\
         }}\n",
        shown.display(),
        close.display()
    ));
    let mut helper = hidden(&script_args(&script)).spawn().unwrap();
    let until = std::time::Instant::now() + PATIENCE;
    while !shown.exists() {
        assert!(helper.try_wait().unwrap().is_none(), "the script ended");
        assert!(std::time::Instant::now() < until, "no window");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let desktop = std::fs::read_to_string(&shown).unwrap();
    assert_ne!(desktop.trim(), own_desktop());
    assert!(!windows_here().contains(&window), "seen on this desktop");
    std::fs::write(&close, "").unwrap();
    assert_eq!(helper.wait().unwrap().code(), Some(0));
}

#[tokio::test]
async fn nothing_stays_behind_after_the_end_an_abort_or_the_timeout() {
    let folder = Folder::new("stays");
    let left = folder.0.join("left");
    let script = folder.script(&starts_one_that_stays(&left));
    assert_eq!(run(&script_args(&script)).status.code(), Some(0));
    let left = pid(&left);
    assert!(eventually(15, || !alive(left)).await, "left behind");

    let grandchild = folder.0.join("grandchild");
    let script = folder.script(&format!(
        "{}Start-Sleep 120\n",
        starts_one_that_stays(&grandchild)
    ));
    let mut helper = hidden(&script_args(&script)).spawn().unwrap();
    let written = || std::fs::read_to_string(&grandchild).is_ok_and(|t| !t.trim().is_empty());
    assert!(eventually(60, written).await, "never started");
    let grandchild = pid(&grandchild);
    helper.kill().unwrap();
    helper.wait().unwrap();
    assert!(
        eventually(15, || !alive(grandchild)).await,
        "stayed after the abort"
    );

    let started = std::time::Instant::now();
    let out = run(&[
        "--timeout",
        "2",
        "--",
        "pwsh",
        "-NoProfile",
        "-Command",
        "Start-Sleep 120",
    ]);
    assert_eq!(out.status.code(), Some(124), "{out:?}");
    assert!(started.elapsed() < std::time::Duration::from_secs(60));
}
