use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const NAME: &str = if cfg!(windows) {
    "shellrunner-host.exe"
} else {
    "shellrunner-host"
};

/// Where the copy of the program that the host runs from is.
pub fn host_path() -> PathBuf {
    crate::paths::data_dir().join("host").join(NAME)
}

fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.arg("host")
        .env_remove("SHELLRUNNER_PANE")
        .env_remove("SHELLRUNNER_BUS")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("NO_COLOR")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(home) = dirs::home_dir() {
        cmd.current_dir(home);
    }
    cmd
}

/// Starts the session host apart from this process and its job.
pub fn start_host() -> Result<(), String> {
    let mut program = host_path();
    if let Err(e) = crate::install::copy_program(&program) {
        eprintln!("shellrunner: could not copy the host: {e}");
        if !program.is_file() {
            program = std::env::current_exe().map_err(|e| e.to_string())?;
        }
    }
    let mut cmd = command(&program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        const NEW_GROUP: u32 = 0x0000_0200;
        const BREAKAWAY: u32 = 0x0100_0000;
        cmd.creation_flags(NO_WINDOW | NEW_GROUP | BREAKAWAY);
        if cmd.spawn().is_ok() {
            return Ok(());
        }
        cmd = command(&program);
        cmd.creation_flags(NO_WINDOW | NEW_GROUP);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not start the session host: {e}"))
}
