use std::path::Path;

#[cfg(any(unix, test))]
pub const LABEL: &str = "dev.shellrunner.host";

/// The LaunchAgent that starts the session host at login.
#[cfg(any(unix, test))]
pub fn plist(program: &Path) -> String {
    let program = program
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key><string>{LABEL}</string>\n  <key>ProgramArguments</key><array><string>{program}</string><string>host</string></array>\n  <key>RunAtLoad</key><true/>\n</dict>\n</plist>\n"
    )
}

/// The value of the Windows Run key: the whole app without a window, else only the host.
#[cfg(any(windows, test))]
pub fn run_value(program: &Path, app: Option<&Path>) -> String {
    match app {
        Some(app) => format!("\"{}\" --hidden", app.display()),
        None => format!("\"{}\" host", program.display()),
    }
}

/// The installed app, as the window app noted it.
#[cfg(any(windows, test))]
pub fn noted_app() -> Option<std::path::PathBuf> {
    let path = std::fs::read_to_string(crate::paths::app_file()).ok()?;
    Some(std::path::PathBuf::from(path.trim())).filter(|p| p.is_file())
}

/// Notes where this app is installed.
pub fn note_app() {
    if cfg!(debug_assertions) || crate::paths::is_isolated() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::write(crate::paths::app_file(), exe.to_string_lossy().as_bytes());
    }
}

#[cfg(windows)]
fn write(program: &Path, on: bool) -> Result<(), String> {
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut cmd = crate::proc::command("reg.exe");
    if on {
        cmd.args(["add", KEY, "/v", "shellrunner", "/t", "REG_SZ", "/d"])
            .arg(run_value(program, noted_app().as_deref()))
            .arg("/f");
    } else {
        cmd.args(["delete", KEY, "/v", "shellrunner", "/f"]);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() || !on {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(unix)]
fn write(program: &Path, on: bool) -> Result<(), String> {
    let file = dirs::home_dir()
        .ok_or("User folder not found")?
        .join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist"));
    if !on {
        let _ = std::fs::remove_file(file);
        return Ok(());
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(file, plist(program)).map_err(|e| e.to_string())
}

/// Registers or removes the start at login; left alone by dev and test runs.
pub fn set(program: &Path, on: bool) -> Result<(), String> {
    if cfg!(debug_assertions) || crate::paths::is_isolated() {
        return Ok(());
    }
    write(program, on)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_is_what_starts_at_login() {
        assert_eq!(
            run_value(Path::new(r"C:\a b\shellrunner-host.exe"), None),
            r#""C:\a b\shellrunner-host.exe" host"#
        );
        assert_eq!(
            run_value(
                Path::new(r"C:\a b\shellrunner-host.exe"),
                Some(Path::new(r"C:\p\shellrunner.exe"))
            ),
            r#""C:\p\shellrunner.exe" --hidden"#
        );
        let p = plist(Path::new("/Users/m/a&b/shellrunner-host"));
        assert!(
            p.contains("<string>/Users/m/a&amp;b/shellrunner-host</string><string>host</string>")
        );
        assert!(p.contains("<key>RunAtLoad</key><true/>"));
    }
}
