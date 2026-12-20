//! Shells, interpreters, git and gh that go by another name: told by where a link leads and by
//! their content.

use super::code::{interpreter, Kind};
use super::data::file_name;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Programs whose words the gate reads by their name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Known {
    Runs(Kind),
    Git,
    Gh,
}

const NAMES: [&str; 21] = [
    "bash",
    "sh",
    "zsh",
    "dash",
    "ksh",
    "fish",
    "busybox",
    "pwsh",
    "powershell",
    "cmd",
    "node",
    "bun",
    "deno",
    "python",
    "python3",
    "perl",
    "ruby",
    "php",
    "lua",
    "git",
    "gh",
];

pub fn named(name: &str) -> Option<Known> {
    let name = file_name(name).to_ascii_lowercase();
    match name.strip_suffix(".exe").unwrap_or(&name) {
        "git" => Some(Known::Git),
        "gh" => Some(Known::Gh),
        "busybox" => Some(Known::Runs(Kind::Shell(true))),
        "bunx" => Some(Known::Runs(Kind::Js)),
        name => interpreter(name).map(Known::Runs),
    }
}

/// The folders the known programs are looked for in.
fn folders() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut found: Vec<PathBuf> = std::env::split_paths(&path).collect();
    if cfg!(windows) {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
        if let Some(system) = var("SystemRoot").map(|r| r.join("System32")) {
            found.push(system.join("WindowsPowerShell/v1.0"));
            found.push(system);
        }
        let installed = var("ProgramFiles").map(|p| p.join("Git"));
        // `Git/cmd` or `Git/bin` is on the path, the shells are next to it.
        let own = found.iter().find(|d| d.join("git.exe").is_file());
        let own = own.and_then(|d| d.parent()).map(Path::to_path_buf);
        for git in installed.into_iter().chain(own) {
            found.extend(["bin", "usr/bin", "cmd"].map(|d| git.join(d)));
        }
    } else {
        found.extend(["/bin", "/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"].map(Into::into));
    }
    found.sort();
    found.dedup();
    found
}

fn same(a: &Path, b: &Path) -> bool {
    let open = |p: &Path| std::fs::File::open(p).map(std::io::BufReader::new);
    let (Ok(mut a), Ok(mut b)) = (open(a), open(b)) else {
        return false;
    };
    let (mut x, mut y) = ([0; 65_536], [0; 65_536]);
    loop {
        let Ok(read) = a.read(&mut x) else {
            return false;
        };
        if read == 0 {
            return true;
        }
        if b.read_exact(&mut y[..read]).is_err() || x[..read] != y[..read] {
            return false;
        }
    }
}

/// The known programs that the file at `path` is.
pub fn behind(path: &Path) -> Vec<Known> {
    // Its own name says nothing about what it is.
    let target = path.canonicalize().ok();
    let target = target.filter(|t| t.file_name() != path.file_name());
    let mut found: Vec<Known> = target
        .and_then(|t| named(&t.to_string_lossy()))
        .into_iter()
        .collect();
    let Ok(size) = std::fs::metadata(path).map(|m| m.len()) else {
        return found;
    };
    for folder in folders() {
        for name in NAMES {
            let there = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            if std::fs::metadata(&there).is_ok_and(|m| m.len() == size) && same(path, &there) {
                found.extend(named(name));
            }
        }
    }
    found
}
