use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

pub enum PtyEvent {
    Data(Vec<u8>),
    Exit(Option<u32>),
}

pub struct Pty {
    master: Box<dyn MasterPty + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    input: Sender<Vec<u8>>,
    pub pid: Option<u32>,
}

pub struct Spawn<'a> {
    pub cwd: &'a Path,
    pub cols: u16,
    pub rows: u16,
    pub config_dir: Option<&'a Path>,
    pub pane: &'a str,
    pub bus: &'a Path,
}

fn pty_size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows: rows.max(2),
        cols: cols.max(10),
        pixel_width: 0,
        pixel_height: 0,
    }
}

#[cfg(windows)]
mod shell {
    use base64::Engine;
    use portable_pty::CommandBuilder;
    use std::path::PathBuf;

    const INIT: &str = r#"
$global:__shellrunnerPrompt = $function:prompt
function global:prompt {
  $loc = $executionContext.SessionState.Path.CurrentLocation
  if ($loc.Provider.Name -eq 'FileSystem') {
    [Console]::Write("$([char]27)]9;9;`"$($loc.ProviderPath)`"$([char]27)\")
  }
  & $global:__shellrunnerPrompt
}
"#;

    fn encode(script: &str) -> String {
        let utf16: Vec<u8> = script
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        base64::engine::general_purpose::STANDARD.encode(utf16)
    }

    /// PowerShell 7, or Windows PowerShell if 7 is missing.
    pub fn command() -> CommandBuilder {
        let exe = crate::shells::pwsh().unwrap_or_else(|| PathBuf::from("powershell.exe"));
        let mut cmd = CommandBuilder::new(exe);
        cmd.arg("-NoLogo");
        if cfg!(debug_assertions) && std::env::var_os("SHELLRUNNER_NO_PROFILE").is_some() {
            cmd.arg("-NoProfile");
        }
        cmd.args(["-NoExit", "-EncodedCommand", &encode(INIT)]);
        cmd
    }
}

#[cfg(unix)]
mod shell {
    use portable_pty::CommandBuilder;

    const HOOK: &str = r#"
_shellrunner_cwd() { printf '\033]7;file://%s%s\033\\' "${HOST}" "${PWD}" }
autoload -Uz add-zsh-hook
add-zsh-hook precmd _shellrunner_cwd
"#;

    fn wrap(name: &str, extra: &str) -> String {
        format!(
            "_sr_dir=\"$ZDOTDIR\"\nZDOTDIR=\"${{SHELLRUNNER_ZDOTDIR:-$HOME}}\"\n\
             [[ -f \"$ZDOTDIR/{name}\" ]] && source \"$ZDOTDIR/{name}\"\n\
             SHELLRUNNER_ZDOTDIR=\"$ZDOTDIR\"\n{extra}ZDOTDIR=\"$_sr_dir\"\n"
        )
    }

    /// zsh as a login shell, with the user's files plus the folder report.
    pub fn command() -> CommandBuilder {
        let dir = crate::paths::data_dir().join("zsh");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join(".zshenv"), wrap(".zshenv", ""));
        let _ = std::fs::write(dir.join(".zprofile"), wrap(".zprofile", ""));
        let _ = std::fs::write(dir.join(".zshrc"), wrap(".zshrc", HOOK));
        let _ = std::fs::write(dir.join(".zlogin"), wrap(".zlogin", ""));
        let mut cmd = CommandBuilder::new("/bin/zsh");
        cmd.arg("-l");
        if let Some(own) = std::env::var_os("ZDOTDIR") {
            cmd.env("SHELLRUNNER_ZDOTDIR", own);
        }
        cmd.env("ZDOTDIR", dir);
        cmd
    }
}

/// The host's own PATH first, then what the system added since it started.
#[cfg(windows)]
fn search_path(system: Option<&std::ffi::OsStr>) -> std::ffi::OsString {
    let own = std::env::var_os("PATH").unwrap_or_default();
    let mut paths: Vec<PathBuf> = std::env::split_paths(&own).collect();
    for p in system.iter().flat_map(std::env::split_paths) {
        if !paths.contains(&p) {
            paths.push(p);
        }
    }
    std::env::join_paths(paths).unwrap_or(own)
}

impl Pty {
    /// Starts the system's shell; its output and end are sent to `on`.
    pub fn spawn(s: &Spawn, on: impl Fn(PtyEvent) + Send + Clone + 'static) -> Result<Pty, String> {
        let mut cmd: CommandBuilder = shell::command();
        cmd.cwd(s.cwd);
        #[cfg(windows)]
        cmd.env("PATH", search_path(cmd.get_env("PATH")));
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", "shellrunner");
        cmd.env("SHELLRUNNER_PANE", s.pane);
        cmd.env("SHELLRUNNER_BUS", s.bus);
        match s.config_dir {
            Some(dir) => cmd.env("CLAUDE_CONFIG_DIR", dir),
            None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
        };

        let pair = native_pty_system()
            .openpty(pty_size(s.cols, s.rows))
            .map_err(|e| format!("Could not open a terminal: {e}"))?;
        let mut child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("Could not start the shell: {e}"))?;
        drop(pair.slave);
        let killer = child.clone_killer();
        let pid = child.process_id();
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let mut writer = pair.master.take_writer().map_err(|e| e.to_string())?;

        let (input, rx) = std::sync::mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            for data in rx {
                if writer
                    .write_all(&data)
                    .and_then(|_| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        let output = on.clone();
        std::thread::spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            while let Ok(n @ 1..) = reader.read(&mut buf) {
                output(PtyEvent::Data(buf[..n].to_vec()));
            }
        });
        std::thread::spawn(move || {
            let code = child.wait().ok().map(|s| s.exit_code());
            on(PtyEvent::Exit(code));
        });
        Ok(Pty {
            master: pair.master,
            killer,
            input,
            pid,
        })
    }

    pub fn write(&self, data: &[u8]) {
        let _ = self.input.send(data.to_vec());
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        let _ = self.master.resize(pty_size(cols, rows));
    }

    pub fn kill(&mut self) {
        let _ = self.killer.kill();
    }
}

/// The folder a terminal starts in: the wanted one if it exists, else home.
pub fn start_folder(cwd: &str) -> PathBuf {
    Some(PathBuf::from(cwd))
        .filter(|p| p.is_dir())
        .or_else(dirs::home_dir)
        .unwrap_or_default()
}

/// Shell line that changes to `cwd`, sets or clears `var` and runs the program.
pub fn command_line(
    windows: bool,
    cwd: Option<&str>,
    var: &str,
    value: Option<&str>,
    argv: &[String],
) -> String {
    let flat = |s: &str| -> String {
        s.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect()
    };
    let (program, args) = argv
        .split_first()
        .map_or(("", &[][..]), |(p, a)| (p.as_str(), a));
    let mut out = String::new();
    if windows {
        let q = |s: &str| {
            format!(
                "'{}'",
                flat(s)
                    .replace(['\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}', '"'], "'")
                    .replace('\'', "''")
            )
        };
        if let Some(c) = cwd {
            out.push_str(&format!(
                "Set-Location -LiteralPath {} -ErrorAction Stop; ",
                q(c)
            ));
        }
        match value {
            Some(v) => out.push_str(&format!("$env:{var} = {}; ", q(v))),
            None => out.push_str(&format!("Remove-Item Env:{var} -ErrorAction Ignore; ")),
        }
        out.push_str(program);
        for a in args {
            out.push(' ');
            out.push_str(&q(a));
        }
    } else {
        let q = |s: &str| format!("'{}'", flat(s).replace('\'', r"'\''"));
        if let Some(c) = cwd {
            out.push_str(&format!("cd {} && ", q(c)));
        }
        match value {
            Some(v) => out.push_str(&format!("{var}={} ", q(v))),
            None => out.push_str(&format!("env -u {var} ")),
        }
        out.push_str(program);
        for a in args {
            out.push(' ');
            out.push_str(&q(a));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv() -> Vec<String> {
        vec![
            "claude".into(),
            "--resume".into(),
            "abc-123".into(),
            "it's \"done\"\nnext".into(),
        ]
    }

    #[test]
    fn zsh_line() {
        assert_eq!(
            command_line(
                false,
                Some("/Users/m/p q"),
                "CLAUDE_CONFIG_DIR",
                Some("/Users/m/.claude2"),
                &argv()
            ),
            r#"cd '/Users/m/p q' && CLAUDE_CONFIG_DIR='/Users/m/.claude2' claude '--resume' 'abc-123' 'it'\''s "done" next'"#
        );
        assert!(command_line(false, None, "CODEX_HOME", None, &argv())
            .starts_with("env -u CODEX_HOME claude"));
    }

    #[test]
    fn powershell_line() {
        assert_eq!(
            command_line(
                true,
                Some(r"C:\p"),
                "CLAUDE_CONFIG_DIR",
                Some(r"C:\Users\m\.claude2"),
                &argv()
            ),
            r"Set-Location -LiteralPath 'C:\p' -ErrorAction Stop; $env:CLAUDE_CONFIG_DIR = 'C:\Users\m\.claude2'; claude '--resume' 'abc-123' 'it''s ''done'' next'"
        );
        assert!(command_line(true, None, "CODEX_HOME", None, &argv())
            .starts_with("Remove-Item Env:CODEX_HOME -ErrorAction Ignore; claude"));
    }

    #[test]
    fn control_characters_are_never_typed() {
        let argv = vec![
            "claude".to_string(),
            "a\tb\u{3}c\u{15}d\u{1b}[e".to_string(),
        ];
        for windows in [true, false] {
            let line = command_line(windows, Some("/x\ty"), "V", Some("v\u{3}"), &argv);
            assert!(!line.chars().any(char::is_control), "{line:?}");
        }
    }
}
