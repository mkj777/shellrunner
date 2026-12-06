//! Welche Shells es auf diesem Rechner gibt: WSL2 (siehe wsl.rs), Git Bash, PowerShell.

use serde::Serialize;
use std::path::PathBuf;

use crate::wsl::{self, WslInfo};

fn on_path(exe: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(exe))
        .find(|p| p.is_file())
}

/// bash.exe von Git for Windows: Standard-Installationsorte, sonst neben git.exe auf dem PATH
pub fn git_bash() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        if let Some(dir) = std::env::var_os(var) {
            candidates.push(PathBuf::from(dir).join(r"Git\bin\bash.exe"));
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join(r"Programs\Git\bin\bash.exe"));
    }
    // git.exe liegt in <Git>\cmd oder <Git>\bin
    if let Some(root) = on_path("git.exe").and_then(|g| g.parent()?.parent().map(PathBuf::from)) {
        candidates.push(root.join(r"bin\bash.exe"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// PowerShell 7, sonst Windows PowerShell
pub fn powershell() -> PathBuf {
    on_path("pwsh.exe").unwrap_or_else(|| PathBuf::from("powershell.exe"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellEnv {
    wsl: WslInfo,
    git_bash: bool,
    /// Windows-Benutzerverzeichnis, Startordner für Git Bash und PowerShell
    windows_home: String,
}

#[tauri::command]
pub async fn shell_env() -> ShellEnv {
    let wsl = wsl::status().await;
    ShellEnv {
        wsl,
        git_bash: git_bash().is_some(),
        windows_home: dirs::home_dir()
            .map(|h| h.to_string_lossy().into_owned())
            .unwrap_or_else(|| "C:\\".into()),
    }
}
