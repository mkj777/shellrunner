//! The switch that keeps the computer awake. On macOS it stays awake with its lid closed
//! (`pmset disablesleep`) and keeps its screen on, undimmed and unlocked (a `caffeinate` that
//! outlives the app). On Windows the host keeps system and screen on. Off, it holds
//! nothing and the system's own settings apply.

/// What the process that keeps the screen on holds: the display and the idle system.
#[cfg(any(target_os = "macos", test))]
const CAFFEINATE: [&str; 2] = ["-d", "-i"];

#[cfg(target_os = "macos")]
fn pid_file() -> std::path::PathBuf {
    crate::paths::data_dir().join("awake.pid")
}

/// The caffeinate this app started earlier and the command line it runs with.
#[cfg(target_os = "macos")]
fn holder() -> Option<(u32, String)> {
    let pid: u32 = std::fs::read_to_string(pid_file())
        .ok()?
        .trim()
        .parse()
        .ok()?;
    let out = crate::proc::command("/bin/ps")
        .args(["-p", &pid.to_string(), "-o", "command="])
        .output()
        .ok()?;
    let command = String::from_utf8_lossy(&out.stdout).trim().to_string();
    command.contains("caffeinate").then_some((pid, command))
}

/// Whether a command line is a caffeinate holding exactly what this app wants held, not one an
/// older version started with fewer options.
#[cfg(any(target_os = "macos", test))]
fn holds_all(command: &str) -> bool {
    let mut words = command.split_whitespace();
    words
        .next()
        .is_some_and(|program| program.ends_with("caffeinate"))
        && words.eq(CAFFEINATE)
}

#[cfg(target_os = "macos")]
static HOLDING: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(target_os = "macos")]
fn hold_screen() {
    use std::os::unix::process::CommandExt;
    let _one = HOLDING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((pid, command)) = holder() {
        if holds_all(&command) {
            return;
        }
        let _ = crate::proc::command("/bin/kill")
            .arg(pid.to_string())
            .output();
    }
    let child = crate::proc::command("/usr/bin/caffeinate")
        .args(CAFFEINATE)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn();
    if let Ok(child) = child {
        let _ = std::fs::write(pid_file(), child.id().to_string());
    }
}

#[cfg(target_os = "macos")]
fn release_screen() {
    let _one = HOLDING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((pid, _)) = holder() {
        let _ = crate::proc::command("/bin/kill")
            .arg(pid.to_string())
            .output();
    }
    let _ = std::fs::remove_file(pid_file());
}

#[cfg(target_os = "macos")]
fn read() -> Result<bool, String> {
    let out = crate::proc::command("/usr/sbin/ioreg")
        .args(["-r", "-c", "IOPMrootDomain", "-d", "1"])
        .output()
        .map_err(|e| e.to_string())?;
    let on = String::from_utf8_lossy(&out.stdout).contains("\"SleepDisabled\" = Yes");
    if on {
        hold_screen();
    } else {
        release_screen();
    }
    Ok(on)
}

/// Asks for an administrator password; cancelling changes nothing.
#[cfg(target_os = "macos")]
fn write(on: bool) -> Result<(), String> {
    let script = format!(
        "do shell script \"/usr/bin/pmset -a disablesleep {}\" with administrator privileges",
        u8::from(on)
    );
    let out = crate::proc::command("/usr/bin/osascript")
        .args(["-e", &script])
        .output()
        .map_err(|e| e.to_string())?;
    let error = String::from_utf8_lossy(&out.stderr);
    if out.status.success() {
        if on {
            hold_screen();
        } else {
            release_screen();
        }
        Ok(())
    } else if error.contains("-128") {
        Ok(())
    } else {
        Err(error.trim().to_string())
    }
}

/// Holds system and screen awake until dropped: Windows ends a hold together with its thread.
/// `hold` returns once Windows has taken it.
#[cfg(windows)]
pub struct Hold {
    _stop: std::sync::mpsc::Sender<()>,
}

#[cfg(windows)]
pub fn hold() -> Hold {
    use windows_sys::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
    };
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    let (holds, held) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let flags = ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED;
        let before = unsafe { SetThreadExecutionState(flags) };
        let _ = holds.send(before != 0);
        let _ = stopped.recv();
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    });
    if held.recv() != Ok(true) {
        eprintln!("shellrunner: Windows does not keep the computer awake");
    }
    Hold { _stop: stop }
}

#[cfg(not(target_os = "macos"))]
fn read() -> Result<bool, String> {
    Err("Only on macOS".into())
}

#[cfg(not(target_os = "macos"))]
fn write(_: bool) -> Result<(), String> {
    Err("Only on macOS".into())
}

#[tauri::command]
pub async fn sleep_disabled(webview: tauri::Webview) -> Result<bool, String> {
    if webview.label() != "main" {
        return Err("Not allowed".into());
    }
    read()
}

/// Returns the state afterwards.
#[tauri::command]
pub async fn set_sleep_disabled(webview: tauri::Webview, on: bool) -> Result<bool, String> {
    if webview.label() != "main" {
        return Err("Not allowed".into());
    }
    tauri::async_runtime::spawn_blocking(move || write(on).and_then(|()| read()))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::{holds_all, CAFFEINATE};

    #[test]
    fn the_screen_is_held_awake_not_only_the_system() {
        assert!(
            CAFFEINATE.contains(&"-d"),
            "display sleep, dimming and the lock after it"
        );
        assert!(CAFFEINATE.contains(&"-i"), "idle sleep of the system");
    }

    #[test]
    fn only_a_caffeinate_with_every_option_counts_as_holding() {
        assert!(holds_all("/usr/bin/caffeinate -d -i"));
        assert!(!holds_all("/usr/bin/caffeinate -i"));
        assert!(!holds_all("/usr/bin/caffeinate -i -w 660"));
        assert!(!holds_all("/usr/bin/caffeinate -d -i -t 300"));
        assert!(!holds_all("/bin/sleep 100"));
    }
}
