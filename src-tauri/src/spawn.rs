use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Command, Stdio};

const NAME: &str = if cfg!(windows) {
    "shellrunner-host.exe"
} else {
    "shellrunner-host"
};

/// Where the copy of the program that the host runs from is.
pub fn host_path() -> PathBuf {
    crate::paths::host_dir().join(NAME)
}

const KEEPER: &str = if cfg!(windows) {
    "shellrunner-keeper.exe"
} else {
    "shellrunner-keeper"
};

/// Where the copy of the program that the keeper runs from is.
pub fn keeper_path() -> PathBuf {
    crate::paths::keeper_dir().join(KEEPER)
}

#[cfg(unix)]
fn command(program: &Path, mode: &str) -> Command {
    let mut cmd = crate::proc::command(program);
    cmd.arg(mode)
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
    start("host", host_path())
}

/// Starts the terminal keeper apart from this process and its job.
pub fn start_keeper() -> Result<(), String> {
    start("keeper", keeper_path())
}

fn start(mode: &str, copy: PathBuf) -> Result<(), String> {
    let mut program = copy;
    if let Err(e) = crate::install::copy_program(&program) {
        crate::log::note(&format!("could not copy the {mode}: {e}"));
        if !program.is_file() {
            program = std::env::current_exe().map_err(|e| e.to_string())?;
        }
    }
    #[cfg(windows)]
    return detached(&program, mode);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let mut cmd = command(&program, mode);
        cmd.process_group(0);
        cmd.spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not start the {mode}: {e}"))
    }
}

/// Starts the program without a window, in a group of its own, outside this process's job and
/// without any handle of this process, so that whoever waits on our pipes does not wait on it.
#[cfg(windows)]
fn detached(program: &Path, mode: &str) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        CreateProcessW, CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW,
        CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, STARTUPINFOW,
    };
    const WITHOUT: [&str; 5] = [
        "SHELLRUNNER_PANE",
        "SHELLRUNNER_BUS",
        "CLAUDE_CONFIG_DIR",
        "NO_COLOR",
        "WEBVIEW2_USER_DATA_FOLDER",
    ];
    let wide = |text: &std::ffi::OsStr| -> Vec<u16> { text.encode_wide().chain([0]).collect() };
    let mut line = wide(std::ffi::OsStr::new(&format!(
        "\"{}\" {mode}",
        program.display()
    )));
    let mut environment: Vec<u16> = Vec::new();
    for (name, value) in std::env::vars_os().filter(|(n, _)| {
        !WITHOUT
            .iter()
            .any(|w| n.to_string_lossy().eq_ignore_ascii_case(w))
    }) {
        environment.extend(name.encode_wide());
        environment.push(u16::from(b'='));
        environment.extend(value.encode_wide());
        environment.push(0);
    }
    environment.push(0);
    let folder = dirs::home_dir().map(|h| wide(h.as_os_str()));
    for breakaway in [CREATE_BREAKAWAY_FROM_JOB, 0] {
        let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
        startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut process: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        let started = unsafe {
            CreateProcessW(
                std::ptr::null(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                CREATE_NO_WINDOW
                    | CREATE_NEW_PROCESS_GROUP
                    | CREATE_UNICODE_ENVIRONMENT
                    | breakaway,
                environment.as_ptr().cast(),
                folder.as_ref().map_or(std::ptr::null(), |f| f.as_ptr()),
                &startup,
                &mut process,
            )
        };
        if started != 0 {
            unsafe {
                CloseHandle(process.hProcess);
                CloseHandle(process.hThread);
            }
            return Ok(());
        }
    }
    Err(format!(
        "Could not start the {mode}: {}",
        std::io::Error::last_os_error()
    ))
}
