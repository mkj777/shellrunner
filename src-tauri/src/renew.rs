//! Has the CLI of an account renew its login. shellrunner itself never sends or changes a token.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::limits::Failure;

/// After this the CLI is ended. It is never ended with the host, as it could lose the login in the
/// middle of renewing it.
const PATIENCE: Duration = Duration::from_secs(120);

/// Variables that log Claude Code in by another way than the account's folder.
const OTHER_LOGINS: [&str; 3] = [
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "CLAUDE_CODE_OAUTH_TOKEN",
];

/// Whether a server takes connections; behind a proxy that is not known and taken for granted.
pub async fn is_online(server: (&str, u16)) -> bool {
    let proxy = ["HTTPS_PROXY", "https_proxy"];
    if proxy.iter().any(|name| std::env::var_os(name).is_some()) {
        return true;
    }
    let connected = tokio::net::TcpStream::connect(server);
    let connected = tokio::time::timeout(Duration::from_secs(5), connected).await;
    connected.is_ok_and(|c| c.is_ok())
}

/// The CLI of an account; in a test only the stand-in it names.
async fn program(kind: &'static str, server: &str) -> Result<PathBuf, Failure> {
    if cfg!(debug_assertions) && crate::paths::is_isolated() {
        let stand_in = std::env::var_os("SHELLRUNNER_RENEW");
        return Ok(stand_in.ok_or("no CLI in a test")?.into());
    }
    if !is_online((server, 443)).await {
        return Err(Failure::Unreachable);
    }
    let found = tokio::task::spawn_blocking(move || crate::clis::program(kind)).await;
    Ok(found.ok().flatten().ok_or("its CLI was not found")?)
}

/// Starts Claude Code for its login status, before which it renews an expired login. That starts
/// no session and asks no model. `config_dir` is none for the default account.
pub async fn claude(folder: &Path, config_dir: Option<String>) -> Result<(), Failure> {
    if !crate::accounts::can_renew(folder) {
        return Err("the login cannot be renewed".into());
    }
    let login = || crate::accounts::access_token(folder);
    let before = login();
    let mut command = crate::proc::command(program("claude", "platform.claude.com").await?);
    command
        .args(["auth", "status"])
        .env("DISABLE_AUTOUPDATER", "1")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for name in OTHER_LOGINS {
        command.env_remove(name);
    }
    match config_dir {
        Some(dir) => command.env("CLAUDE_CONFIG_DIR", dir),
        None => command.env_remove("CLAUDE_CONFIG_DIR"),
    };
    let mut command = tokio::process::Command::from(command);
    let mut child = command.spawn().map_err(|_| "claude could not be started")?;
    let ended = tokio::time::timeout(PATIENCE, child.wait()).await;
    if ended.is_err() {
        let _ = child.start_kill();
        return Err("claude took too long".into());
    }
    match login() != before && !crate::accounts::is_expired(folder) {
        true => Ok(()),
        false => Err("claude did not renew it".into()),
    }
}

/// Asks Codex for its limits through its app server, before which it renews an expired login.
/// That starts no thread.
pub async fn codex(codex_home: &Path) -> Result<(), Failure> {
    if !crate::codex::can_renew(codex_home) {
        return Err("the login cannot be renewed".into());
    }
    let login = || std::fs::read(codex_home.join("auth.json")).ok();
    let before = login();
    let mut command = crate::proc::command(program("codex", "auth.openai.com").await?);
    command
        .arg("app-server")
        .env("CODEX_HOME", codex_home)
        .current_dir(codex_home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut command = tokio::process::Command::from(command);
    let mut child = command.spawn().map_err(|_| "codex could not be started")?;
    let client = serde_json::json!({"name": "shellrunner", "version": env!("CARGO_PKG_VERSION")});
    let said = [
        serde_json::json!({"id": 1, "method": "initialize", "params": {"clientInfo": client}}),
        serde_json::json!({"method": "initialized"}),
        serde_json::json!({"id": 2, "method": "account/rateLimits/read"}),
    ];
    let said: String = said.iter().map(|m| format!("{m}\n")).collect();
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    let (Some(mut stdin), Some(stdout)) = (stdin, stdout) else {
        return Err("codex could not be asked".into());
    };
    let asked = async {
        let _ = stdin.write_all(said.as_bytes()).await;
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let answer: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
            if answer["id"] == 2 {
                break;
            }
        }
        drop(stdin);
        while let Ok(Some(_)) = lines.next_line().await {}
        let _ = child.wait().await;
    };
    let done = tokio::time::timeout(PATIENCE, asked).await;
    if done.is_err() {
        let _ = child.start_kill();
        return Err("codex took too long".into());
    }
    match login() == before {
        false => Ok(()),
        true => Err("codex did not renew it".into()),
    }
}
