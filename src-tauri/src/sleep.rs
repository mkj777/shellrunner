//! macOS only: whether the MacBook stays awake with its lid closed (`pmset disablesleep`).

#[cfg(target_os = "macos")]
fn read() -> Result<bool, String> {
    let out = std::process::Command::new("/usr/sbin/ioreg")
        .args(["-r", "-c", "IOPMrootDomain", "-d", "1"])
        .output()
        .map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).contains("\"SleepDisabled\" = Yes"))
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
    if out.status.success() || error.contains("-128") {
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
