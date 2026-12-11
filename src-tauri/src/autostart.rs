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

/// The value of the Windows Run key.
#[cfg(any(windows, test))]
pub fn run_value(program: &Path) -> String {
    format!("\"{}\" host", program.display())
}

#[cfg(windows)]
fn write(program: &Path, on: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut cmd = std::process::Command::new("reg.exe");
    if on {
        cmd.args(["add", KEY, "/v", "shellrunner", "/t", "REG_SZ", "/d"])
            .arg(run_value(program))
            .arg("/f");
    } else {
        cmd.args(["delete", KEY, "/v", "shellrunner", "/f"]);
    }
    let out = cmd
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| e.to_string())?;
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
            run_value(Path::new(r"C:\a b\shellrunner-host.exe")),
            r#""C:\a b\shellrunner-host.exe" host"#
        );
        let p = plist(Path::new("/Users/m/a&b/shellrunner-host"));
        assert!(
            p.contains("<string>/Users/m/a&amp;b/shellrunner-host</string><string>host</string>")
        );
        assert!(p.contains("<key>RunAtLoad</key><true/>"));
    }
}
