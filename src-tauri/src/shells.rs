use std::path::PathBuf;

/// The first program of this name on the PATH.
pub fn on_path(exe: &str) -> Option<PathBuf> {
    first_on_path(&[exe])
}

/// The first folder on the PATH, or usual install folder, that has one of these programs.
pub fn first_on_path(names: &[&str]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(usual_folders())
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|p| p.is_file())
}

#[cfg(unix)]
fn usual_folders() -> Vec<PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    vec![
        home.join(".local/bin"),
        home.join(".claude/local"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ]
}

#[cfg(not(unix))]
fn usual_folders() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(windows)]
pub fn cmd() -> PathBuf {
    std::env::var_os("ComSpec")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("cmd.exe"))
}

#[cfg(windows)]
pub fn pwsh() -> Option<PathBuf> {
    on_path("pwsh.exe").or_else(|| {
        ["ProgramFiles", "ProgramW6432"]
            .iter()
            .filter_map(std::env::var_os)
            .map(|dir| PathBuf::from(dir).join(r"PowerShell\7\pwsh.exe"))
            .find(|p| p.is_file())
    })
}
