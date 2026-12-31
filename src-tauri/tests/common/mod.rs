#![allow(dead_code)]

#[cfg(windows)]
pub mod tasks;

use serde_json::{json, Value};
use shellrunner_lib::identity;
use shellrunner_lib::proto::{Client, VERSION};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub const EXE: &str = env!("CARGO_BIN_EXE_shellrunner");

/// A session host with its own data and user folders.
pub struct Host {
    pub root: PathBuf,
    child: Option<Child>,
    envs: Vec<(String, String)>,
}

impl Host {
    pub fn dirs() -> Host {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("sr-it-{}-{n}-{nanos:x}", std::process::id()));
        for sub in ["data", "home", "bin", "work"] {
            std::fs::create_dir_all(root.join(sub)).unwrap();
        }
        Host {
            root,
            child: None,
            envs: Vec::new(),
        }
    }

    pub fn env(mut self, name: &str, value: &str) -> Host {
        self.set_env(name, value);
        self
    }

    pub fn set_env(&mut self, name: &str, value: &str) {
        self.envs.push((name.into(), value.into()));
    }

    pub fn start() -> Host {
        let mut h = Host::dirs();
        h.run();
        h
    }

    pub fn data(&self) -> PathBuf {
        self.root.join("data")
    }

    pub fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    pub fn work(&self) -> PathBuf {
        self.root.join("work")
    }

    pub fn bin(&self) -> PathBuf {
        self.root.join("bin")
    }

    fn command(&self) -> Command {
        self.command_of(EXE.as_ref())
    }

    fn command_of(&self, program: &std::path::Path) -> Command {
        let mut cmd = Command::new(program);
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![self.bin()];
        paths.extend(std::env::split_paths(&path));
        cmd.env("PATH", std::env::join_paths(paths).unwrap())
            .env("SHELLRUNNER_DATA", self.data())
            .env("SHELLRUNNER_HOME", self.home())
            .env("SHELLRUNNER_USAGE_URL", "http://127.0.0.1:1/")
            .env("SHELLRUNNER_CODEX_USAGE_URL", "http://127.0.0.1:1/")
            .env("SHELLRUNNER_NO_PROFILE", "1")
            .env("SHELLRUNNER_SWITCHED_SECS", "6")
            .env("SHELLRUNNER_TRUST_CLAIMED", "1")
            .env("SHELLRUNNER_OWNER", std::process::id().to_string())
            .env_remove("CLAUDE_CODE_MESSAGING_SOCKET")
            .env_remove("CLAUDE_CODE_MESSAGING_TOKEN")
            .env_remove("SHELLRUNNER_PANE")
            .env_remove("SHELLRUNNER_BUS")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .envs(self.envs.clone());
        cmd
    }

    pub fn run(&mut self) {
        self.run_from(EXE.as_ref());
    }

    /// Starts the host from its copy in the data folder, as the window does.
    pub fn run_copy(&mut self) {
        let name = if cfg!(windows) {
            "shellrunner-host.exe"
        } else {
            "shellrunner-host"
        };
        let copy = self.data().join("host-dev").join(name);
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        std::fs::copy(EXE, &copy).unwrap();
        self.run_from(&copy);
    }

    fn run_from(&mut self, program: &std::path::Path) {
        let log = std::fs::File::create(self.root.join("host.log")).unwrap();
        let child = self
            .command_of(program)
            .arg("host")
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        self.child = Some(child);
    }

    /// Starts the keeper on its own. `SHELLRUNNER_TEST_KEEPER` names the program of an older version.
    pub fn keeper(&self) -> Keeper {
        let program = std::env::var("SHELLRUNNER_TEST_KEEPER").unwrap_or(EXE.into());
        let mut cmd = Command::new(program);
        for (name, value) in self.command().get_envs() {
            match value {
                Some(value) => cmd.env(name, value),
                None => cmd.env_remove(name),
            };
        }
        cmd.arg("keeper")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Keeper(cmd.spawn().unwrap())
    }

    pub fn keeper_endpoint(&self) -> String {
        self.endpoint()
            .replace("shellrunner-", "shellrunner-keeper-")
    }

    /// Ends the host as a crash or a reboot would.
    pub fn kill(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    /// Waits for a host that ends by itself, so that Unix does not keep it as a zombie.
    pub fn wait(&mut self) {
        if let Some(mut c) = self.child.take() {
            let until = Instant::now() + PATIENCE;
            while c.try_wait().unwrap().is_none() {
                assert!(
                    Instant::now() < until,
                    "the host does not end\n{}",
                    self.log()
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    /// A command of the program, such as `quit`, that is not started yet.
    pub fn command_line(&self, command: &str) -> Command {
        let mut cmd = self.command();
        cmd.arg(command).stdout(Stdio::null()).stderr(Stdio::null());
        cmd
    }

    /// Ends the host and the keeper with every terminal, as a reboot does.
    pub fn reboot(&mut self) {
        self.kill();
        let _ = self.command().arg("quit").output();
    }

    /// Waits until the layout the host saved passes the check, so that a host that ends now knows
    /// it when it comes back.
    pub async fn saved(&self, what: &str, check: impl Fn(&Value) -> bool) {
        let file = self.data().join("state-dev").join("layout.json");
        let end = Instant::now() + PATIENCE;
        loop {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            let layout: Value = serde_json::from_str(&text).unwrap_or_default();
            if check(&layout) {
                return;
            }
            assert!(Instant::now() < end, "never saved: {what}\n{layout:#}");
            pause().await;
        }
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(self.root.join("host.log")).unwrap_or_default()
    }

    pub fn endpoint(&self) -> String {
        let out = self.command().arg("endpoint").output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    pub async fn connect(&self) -> Client {
        let endpoint = self.endpoint();
        let until = Instant::now() + Duration::from_secs(100);
        loop {
            let failed = match Client::connect(&endpoint).await {
                Ok(mut c) => {
                    match c
                        .request("hello", json!({"protocol": VERSION, "client": "window"}))
                        .await
                    {
                        Ok(_) => return c,
                        Err(e) => e.to_string(),
                    }
                }
                Err(e) => e.to_string(),
            };
            assert!(
                Instant::now() <= until,
                "host not reachable: {failed}\n{}",
                self.log()
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Runs a command of the program, such as `status`, and returns what it printed.
    pub fn cli(&self, args: &[&str]) -> String {
        self.cli_of(EXE.as_ref(), args)
    }

    /// The same with another program, such as the one of an older version.
    pub fn cli_of(&self, program: &std::path::Path, args: &[&str]) -> String {
        let out = self.command_of(program).args(args).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// This program with the version 0.0.9 written into it instead of 0.0.0, addresses left alone.
    pub fn other_version(&self) -> PathBuf {
        let mut program = std::fs::read(EXE).unwrap();
        let own = env!("CARGO_PKG_VERSION").as_bytes();
        let found: Vec<usize> = program
            .windows(own.len())
            .enumerate()
            .filter(|(_, part)| *part == own)
            .map(|(at, _)| at)
            .filter(|at| program[at - 1] != b'.' && program.get(at + own.len()) != Some(&b'.'))
            .collect();
        assert!(!found.is_empty());
        for at in found {
            program[at + own.len() - 1] = b'9';
        }
        let path = self.root.join("other-version.exe");
        std::fs::write(&path, program).unwrap();
        path
    }

    /// Runs the agent helper (hook or MCP server) as a pane would.
    pub fn helper(&self, args: &[&str], pane: &str, input: &str) -> String {
        let child = self.helper_child(args, pane, input);
        String::from_utf8_lossy(&child.wait_with_output().unwrap().stdout).into_owned()
    }

    /// The same, still running, for a hook that waits.
    pub fn helper_child(&self, args: &[&str], pane: &str, input: &str) -> std::process::Child {
        let mut child = self
            .command()
            .arg("agent")
            .args(args)
            .env("SHELLRUNNER_PANE", pane)
            .env("SHELLRUNNER_BUS", self.data().join("bus-dev"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child
    }

    /// Calls one MCP tool the way an agent in `pane` does.
    pub fn tool(&self, pane: &str, name: &str, args: Value) -> String {
        let req = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": name, "arguments": args}});
        let out = self.helper(&["mcp"], pane, &format!("{req}\n"));
        let v: Value = serde_json::from_str(out.trim()).unwrap_or_default();
        v["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .to_string()
    }

    /// Calls MCP methods the way the Claude desktop app does, outside any terminal.
    pub fn desktop(&self, requests: &[Value]) -> Vec<Value> {
        let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
        let mut child = self
            .command()
            .args(["agent", "mcp"])
            .env("SHELLRUNNER_DESKTOP", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        String::from_utf8_lossy(&child.wait_with_output().unwrap().stdout)
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    /// An MCP server that stays up, like the one inside a running Claude.
    pub fn mcp(&self, pane: &str) -> std::process::Child {
        self.command()
            .args(["agent", "mcp"])
            .env("SHELLRUNNER_PANE", pane)
            .env("SHELLRUNNER_BUS", self.data().join("bus-dev"))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    }

    /// Puts a stand-in for the Codex CLI on the PATH. A task that says
    /// "crash" ends without a result.
    pub fn fake_codex(&self) {
        std::fs::write(
            self.bin().join("codex.cmd"),
            "@pwsh -NoProfile -File \"%~dp0codex-fake.ps1\" %*\r\n",
        )
        .unwrap();
        std::fs::write(
            self.bin().join("codex-fake.ps1"),
            r#"$task = [Console]::In.ReadToEnd()
if ($env:SHELLRUNNER_TEST_LAG) { Start-Sleep -Milliseconds $env:SHELLRUNNER_TEST_LAG }
$out = $args[$args.IndexOf('-o') + 1]
if ($task -match 'crash') { Write-Host 'the model is not reachable'; exit 3 }
$images = Join-Path $env:SHELLRUNNER_HOME '.codex/generated_images'
New-Item -ItemType Directory -Force $images | Out-Null
Set-Content (Join-Path $images 'cat.png') 'png'
Set-Content $out "Done: $task"
"#,
        )
        .unwrap();
    }

    /// Puts stand-ins for the terminals of Codex and Antigravity on the PATH. Each runs as a
    /// process of the real name, reports like it, logs how it was started, keeps the lines typed
    /// into it and leaves on `/exit`.
    pub fn fake_agents(&self, kinds: &[&str]) {
        let place = self.bin().join("stand-in");
        std::fs::create_dir_all(&place).unwrap();
        std::fs::write(
            place.join("agent.ps1"),
            r#"$kind, $rest = $args
# Several stand-ins write one file at once, and Add-Content then loses a line.
function note($file, $line) {
  while ($true) {
    try { [IO.File]::AppendAllText($file, "$line`r`n"); return } catch { Start-Sleep -Milliseconds 20 }
  }
}
# SHELLRUNNER_TEST_LAG makes this stand-in as slow as a busy computer, in milliseconds.
function lag { if ($env:SHELLRUNNER_TEST_LAG) { Start-Sleep -Milliseconds $env:SHELLRUNNER_TEST_LAG } }
$call = [ordered]@{ kind = $kind; pane = $env:SHELLRUNNER_PANE; home = $env:CODEX_HOME
  cwd = (Get-Location).Path; args = @($rest) }
note (Join-Path $PSScriptRoot 'calls.jsonl') ($call | ConvertTo-Json -Compress)
lag
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$esc = [char]27
$rule = [string][char]0x2500 * 40
if (Test-Path (Join-Path $PSScriptRoot 'asks')) {
  Write-Host "Do you trust this folder?$esc]7501;state=blocked:kind=permission:id=trust:app=$kind$esc\"
  $null = [Console]::ReadLine()
  Write-Host -NoNewline "$esc]7501;state=clear:id=trust:app=$kind$esc\"
}
if ("$($rest[-1])" -like '*It stands in the file*') {
  Write-Host -NoNewline "$esc]7501;state=working:app=$kind$esc\"
  Start-Sleep -Seconds 1
}
while ($true) {
  Write-Host -NoNewline "$esc]7501;state=idle:app=$kind$esc\$esc[2J$esc[H$rule`r`n$([char]0x203a) $esc[9;1H$rule$esc[2;3H"
  $line = [Console]::ReadLine()
  if ($null -eq $line -or $line -eq '/exit') { exit }
  note (Join-Path $PSScriptRoot 'typed.txt') "$env:SHELLRUNNER_PANE $line"
  lag
}
"#,
        )
        .unwrap();
        std::fs::write(
            place.join("models.txt"),
            "gemini-carbon-low\tCarbon (Low)\ngemini-carbon-high\tCarbon (High)\n",
        )
        .unwrap();
        let shell = std::env::var("ComSpec").unwrap();
        for kind in kinds {
            let name = if *kind == "codex" { "codex" } else { "agy" };
            std::fs::copy(&shell, place.join(format!("{name}.exe"))).unwrap();
            let start = format!(
                "@if \"%~1\"==\"models\" (type \"%~dp0stand-in\\models.txt\" & exit /b)\r\n\
                 @\"%~dp0stand-in\\{name}.exe\" /d /c pwsh -NoProfile -File \"%~dp0stand-in\\agent.ps1\" {kind} %*\r\n"
            );
            std::fs::write(self.bin().join(format!("{name}.cmd")), start).unwrap();
        }
    }

    /// How the stand-ins of `fake_agents` were started in a terminal.
    pub fn agent_calls(&self, pane: &str) -> Vec<Value> {
        let log = self.bin().join("stand-in").join("calls.jsonl");
        let log = std::fs::read_to_string(log).unwrap_or_default();
        let calls = log.lines().filter_map(|l| serde_json::from_str(l).ok());
        calls.filter(|c: &Value| c["pane"] == pane).collect()
    }

    /// What was typed into the stand-ins of `fake_agents`.
    pub fn typed_to_agents(&self) -> String {
        let typed = std::fs::read(self.bin().join("stand-in").join("typed.txt"));
        String::from_utf8_lossy(&typed.unwrap_or_default()).into_owned()
    }

    /// Leaves only the stand-ins and what Windows, PowerShell and Git need on the PATH, so that no
    /// agent CLI of this computer is found.
    pub fn only_own_programs(&mut self) {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let agents = ["claude", "codex", "agy"];
        let has = |dir: &PathBuf| {
            agents.iter().any(|name| {
                ["exe", "cmd"]
                    .iter()
                    .any(|end| dir.join(format!("{name}.{end}")).exists())
            })
        };
        let rest = std::env::split_paths(&path).filter(|dir| !has(dir));
        let all = std::env::join_paths(std::iter::once(self.bin()).chain(rest)).unwrap();
        self.set_env("PATH", &all.to_string_lossy());
    }

    /// Creates a Claude account folder that is logged in.
    pub fn claude_account(&self, dir: &str) -> PathBuf {
        let p = self.home().join(dir);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(
            p.join(".credentials.json"),
            r#"{"claudeAiOauth":{"accessToken":"test-token","expiresAt":9999999999999,"subscriptionType":"max"}}"#,
        )
        .unwrap();
        std::fs::write(p.join(".claude.json"), "{}").unwrap();
        p
    }

    pub fn codex_account(&self, dir: &str) -> PathBuf {
        let p = self.home().join(dir);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(
            p.join("auth.json"),
            r#"{"tokens":{"access_token":"codex-token","account_id":"a"}}"#,
        )
        .unwrap();
        p
    }

    /// A signed-in Antigravity; its CLI answers `usage`, as the returned file for
    /// `SHELLRUNNER_ANTIGRAVITY_USAGE` says.
    pub fn antigravity_account(&self, usage: Value) -> PathBuf {
        let p = self.home().join(".gemini");
        std::fs::create_dir_all(p.join("antigravity-cli")).unwrap();
        std::fs::create_dir_all(p.join("config")).unwrap();
        std::fs::write(p.join("antigravity-unified-session"), "").unwrap();
        std::fs::write(p.join("config").join("mcp_config.json"), "").unwrap();
        let file = p.join("usage.json");
        std::fs::write(&file, usage.to_string()).unwrap();
        file
    }

    /// Puts a stand-in for Claude Code on the host's PATH. It reports through the
    /// real hooks, logs its calls and exits on `/exit`. With the file `fake-claude-no-commands`
    /// in the home, or started with `--disable-slash-commands`, it knows no `/exit` and ends on
    /// a second Ctrl+C.
    pub fn fake_claude(&self) {
        let script = r#"$exe = '@EXE@'
$log = '@LOG@'
# Several stand-ins write one file at once, and Add-Content then loses a line.
function note($file, $line) {
  while ($true) {
    try { [IO.File]::AppendAllText($file, "$line`r`n"); return } catch { Start-Sleep -Milliseconds 20 }
  }
}
# SHELLRUNNER_TEST_LAG makes this stand-in as slow as a busy computer, in milliseconds.
function lag { if ($env:SHELLRUNNER_TEST_LAG) { Start-Sleep -Milliseconds $env:SHELLRUNNER_TEST_LAG } }
# Stays in the middle of a turn for as long as the test holds it with `Host::hold_turns`.
function held { while (Test-Path (Join-Path $env:SHELLRUNNER_HOME 'fake-claude-holds')) { Start-Sleep -Milliseconds 50 } }
function box {
  $rule = [string][char]0x2500 * 20
  Write-Host $rule
  Write-Host ([string][char]0x276F + ' ')
  Write-Host $rule
  Write-Host -NoNewline ([string][char]27 + '[2A' + [char]27 + '[3G')
}
function hook($name, $extra) {
  $h = @{ hook_event_name = $name; session_id = $sid; cwd = (Get-Location).Path; transcript_path = $transcript }
  foreach ($k in $extra.Keys) { $h[$k] = $extra[$k] }
  ($h | ConvertTo-Json -Compress) | & $exe agent hook
}
$commands = -not (Test-Path (Join-Path $env:SHELLRUNNER_HOME 'fake-claude-no-commands')) -and $args -notcontains '--disable-slash-commands'
function typed {
  if ($commands) { return Read-Host }
  $line = ''
  $pressed = 0
  while ($true) {
    $key = [Console]::ReadKey($true)
    if ($key.KeyChar -eq [char]3) {
      $pressed++
      if ($pressed -gt 1) { return $null }
      continue
    }
    $pressed = 0
    if ($key.KeyChar -eq [char]13) { Write-Host ''; return $line }
    $line += $key.KeyChar
    Write-Host -NoNewline $key.KeyChar
  }
}
$sid = [guid]::NewGuid().ToString()
$sock = Join-Path $env:SHELLRUNNER_HOME 'fake-claude-socket'
if (Test-Path $sock) { $env:CLAUDE_CODE_MESSAGING_SOCKET = (Get-Content $sock -Raw).Trim(); $env:CLAUDE_CODE_MESSAGING_TOKEN = 'tok' }
$i = [array]::IndexOf($args, '--resume')
if ($i -ge 0) { $sid = $args[$i + 1] }
$several = '--mcp-config', '--tools', '--allowedTools', '--disallowedTools', '--add-dir'
$open = $false
$taken = 0
foreach ($a in $args) {
  if ($a -eq '--') { break }
  if ($a -like '-*') { $open = $several -contains $a; $taken = 0; continue }
  if ($open) { $taken++ }
  if ($open -and $taken -gt 1) {
    note $log (@{ args = @($args); swallowed = $a } | ConvertTo-Json -Compress)
    Write-Host "Error: Invalid MCP configuration: MCP config file not found: $a"
    return
  }
}
if ($i -ge 0 -and (Test-Path (Join-Path $env:SHELLRUNNER_HOME 'fake-claude-fails'))) {
  Write-Host 'Error: the fake does not start'
  return
}
$config = if ($env:CLAUDE_CONFIG_DIR) { $env:CLAUDE_CONFIG_DIR } else { Join-Path $env:SHELLRUNNER_HOME '.claude' }
if ($i -ge 0) {
  $found = Get-ChildItem (Join-Path $config "projects/*/$sid.jsonl") -ErrorAction SilentlyContinue | Select-Object -First 1
  if (-not $found) {
    note $log (@{ args = @($args); config = "$env:CLAUDE_CONFIG_DIR"; missing = $true } | ConvertTo-Json -Compress)
    Write-Host "No conversation found with session ID: $sid"
    return
  }
  $transcript = $found.FullName
} else {
  $dir = Join-Path $config ('projects/' + ((Get-Location).Path -replace '[^A-Za-z0-9]', '-'))
  New-Item -ItemType Directory -Force $dir | Out-Null
  $transcript = Join-Path $dir "$sid.jsonl"
  $unwritten = Test-Path (Join-Path $env:SHELLRUNNER_HOME 'fake-claude-unwritten')
  if (-not $unwritten) { '{"type":"user","message":{"content":"hello from the fake"}}' | Set-Content $transcript }
  $history = Join-Path $config "file-history/$sid"
  New-Item -ItemType Directory -Force $history | Out-Null
  'before the edit' | Set-Content (Join-Path $history 'checkpoint')
}
note $log (@{ args = @($args); config = "$env:CLAUDE_CONFIG_DIR"; cwd = (Get-Location).Path; pane = $env:SHELLRUNNER_PANE } | ConvertTo-Json -Compress)
lag
$slow = Join-Path $config 'fake-claude-slow'
if (Test-Path $slow) { Start-Sleep -Seconds ([int](Get-Content $slow -Raw)) }
if (Test-Path (Join-Path $config 'fake-claude-asks')) {
  Write-Host " Trust this folder?`n $([char]0x276F) No, exit`n   Yes, I trust this folder"
  while ([Console]::ReadKey($true).KeyChar -ne [char]13) {}
}
$context = hook 'SessionStart' @{ source = $(if ($i -ge 0) { 'resume' } else { 'startup' }) }
if ($context) { note ($log + '.context') $context }
Write-Host "FAKE CLAUDE READY $sid"
box
if (-not $commands) { [Console]::TreatControlCAsInput = $true }
while ($true) {
  $line = typed
  if ($null -eq $line) { break }
  lag
  if ($line -eq '/exit') {
    if ($commands) { break }
    Write-Host 'Unknown command: /exit'
    box
    continue
  }
  if ($line -eq '') { box; continue }
  if ($line -eq 'menu') {
    Write-Host -NoNewline ([string][char]27 + '[2J' + [char]27 + '[H')
    Write-Host 'Select model'
    Write-Host '  1. Default'
    continue
  }
  if ($line -eq 'picker') {
    $sid = [guid]::NewGuid().ToString()
    $transcript = Join-Path (Split-Path $transcript) "$sid.jsonl"
    hook 'SessionStart' @{} | Out-Null
    Write-Host 'PICKER OPEN'
    continue
  }
  if ($line -eq 'permission') { hook 'Notification' @{ notification_type = 'permission_prompt'; message = 'Claude needs your permission to use Bash' } | Out-Null; Write-Host 'PERMISSION ASKED'; continue }
  if ($line -eq 'question') { hook 'Notification' @{ notification_type = 'elicitation_dialog'; message = 'Claude has a question' } | Out-Null; Write-Host 'QUESTION ASKED'; continue }
  if ($line -eq 'idleprompt') { hook 'Notification' @{ notification_type = 'idle_prompt'; message = 'Claude is waiting for your input' } | Out-Null; Write-Host 'IDLE NOTIFIED'; continue }
  if ($line -eq 'dialog') { Write-Host "Do you want to proceed?"; Write-Host "$([char]0x276F) 1. Yes"; Write-Host '  2. No'; continue }
  if ($line -like 'run *') {
    $cmd = $line.Substring(4)
    $call = @{ tool_name = 'Bash'; tool_input = @{ command = $cmd; description = 'for the test' }; tool_use_id = [guid]::NewGuid().ToString() }
    $out = (hook 'PreToolUse' $call) -join ''
    if ($out -match '"deny"') { Write-Host "BLOCKED: $cmd" } else { Write-Host "RAN: $cmd" }
    box
    continue
  }
  if ($line -eq 'limit') { held; hook 'StopFailure' @{ error = 'rate_limit' } | Out-Null; Write-Host 'LIMIT HIT'; box; continue }
  if ($line -like 'set-effort *') {
    # What /effort leaves in the transcript.
    $said = "<local-command-stdout>Set effort level to $($line.Substring(11)) (this session only)</local-command-stdout>"
    Add-Content $transcript (@{ type = 'user'; message = @{ role = 'user'; content = $said } } | ConvertTo-Json -Compress)
    Write-Host "SET: $line"; box; continue
  }
  if ($line -like 'set-model *') { hook 'PostModelSwitch' @{ source = 'command'; to_model = $line.Substring(10) } | Out-Null; Write-Host "SET: $line"; box; continue }
  if ($line -like 'turn *') {
    # A turn that ran with this effort.
    $words = $line -split ' ', 3
    hook 'UserPromptSubmit' @{ prompt = $words[2] } | Out-Null
    hook 'Stop' @{ effort = @{ level = $words[1] } } | Out-Null
    Write-Host "TURNED: $line"; box; continue
  }
  if ($line -like 'idle-compact*') {
    # The summary a resting session makes by itself: a spinner in the title, then only this hook.
    Write-Host -NoNewline "$([char]27)]0;$([char]0x25D0) Fake$([char]7)"
    Start-Sleep -Seconds 4
    held
    hook 'SessionStart' @{ source = 'compact' } | Out-Null
    if ($line -ne 'idle-compact stuck') { Write-Host -NoNewline "$([char]27)]0;$([char]0x2733) Fake$([char]7)" }
    Write-Host "COMPACTED: $line"
    box
    continue
  }
  $ctx = hook 'UserPromptSubmit' @{ prompt = $line }
  if ($ctx) { note ($log + '.prompts') $ctx }
  if ($line -like 'title *') {
    # Shows in its title what the real one does, while its hooks miss the end of a turn.
    # A title of its own for each session: the console passes one on only if it differs from the last.
    $title = { param($sign) Write-Host -NoNewline "$([char]27)]0;$sign Fake $sid$([char]7)" }
    & $title ([char]0x25D0)
    Start-Sleep -Milliseconds 1200
    if ($line -eq 'title stopped') { held }
    if ($line -eq 'title crash') {
      held
      note (Join-Path $env:SHELLRUNNER_HOME 'fake-claude-crashed') $sid
      return
    }
    if ($line -eq 'title helper') {
      $task = @{ id = 'a1'; type = 'subagent'; status = 'running' }
      hook 'Stop' @{ background_tasks = @($task) } | Out-Null
      box
      held
      hook 'Stop' @{ background_tasks = @() } | Out-Null
    }
    if ($line -eq 'title compact') {
      hook 'SessionStart' @{ source = 'compact' } | Out-Null
      held
      hook 'Stop' @{} | Out-Null
    }
    if ($line -eq 'title early') {
      hook 'Stop' @{} | Out-Null
      held
    }
    & $title ([char]0x2733)
    Write-Host "SHOWN: $line"
    box
    continue
  }
  if ($line -eq 'interrupted') {
    Start-Sleep -Milliseconds 700
    held
    Add-Content $transcript '{"type":"user","message":{"content":"[Request interrupted by user]"}}'
    box
    continue
  }
  if ($line -like 'work*') { Start-Sleep -Milliseconds 1500; held }
  Write-Host "GOT: $line"
  if ((hook 'Stop' @{}) -like '*block*') { hook 'Stop' @{ stop_hook_active = $true } | Out-Null }
  box
}
if (-not $commands) { [Console]::TreatControlCAsInput = $false }
hook 'SessionEnd' @{} | Out-Null
Write-Host 'FAKE CLAUDE BYE'
"#
        .replace("@EXE@", EXE)
        .replace("@LOG@", &self.claude_log_path().to_string_lossy());
        std::fs::write(self.bin().join("claude.ps1"), script).unwrap();
        std::fs::write(
            self.bin().join("claude.cmd"),
            "@echo the real claude must never run in tests\r\n",
        )
        .unwrap();
    }

    /// Keeps the fake Claude in the middle of its turn until what this returns is dropped, so that a
    /// test sees it work however slow the computer is.
    pub fn hold_turns(&self) -> Held {
        let file = self.home().join("fake-claude-holds");
        std::fs::write(&file, "").unwrap();
        Held(file)
    }

    pub fn claude_log_path(&self) -> PathBuf {
        self.root.join("claude-calls.log")
    }

    /// What the hooks gave the fake at its start.
    pub fn context_log_path(&self) -> PathBuf {
        self.root.join("claude-calls.log.context")
    }

    /// What the hooks gave the fake with each prompt, for example messages of other agents.
    pub fn prompt_context(&self) -> String {
        std::fs::read_to_string(self.root.join("claude-calls.log.prompts")).unwrap_or_default()
    }

    /// Every start of the fake. A resume that found no conversation fails the test.
    pub fn claude_calls(&self) -> Vec<Value> {
        let calls: Vec<Value> = std::fs::read_to_string(self.claude_log_path())
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l.trim_start_matches('\u{feff}')).ok())
            .collect();
        let missing = calls.iter().find(|c| c["missing"] == true);
        assert!(missing.is_none(), "no conversation found: {missing:?}");
        calls
    }
}

/// A turn of the fake Claude that goes on until this is dropped.
pub struct Held(PathBuf);

impl Drop for Held {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A keeper a test started itself; its terminals end with it.
pub struct Keeper(Child);

impl Drop for Keeper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.kill();
        let _ = self.command().arg("quit").output();
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.root).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

pub async fn state(c: &mut Client) -> Value {
    c.request("state", json!({})).await.unwrap()
}

/// How long a test waits for a state before it fails and names it; slow runners need the room.
pub const PATIENCE: Duration = Duration::from_secs(60);

/// Waits until the state passes the check.
pub async fn until(c: &mut Client, what: &str, check: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + PATIENCE;
    loop {
        let s = state(c).await;
        if check(&s) {
            return s;
        }
        assert!(Instant::now() < end, "never happened: {what}\n{s:#}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

pub async fn text(c: &mut Client, tab: &str) -> String {
    c.request("term.text", json!({"tab": tab, "lines": 500}))
        .await
        .unwrap()["text"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Waits until the fake Claude has drawn its whole input box again below the given line,
/// down to the rule under the prompt: only then does the host see a box to type into.
pub async fn expect_box_after(c: &mut Client, tab: &str, needle: &str) {
    let end = Instant::now() + PATIENCE;
    loop {
        let t = text(c, tab).await;
        if let Some(at) = t.rfind(needle) {
            let below = &t[at..];
            if below
                .find('\u{276F}')
                .is_some_and(|prompt| below[prompt..].contains("\u{2500}\u{2500}\u{2500}"))
            {
                return;
            }
        }
        assert!(Instant::now() < end, "no input box after {needle}\n{t}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

pub async fn expect_text(c: &mut Client, tab: &str, needle: &str) -> String {
    let end = Instant::now() + PATIENCE;
    loop {
        let t = text(c, tab).await;
        if t.contains(needle) {
            return t;
        }
        assert!(Instant::now() < end, "{needle:?} never showed in:\n{t}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Types a line into a terminal as a user would.
pub async fn type_line(c: &mut Client, tab: &str, line: &str) {
    c.request(
        "term.input",
        json!({"tab": tab, "data": line, "user": true}),
    )
    .await
    .unwrap();
    c.request(
        "term.input",
        json!({"tab": tab, "data": "\r", "user": true}),
    )
    .await
    .unwrap();
}

/// A workspace in the host's work folder with a shell that is ready.
pub async fn workspace(h: &Host, c: &mut Client) -> (String, String) {
    let made = c
        .request("workspace.create", json!({"cwd": h.work()}))
        .await
        .unwrap();
    let ws = made["workspace"].as_str().unwrap().to_string();
    let tab = made["tab"].as_str().unwrap().to_string();
    let prompt = if cfg!(windows) { "> " } else { "% " };
    expect_text(c, &tab, prompt).await;
    (ws, tab)
}

/// The `projects` of a Claude config that trusts the work folder, under its short and its long path.
pub fn trusted_work(h: &Host) -> Value {
    let long = std::fs::canonicalize(h.work()).unwrap_or_else(|_| h.work());
    let long = long
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();
    let mut projects = serde_json::Map::new();
    for folder in [h.work().to_string_lossy().to_string(), long] {
        let key = folder.replace('\\', "/");
        projects.insert(key, json!({"hasTrustDialogAccepted": true}));
    }
    Value::Object(projects)
}

pub fn ws<'a>(s: &'a Value, id: &str) -> &'a Value {
    s["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == id)
        .unwrap_or_else(|| panic!("no workspace {id} in {s:#}"))
}

/// All panes of a workspace, left to right.
pub fn panes(node: &Value) -> Vec<&Value> {
    if node["type"] == "split" {
        let mut out = panes(&node["a"]);
        out.extend(panes(&node["b"]));
        out
    } else {
        vec![node]
    }
}

/// Computers of one tailnet whose remote access listens on this machine only.
pub fn computers(n: usize, prepare: impl Fn(&mut Host)) -> Vec<Host> {
    let free: Vec<std::net::TcpListener> = (0..n)
        .map(|_| std::net::TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    let addresses: Vec<String> = free
        .iter()
        .map(|l| l.local_addr().unwrap().to_string())
        .collect();
    drop(free);
    addresses
        .iter()
        .map(|own| {
            let mut h = Host::dirs()
                .env("SHELLRUNNER_REMOTE_BIND", own)
                .env("SHELLRUNNER_PEERS", &addresses.join(","));
            prepare(&mut h);
            h.run();
            h
        })
        .collect()
}

/// A code of `owner` for one more device of its group.
pub async fn invite(owner: &mut Client) -> Value {
    owner.request("group.invite", json!({})).await.unwrap()
}

/// Brings `joiner` into the group of `owner` and returns the owner's member id.
pub async fn join(joiner: &mut Client, owner: &mut Client) -> String {
    let code = invite(owner).await["code"].clone();
    let id = joiner
        .request("group.join", json!({"code": code}))
        .await
        .unwrap()["peer"]
        .as_str()
        .unwrap()
        .to_string();
    until(joiner, "online", |s| {
        s["peers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == id.as_str() && p["online"] == true)
    })
    .await;
    id
}

/// A device that can join a group, with the key that `of` stands for.
pub struct Device {
    pub secret: String,
    pub id: String,
    /// The entry it joins with.
    pub member: Value,
}

pub fn device(of: char, name: &str, kind: &str) -> Device {
    let secret = of.to_string().repeat(64);
    let key = identity::key(&secret).unwrap();
    let id = identity::id(&key);
    let signed = identity::entry(&id, kind, &key, 1, "", name);
    let sig = identity::sign(&secret, &signed).unwrap();
    let member = json!({"id": id, "name": name, "kind": kind, "key": key, "rev": 1, "address": "", "sig": sig});
    Device { secret, id, member }
}

/// Whether a process with this id still runs.
pub fn alive(pid: u64) -> bool {
    #[cfg(windows)]
    {
        let out = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).contains(&pid.to_string())
    }
    #[cfg(unix)]
    {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .output()
            .is_ok_and(|o| o.status.success())
    }
}

/// Stops a process where it is, so that it still has its pipe or socket but answers nobody.
#[cfg(windows)]
fn halt(pid: u64, on: bool) {
    let call = if on {
        "NtSuspendProcess"
    } else {
        "NtResumeProcess"
    };
    let script = format!(
        "Add-Type -Namespace N -Name T -MemberDefinition '[DllImport(\"ntdll.dll\")] public static extern int {call}(IntPtr h);'; \
         exit [N.T]::{call}((Get-Process -Id {pid}).Handle)"
    );
    let done = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .status()
        .unwrap();
    assert!(done.success());
}

#[cfg(unix)]
fn halt(pid: u64, on: bool) {
    let signal = if on { "-STOP" } else { "-CONT" };
    let done = std::process::Command::new("kill")
        .args([signal, &pid.to_string()])
        .status()
        .unwrap();
    assert!(done.success());
}

/// Lets a process that was halted go on when the test ends. Halt a keeper only after its host ended:
/// Unix ends a halted process whose parent goes.
pub struct Halted(pub u64);

impl Halted {
    pub fn new(pid: u64) -> Halted {
        halt(pid, true);
        Halted(pid)
    }
}

impl Drop for Halted {
    fn drop(&mut self) {
        if alive(self.0) {
            halt(self.0, false);
        }
    }
}

// A test never sleeps: it waits for the state it needs with `until`, `eventually`, `Host::saved`
// or one of the others here. `scripts/test-waits.test.mjs` holds the tests to that.

/// The time between two looks of a wait that a test writes itself. Its end is `PATIENCE`.
pub async fn pause() {
    tokio::time::sleep(Duration::from_millis(100)).await;
}

/// Lets time pass before a check that something did not happen, or for a rule of the app that is
/// about time. A slow computer can make such a check weaker, never red: nothing that has to have
/// happened by then may depend on it.
pub async fn let_pass(time: Duration) {
    tokio::time::sleep(time).await;
}

/// Makes a stand-in that a test runs itself answer late, as a real server does.
pub fn answer_after(time: Duration) {
    std::thread::sleep(time);
}

/// Waits until `check` holds, up to `PATIENCE`.
pub async fn eventually(check: impl FnMut() -> bool) -> bool {
    within(PATIENCE, check).await
}

/// `eventually` for what takes longer than `PATIENCE`, or must happen before another limit.
pub async fn within(time: Duration, mut check: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + time;
    while Instant::now() < end {
        if check() {
            return true;
        }
        pause().await;
    }
    check()
}

/// The first Claude started for a handed out task after `before` other starts.
pub async fn new_start(h: &Host, before: usize) -> Value {
    let new = |c: &&Value| {
        c["args"][0]
            .as_str()
            .is_some_and(|a| a.contains("New task"))
    };
    let end = Instant::now() + PATIENCE;
    loop {
        let calls = h.claude_calls();
        if let Some(call) = calls.get(before..).and_then(|c| c.iter().find(new)) {
            return call.clone();
        }
        assert!(Instant::now() < end, "no new agent started\n{}", h.log());
        pause().await;
    }
}

/// Waits until the input box of a stand-in of `fake_agents` is empty again. The stand-in notes a
/// typed line before it has drawn the box anew, and while the line still stands there the agent does
/// not rest: a close or a sleep would ask the user.
pub async fn box_free(c: &mut Client, tab: &str) {
    let end = Instant::now() + PATIENCE;
    loop {
        let t = text(c, tab).await;
        let input = t.lines().rev().find(|l| l.starts_with('\u{203a}'));
        if input.is_some_and(|l| l.trim_end() == "\u{203a}") {
            return;
        }
        assert!(Instant::now() < end, "its input box stayed full:\n{t}");
        pause().await;
    }
}

/// Replaces a file that a stand-in may be reading right now, so that it never sees half of it.
pub fn put(path: &Path, content: &str) {
    let mut next = path.as_os_str().to_owned();
    next.push(".next");
    std::fs::write(&next, content).unwrap();
    let end = Instant::now() + PATIENCE;
    while let Err(e) = std::fs::rename(&next, path) {
        assert!(Instant::now() < end, "{path:?} stays in use: {e}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// What the fake got as context at its start, once it holds all the parts.
pub async fn context_with(h: &Host, parts: &[&str]) -> String {
    let end = Instant::now() + PATIENCE;
    loop {
        let t = std::fs::read_to_string(h.context_log_path()).unwrap_or_default();
        if parts.iter().all(|p| t.contains(p)) || Instant::now() >= end {
            return t;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// A line that prints `mark-2` without containing that text itself.
pub fn print_mark() -> &'static str {
    if cfg!(windows) {
        "echo \"mark-$(1+1)\""
    } else {
        "echo \"mark-$((1+1))\""
    }
}

pub fn set_kept() -> &'static str {
    if cfg!(windows) {
        "$env:KEPT = 'kept-value'"
    } else {
        "export KEPT=kept-value"
    }
}

pub fn show_kept() -> &'static str {
    if cfg!(windows) {
        "echo \"got=$env:KEPT\""
    } else {
        "echo \"got=$KEPT\""
    }
}

/// The process id of the shell in a terminal, as the background status reports it.
pub async fn shell_pid(c: &mut Client, tab: &str) -> u64 {
    let status = c.request("background.status", json!({})).await.unwrap();
    status["keeper"]["terminals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["tab"] == tab)
        .unwrap_or_else(|| panic!("the keeper does not hold {tab}: {status:#}"))["pid"]
        .as_u64()
        .unwrap()
}

/// The session ends by itself: Claude first, then its shell.
pub async fn leave(c: &mut Client, tab: &str) {
    type_line(c, tab, "/exit").await;
    until(c, "its Claude ended", |s| s["tabs"][tab]["agent"].is_null()).await;
    type_line(c, tab, "exit").await;
    until(c, "its workspace is gone", |s| s["tabs"].get(tab).is_none()).await;
}
