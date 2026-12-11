//! macOS only: whether the MacBook stays awake with its lid closed (`pmset disablesleep`) and
//! keeps its screen on, undimmed and unlocked (a `caffeinate` that outlives the app).

/// What the process that keeps the screen on holds: the display and the idle system.
#[cfg(any(target_os = "macos", test))]
const CAFFEINATE: [&str; 2] = ["-d", "-i"];

#[cfg(target_os = "macos")]
fn pid_file() -> std::path::PathBuf {
    crate::paths::data_dir().join("awake.pid")
}

#[cfg(target_os = "macos")]
fn holder() -> Option<u32> {
    let pid: u32 = std::fs::read_to_string(pid_file())
        .ok()?
        .trim()
        .parse()
        .ok()?;
    let out = std::process::Command::new("/bin/ps")
        .args(["-p", &pid.to_string(), "-o", "comm="])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .contains("caffeinate")
        .then_some(pid)
}

#[cfg(target_os = "macos")]
static HOLDING: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(target_os = "macos")]
fn hold_screen() {
    use std::os::unix::process::CommandExt;
    let _one = HOLDING.lock().unwrap_or_else(|e| e.into_inner());
    if holder().is_some() {
        return;
    }
    let child = std::process::Command::new("/usr/bin/caffeinate")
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
    if let Some(pid) = holder() {
        let _ = std::process::Command::new("/bin/kill")
            .arg(pid.to_string())
            .output();
    }
    let _ = std::fs::remove_file(pid_file());
}

#[cfg(target_os = "macos")]
fn read() -> Result<bool, String> {
    let out = std::process::Command::new("/usr/sbin/ioreg")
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
    let out = std::process::Command::new("/usr/bin/osascript")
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
    use super::CAFFEINATE;

    #[test]
    fn the_screen_is_held_awake_not_only_the_system() {
        assert!(
            CAFFEINATE.contains(&"-d"),
            "display sleep, dimming and the lock after it"
        );
        assert!(CAFFEINATE.contains(&"-i"), "idle sleep of the system");
    }
}
