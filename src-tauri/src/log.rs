//! A small log of the session host and the terminal keeper, so that a start that went wrong can be
//! explained later. What terminals print or are sent never goes in.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A log that is longer goes to `<name>.1.log`, which replaces the one before.
const MOST: u64 = 256 * 1024;
/// The longest line.
const LINE: usize = 500;

static FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Opens the log of this process and notes a crash in it from now on.
pub fn open(name: &str) {
    let dir = crate::paths::log_dir();
    let _ = std::fs::create_dir_all(&dir);
    *FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir.join(format!("{name}.log")));
    note(&format!("starts, version {}", env!("CARGO_PKG_VERSION")));
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let at = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()));
        note(&format!("crashed at {}", at.unwrap_or_default()));
        before(info);
    }));
}

/// Writes a line; without an open log it goes to the error output only.
pub fn note(text: &str) {
    eprintln!("shellrunner: {text}");
    let file = FILE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(path) = file.as_deref() {
        let _ = append(path, text);
    }
}

/// Notes what took long, for steps that usually take no time.
pub fn slow(what: &str, since: Instant) {
    let took = since.elapsed();
    if took >= Duration::from_secs(1) {
        note(&format!("{what} took {:.1} s", took.as_secs_f64()));
    }
}

fn append(path: &Path, text: &str) -> std::io::Result<()> {
    if std::fs::metadata(path).is_ok_and(|m| m.len() >= MOST) {
        std::fs::rename(path, path.with_extension("1.log"))?;
    }
    let flat: String = text
        .chars()
        .take(LINE)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let now = crate::codex::iso(crate::bus::now() as i64);
    let line = format!("{now} {} {flat}\n", std::process::id());
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(line.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_stays_small_and_keeps_one_line_per_note() {
        let dir = std::env::temp_dir().join(format!("sr-log-{}", crate::bus::unique()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("host.log");
        for _ in 0..1500 {
            append(&path, &format!("a\nb\x1b[31m{}", "x".repeat(2 * LINE))).unwrap();
        }
        let sizes: Vec<u64> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().metadata().unwrap().len())
            .collect();
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(sizes.len(), 2);
        assert!(sizes.iter().all(|len| *len < MOST + 1024), "{sizes:?}");
        assert!(!text.contains('\x1b') && text.lines().all(|l| l.contains(" a b")));
    }
}
