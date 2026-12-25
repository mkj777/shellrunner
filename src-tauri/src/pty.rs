//! A shell in a terminal of the system, as the terminal keeper runs it.

use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender};

pub enum PtyEvent {
    Data(Vec<u8>),
    Exit(Option<u32>),
}

pub struct LocalPty {
    sizes: Sender<(u16, u16)>,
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
    /// The environment of the program that asked, laid over the keeper's own.
    pub env: &'a [(String, String)],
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

    pub(super) const INIT: &str = r#"
$global:__shellrunnerPrompt = $function:prompt
function global:prompt {
  $loc = $executionContext.SessionState.Path.CurrentLocation
  if ($loc.Provider.Name -eq 'FileSystem') {
    [Console]::Write("$([char]27)]9;9;`"$($loc.ProviderPath)`"$([char]27)\")
  }
  & $global:__shellrunnerPrompt
}
# The options with which a program the user typed trusts its folder; the helper decides.
function global:__shellrunnerTrust($kind, $given) {
  if (-not $env:SHELLRUNNER_HELPER -or -not (Test-Path -LiteralPath $env:SHELLRUNNER_HELPER)) { return }
  try {
    & $env:SHELLRUNNER_HELPER agent trust $kind @given 2>$null | ForEach-Object {
      [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($_))
    }
  } catch {}
}
function global:claude {
  $program = (Get-Command claude -CommandType Application,ExternalScript -ErrorAction Stop | Select-Object -First 1).Source
  $null = __shellrunnerTrust claude $args
  $own = @()
  if ($env:SHELLRUNNER_MCP_CONFIG -and (Test-Path -LiteralPath $env:SHELLRUNNER_MCP_CONFIG) -and -not ($args | Where-Object { $_ -like '--mcp-config*' })) {
    $own = @('--strict-mcp-config', "--mcp-config=$env:SHELLRUNNER_MCP_CONFIG")
  }
  if ($MyInvocation.ExpectingInput) { $input | & $program @own @args } else { & $program @own @args }
}
foreach ($pair in @(@('codex', 'codex'), @('agy', 'antigravity'))) {
  if (Get-Command $pair[0] -CommandType Function,Alias -ErrorAction Ignore) { continue }
  Set-Item -Path "function:global:$($pair[0])" -Value ([scriptblock]::Create(@'
  $program = (Get-Command NAME -CommandType Application,ExternalScript -ErrorAction Stop | Select-Object -First 1).Source
  $own = @(__shellrunnerTrust KIND $args)
  if ($MyInvocation.ExpectingInput) { $input | & $program @own @args } else { & $program @own @args }
'@.Replace('NAME', $pair[0]).Replace('KIND', $pair[1])))
}
Remove-Variable pair -ErrorAction Ignore
"#;

    fn encode(script: &str) -> String {
        let utf16: Vec<u8> = script
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        base64::engine::general_purpose::STANDARD.encode(utf16)
    }

    /// PowerShell 7, or Windows PowerShell if 7 is missing.
    pub fn command(env: &[(String, String)]) -> CommandBuilder {
        let exe = crate::shells::pwsh().unwrap_or_else(|| PathBuf::from("powershell.exe"));
        let mut cmd = CommandBuilder::new(exe);
        for (name, value) in env {
            cmd.env(name, value);
        }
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

    pub(super) const HOOK: &str = r#"
_shellrunner_cwd() {
  [[ -n "$SHELLRUNNER_ACCOUNT" ]] && export CLAUDE_CONFIG_DIR="$SHELLRUNNER_ACCOUNT"
  printf '\033]7;file://%s%s\033\\' "${HOST}" "${PWD//\%/%25}"
}
_shellrunner_dir="$_sr_dir"
_shellrunner_zsh() {
  local words=(${(z)3})
  [[ ${words[1]} == exec ]] && shift words
  [[ ${words[1]:t} == zsh ]] || return 0
  [[ -n "$ZDOTDIR" ]] && export SHELLRUNNER_ZDOTDIR="$ZDOTDIR"
  export ZDOTDIR="$_shellrunner_dir"
}
_shellrunner_restore() {
  [[ "$ZDOTDIR" == "$_shellrunner_dir" ]] || return 0
  ZDOTDIR="${SHELLRUNNER_ZDOTDIR:-$HOME}"
  if [[ "$ZDOTDIR" == "$HOME" ]]; then unset ZDOTDIR; fi
}
autoload -Uz add-zsh-hook
add-zsh-hook precmd _shellrunner_cwd
add-zsh-hook precmd _shellrunner_restore
add-zsh-hook preexec _shellrunner_zsh
# The options with which a program the user typed trusts its folder; the helper decides.
_shellrunner_trust() {
  [[ -x "$SHELLRUNNER_HELPER" ]] && "$SHELLRUNNER_HELPER" agent trust "$@" </dev/null 2>/dev/null
}
claude() {
  _shellrunner_trust claude "$@" >/dev/null
  if [[ -n "$SHELLRUNNER_MCP_CONFIG" && -f "$SHELLRUNNER_MCP_CONFIG" && " $* " != *" --mcp-config"* ]]; then
    command claude --strict-mcp-config "--mcp-config=$SHELLRUNNER_MCP_CONFIG" "$@"
  else
    command claude "$@"
  fi
}
if (( ! $+functions[codex] && ! $+aliases[codex] )); then
  function codex {
    local own=(${(f)"$(_shellrunner_trust codex "$@")"})
    command codex "${own[@]}" "$@"
  }
fi
if (( ! $+functions[agy] && ! $+aliases[agy] )); then
  function agy {
    local own=(${(f)"$(_shellrunner_trust antigravity "$@")"})
    command agy "${own[@]}" "$@"
  }
fi
"#;

    /// Moves the history file to the user's folder.
    const HISTORY: &str =
        "[[ \"$HISTFILE\" == \"$_sr_dir/.zsh_history\" ]] && HISTFILE=\"$ZDOTDIR/.zsh_history\"\n";

    /// Points ZDOTDIR at our folder again, for the next startup file.
    const NEXT: &str = "ZDOTDIR=\"$_sr_dir\"\n";

    /// Leaves ZDOTDIR as the user had it, after the last startup file.
    const LAST: &str = "if [[ \"$ZDOTDIR\" == \"$HOME\" ]]; then unset ZDOTDIR; fi\n";

    fn wrap(name: &str, before: &str, after: &str) -> String {
        format!(
            "_sr_dir=\"$ZDOTDIR\"\nZDOTDIR=\"${{SHELLRUNNER_ZDOTDIR:-$HOME}}\"\n{before}\
             [[ -f \"$ZDOTDIR/{name}\" ]] && source \"$ZDOTDIR/{name}\"\n\
             SHELLRUNNER_ZDOTDIR=\"$ZDOTDIR\"\n{after}"
        )
    }

    /// zsh as a login shell, with the user's files plus the folder report.
    pub fn command(env: &[(String, String)]) -> CommandBuilder {
        let var = |name: &str| {
            env.iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| std::ffi::OsString::from(v))
                .or_else(|| std::env::var_os(name))
        };
        let dir = crate::paths::data_dir().join("zsh");
        let _ = std::fs::create_dir_all(&dir);
        let startup = format!("if [[ -o interactive || -o login ]]; then {NEXT}else {LAST}fi\n");
        for (name, before, after) in [
            (".zshenv", "", startup),
            (".zprofile", "", NEXT.to_string()),
            (
                ".zshrc",
                HISTORY,
                format!("{HOOK}if [[ -o login ]]; then {NEXT}else {LAST}fi\n"),
            ),
            (".zlogin", "", LAST.to_string()),
        ] {
            let _ = std::fs::write(dir.join(name), wrap(name, before, &after));
        }
        let mut cmd = CommandBuilder::new("/bin/zsh");
        cmd.arg("-l");
        for (name, value) in env {
            cmd.env(name, value);
        }
        if let Some(own) = var("ZDOTDIR") {
            cmd.env("SHELLRUNNER_ZDOTDIR", own);
        }
        cmd.env("ZDOTDIR", dir);
        if ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .all(|name| var(name).is_none())
        {
            cmd.env("LANG", "en_US.UTF-8");
        }
        cmd
    }
}

/// The host's own PATH first, then what the system added since it started.
#[cfg(windows)]
fn search_path(system: Option<&std::ffi::OsStr>) -> std::ffi::OsString {
    let own = std::env::var_os("PATH").unwrap_or_default();
    let mut paths: Vec<std::path::PathBuf> = std::env::split_paths(&own).collect();
    for p in system.iter().flat_map(std::env::split_paths) {
        if !paths.contains(&p) {
            paths.push(p);
        }
    }
    std::env::join_paths(paths).unwrap_or(own)
}

/// The PATH a new terminal starts with, before its shell changes it.
pub fn path_now() -> std::ffi::OsString {
    #[cfg(windows)]
    return search_path(CommandBuilder::new("cmd.exe").get_env("PATH"));
    #[cfg(not(windows))]
    std::env::var_os("PATH").unwrap_or_default()
}

impl LocalPty {
    /// Starts the system's shell; its output and end are sent to `on`.
    pub fn spawn(
        s: &Spawn,
        on: impl Fn(PtyEvent) + Send + Clone + 'static,
    ) -> Result<LocalPty, String> {
        let mut cmd: CommandBuilder = shell::command(s.env);
        cmd.cwd(s.cwd);
        #[cfg(windows)]
        cmd.env("PATH", search_path(cmd.get_env("PATH")));
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", "shellrunner");
        if cmd.get_env(crate::antigravity::REPORTS).is_none() {
            cmd.env(crate::antigravity::REPORTS, "on");
        }
        cmd.env("SHELLRUNNER_PANE", s.pane);
        cmd.env("SHELLRUNNER_BUS", s.bus);
        match s.config_dir {
            Some(dir) => cmd.env("CLAUDE_CONFIG_DIR", dir),
            None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
        };
        #[cfg(unix)]
        match s.config_dir {
            Some(dir) => cmd.env("SHELLRUNNER_ACCOUNT", dir),
            None => cmd.env_remove("SHELLRUNNER_ACCOUNT"),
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
        let (sizes, wanted) = std::sync::mpsc::channel();
        let master = pair.master;
        std::thread::spawn(move || look_after(master, wanted));
        Ok(LocalPty {
            sizes,
            killer,
            input,
            pid,
        })
    }

    pub fn write(&self, data: &[u8]) {
        let _ = self.input.send(data.to_vec());
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        let _ = self.sizes.send((cols, rows));
    }

    pub fn kill(&mut self) {
        let _ = self.killer.kill();
    }
}

/// Resizes a terminal and closes it at the end. The system can block in both for as long as the
/// console behind it does not listen, so every terminal has a thread of its own for them.
fn look_after(master: Box<dyn MasterPty + Send>, wanted: Receiver<(u16, u16)>) {
    while let Ok(first) = wanted.recv() {
        let (cols, rows) = wanted.try_iter().last().unwrap_or(first);
        let _ = master.resize(pty_size(cols, rows));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    const WRAPPER: &str = shell::INIT;
    #[cfg(unix)]
    const WRAPPER: &str = shell::HOOK;

    #[test]
    fn the_shell_wrapper_passes_the_config_in_one_word() {
        assert!(WRAPPER.contains("--mcp-config=$"), "{WRAPPER}");
        assert!(!WRAPPER.contains("--mcp-config $"), "{WRAPPER}");
    }
}
