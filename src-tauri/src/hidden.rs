//! `run-hidden`: a program on a desktop of its own, so that no window of it reaches the user.

const USAGE: &str = "usage: shellrunner run-hidden [--timeout SECONDS] -- <program> [argument...]";
/// The exit code after a timeout.
#[cfg(windows)]
const TIMED_OUT: i32 = 124;
/// The exit code when the program could not be run at all.
const FAILED: i32 = 125;

#[derive(Debug, PartialEq)]
struct Call {
    timeout: Option<u64>,
    program: String,
    args: Vec<String>,
}

fn parse(args: &[String]) -> Option<Call> {
    let mut rest = args.iter();
    let mut timeout = None;
    loop {
        match rest.next()?.as_str() {
            "--timeout" => timeout = Some(rest.next()?.parse().ok().filter(|s| *s > 0)?),
            "--" => break,
            _ => return None,
        }
    }
    Some(Call {
        timeout,
        program: rest.next()?.clone(),
        args: rest.cloned().collect(),
    })
}

pub fn run(args: &[String]) -> i32 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    let Some(call) = parse(args) else {
        eprintln!("{USAGE}");
        return 2;
    };
    match start(&call) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("run-hidden: {error}");
            FAILED
        }
    }
}

#[cfg(not(windows))]
fn start(_: &Call) -> Result<i32, String> {
    Err("only Windows has separate desktops; run the program headless instead".into())
}

/// The argument as `CommandLineToArgvW` reads it back.
#[cfg(any(windows, test))]
fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '"']) {
        return arg.into();
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        out.push(c);
    }
    out.extend(std::iter::repeat_n('\\', slashes));
    out.push('"');
    out
}

/// The argument for the line of a batch file, quoted as Rust's standard library does it: backslashes
/// before a quote are doubled, and `%` is followed by an empty variable so that nothing expands.
#[cfg(any(windows, test))]
fn quote_for_cmd(arg: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', slashes));
                out.push('"');
                slashes = 0;
            }
            '%' => {
                out.push_str("%%cd:~,");
                slashes = 0;
            }
            _ => slashes = 0,
        }
        out.push(c);
    }
    out.extend(std::iter::repeat_n('\\', slashes));
    out.push('"');
    out
}

/// The command line that runs `program`, through `cmd` if it is a batch file.
#[cfg(any(windows, test))]
fn command_line(program: &str, args: &[String]) -> String {
    let all = std::iter::once(program).chain(args.iter().map(String::as_str));
    let lower = program.to_ascii_lowercase();
    if lower.ends_with(".cmd") || lower.ends_with(".bat") {
        let inner: Vec<String> = all.map(quote_for_cmd).collect();
        return format!("cmd.exe /e:ON /v:OFF /d /s /c \"{}\"", inner.join(" "));
    }
    all.map(quote).collect::<Vec<_>>().join(" ")
}

/// The file `program` means, looked up on the PATH as a shell does it.
#[cfg(windows)]
fn resolve(program: &str) -> Option<std::path::PathBuf> {
    use std::path::{Path, PathBuf};
    let extensions = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    let exact = Path::new(program).extension().map(|_| "");
    let endings: Vec<&str> = exact
        .into_iter()
        .chain(extensions.split(';').filter(|e| !e.is_empty()))
        .collect();
    let folders: Vec<PathBuf> = if program.contains(['\\', '/']) {
        vec![PathBuf::new()]
    } else {
        std::env::split_paths(&std::env::var_os("PATH")?).collect()
    };
    folders
        .iter()
        .flat_map(|folder| {
            endings
                .iter()
                .map(move |end| folder.join(format!("{program}{end}")))
        })
        .find(|file| file.is_file())
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::StationsAndDesktops::{CloseDesktop, HDESK};

    pub struct Owned(pub HANDLE);
    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    pub struct Desktop(pub HDESK);
    impl Drop for Desktop {
        fn drop(&mut self) {
            unsafe { CloseDesktop(self.0) };
        }
    }
}

/// Runs the program on a new desktop inside a job that ends with this process, so that nothing
/// stays behind however this process ends, and returns its exit code.
#[cfg(windows)]
fn start(call: &Call) -> Result<i32, String> {
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{
        SetHandleInformation, GENERIC_ALL, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE,
        WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_CHAR};
    use windows_sys::Win32::System::Console::{
        GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
        JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
        TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::StationsAndDesktops::CreateDesktopW;
    use windows_sys::Win32::System::Threading::{
        CreateProcessW, GetExitCodeProcess, ResumeThread, TerminateProcess, WaitForSingleObject,
        CREATE_NO_WINDOW, CREATE_SUSPENDED, INFINITE, PROCESS_INFORMATION, STARTF_USESTDHANDLES,
        STARTUPINFOW,
    };
    let failed = |what: &str| format!("{what}: {}", std::io::Error::last_os_error());
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };

    let file = resolve(&call.program).ok_or(format!("{} was not found", call.program))?;
    let line = command_line(&file.to_string_lossy(), &call.args);
    let mut line = wide(&line);
    let mut name = wide(&format!("shellrunner-hidden-{}", std::process::id()));

    let desktop = unsafe { CreateDesktopW(name.as_ptr(), null(), null(), 0, GENERIC_ALL, null()) };
    if desktop.is_null() {
        return Err(failed("no desktop of its own"));
    }
    let _desktop = win::Desktop(desktop);

    let job = unsafe { CreateJobObjectW(null(), null()) };
    if job.is_null() {
        return Err(failed("no job"));
    }
    let job = win::Owned(job);
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let set = unsafe {
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        )
    };
    if set == 0 {
        return Err(failed("the job takes no limit"));
    }

    let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
    startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    startup.lpDesktop = name.as_mut_ptr();
    startup.dwFlags = STARTF_USESTDHANDLES;
    let inherited = |id| {
        let handle = unsafe { GetStdHandle(id) };
        if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
            unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
        }
        handle
    };
    startup.hStdInput = inherited(STD_INPUT_HANDLE);
    startup.hStdOutput = inherited(STD_OUTPUT_HANDLE);
    startup.hStdError = inherited(STD_ERROR_HANDLE);
    // A console program that writes into a console of ours has to stay in it.
    let in_console = unsafe { GetFileType(startup.hStdOutput) } == FILE_TYPE_CHAR;
    let console = if in_console { 0 } else { CREATE_NO_WINDOW };

    let mut process: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let started = unsafe {
        CreateProcessW(
            null(),
            line.as_mut_ptr(),
            null(),
            null(),
            1,
            CREATE_SUSPENDED | console,
            null_mut(),
            null(),
            &startup,
            &mut process,
        )
    };
    if started == 0 {
        return Err(failed(&format!("could not start {}", file.display())));
    }
    let (child, thread) = (win::Owned(process.hProcess), win::Owned(process.hThread));
    if unsafe { AssignProcessToJobObject(job.0, child.0) } == 0 {
        let error = failed("could not keep hold of the program");
        unsafe { TerminateProcess(child.0, 1) };
        return Err(error);
    }
    unsafe { ResumeThread(thread.0) };

    let wait = call.timeout.map_or(INFINITE, |seconds| {
        u32::try_from(seconds.saturating_mul(1000)).unwrap_or(INFINITE - 1)
    });
    let waited = unsafe { WaitForSingleObject(child.0, wait) };
    let mut code = 0u32;
    let result = match waited {
        WAIT_OBJECT_0 if unsafe { GetExitCodeProcess(child.0, &mut code) } != 0 => Ok(code as i32),
        WAIT_TIMEOUT => {
            eprintln!("run-hidden: ended after the timeout");
            Ok(TIMED_OUT)
        }
        _ => Err(failed("could not wait for the program")),
    };

    unsafe { TerminateJobObject(job.0, 1) };
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let mut accounting: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        let asked = unsafe {
            QueryInformationJobObject(
                job.0,
                JobObjectBasicAccountingInformation,
                (&raw mut accounting).cast(),
                std::mem::size_of_val(&accounting) as u32,
                null_mut(),
            )
        };
        if asked == 0 || accounting.ActiveProcesses == 0 || Instant::now() >= until {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(all: &[&str]) -> Vec<String> {
        all.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn the_program_stands_behind_the_options_and_two_dashes() {
        let call = parse(&words(&["--timeout", "5", "--", "app", "--", "-x"])).unwrap();
        assert_eq!(
            call,
            Call {
                timeout: Some(5),
                program: "app".into(),
                args: words(&["--", "-x"]),
            }
        );
        for wrong in [
            &[][..],
            &["app"],
            &["--"],
            &["--timeout", "0", "--", "app"],
            &["--timeout", "--", "app"],
        ] {
            assert_eq!(parse(&words(wrong)), None, "{wrong:?}");
        }
    }

    #[test]
    fn arguments_keep_their_spaces_quotes_and_backslashes() {
        let line = command_line(
            r"C:\a b\app.exe",
            &words(&["plain", "two words", r#"say "hi""#, r"ends\ ", ""]),
        );
        assert_eq!(
            line,
            r#""C:\a b\app.exe" plain "two words" "say \"hi\"" "ends\ " """#
        );
    }

    #[test]
    fn a_batch_file_runs_through_cmd() {
        assert_eq!(
            command_line("pnpm.CMD", &words(&["a&b"])),
            r#"cmd.exe /e:ON /v:OFF /d /s /c ""pnpm.CMD" "a&b"""#
        );
        assert_eq!(
            command_line("x.bat", &words(&[r"C:\my dir\", r#"a\"b"#, "%PATH%"])),
            r#"cmd.exe /e:ON /v:OFF /d /s /c ""x.bat" "C:\my dir\\" "a\\""b" "%%cd:~,%PATH%%cd:~,%"""#
        );
    }
}
