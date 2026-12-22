use std::path::Path;
use std::process::Command;

/// `Cargo.toml` holds 0.0.0 and the release writes the version of its tag there. Every other
/// build shows the last release its commit contains.
fn main() {
    if env!("CARGO_PKG_VERSION") == "0.0.0" {
        if let Some(tag) = git(&["describe", "--tags", "--abbrev=0", "--match", "v[0-9]*"]) {
            println!("cargo:rustc-env=CARGO_PKG_VERSION={}", &tag[1..]);
        }
        for name in ["refs/tags", "packed-refs", "logs/HEAD"] {
            if let Some(path) = git(&["rev-parse", "--git-path", name]) {
                if Path::new(&path).exists() {
                    println!("cargo:rerun-if-changed={path}");
                }
            }
        }
    }
    tauri_build::build()
}

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !text.is_empty()).then_some(text)
}
