//! Which agent CLIs are installed. A program counts only if it shows whose it is: by the package it
//! belongs to, by the folder its installer made, or by who signed it. Only one that was recognized
//! by its signature is ever started, with `--version` and nothing else.

use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

const PATIENCE: Duration = Duration::from_secs(20);
const TRIES: u8 = 3;
/// The certificates of a signed program stand at its end, on Windows and on macOS.
const TAIL: u64 = 64 * 1024;
const SCRIPT: u64 = 64 * 1024;
const LAUNCHER: u64 = 1024 * 1024;

struct Cli {
    kind: &'static str,
    commands: &'static [&'static str],
    /// npm packages, or the name in the `package.json` beside the program.
    packages: &'static [&'static str],
    /// Names in Homebrew's `Cellar` or `Caskroom`.
    brew: &'static [&'static str],
    signers: &'static [&'static str],
}

const CLIS: [Cli; 8] = [
    Cli {
        kind: "claude",
        commands: &["claude"],
        packages: &["@anthropic-ai/claude-code"],
        brew: &["claude-code", "claude-code@latest"],
        signers: &["Anthropic, PBC", "Anthropic PBC"],
    },
    Cli {
        kind: "codex",
        commands: &["codex"],
        packages: &["@openai/codex"],
        brew: &["codex"],
        signers: &["OpenAI OpCo, LLC"],
    },
    Cli {
        kind: "antigravity",
        commands: &["agy"],
        packages: &[],
        brew: &["antigravity-cli"],
        signers: &["Google LLC"],
    },
    Cli {
        kind: "copilot",
        commands: &["copilot"],
        packages: &["@github/copilot"],
        brew: &["copilot-cli", "copilot-cli@prerelease"],
        signers: &["GitHub, Inc.", "Developer ID Application: GitHub"],
    },
    Cli {
        kind: "cursor",
        commands: &["cursor-agent", "agent"],
        packages: &["@anysphere/agent-cli-runtime"],
        brew: &["cursor-cli"],
        signers: &[],
    },
    Cli {
        kind: "opencode",
        commands: &["opencode"],
        packages: &["opencode-ai"],
        brew: &["opencode"],
        signers: &["Anomaly Innovations"],
    },
    Cli {
        kind: "pi",
        commands: &["pi"],
        packages: &[
            "@earendil-works/pi-coding-agent",
            "@mariozechner/pi-coding-agent",
        ],
        brew: &["pi-coding-agent"],
        signers: &[],
    },
    Cli {
        kind: "hermes",
        commands: &["hermes"],
        packages: &[],
        brew: &["hermes-agent"],
        signers: &[],
    },
];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Installed {
    pub kind: &'static str,
    pub version: Option<String>,
}

/// What a file is known by until it is replaced.
type File = (PathBuf, Option<SystemTime>, u64);
/// The file a shell starts and the signed program it leads to.
type Stamp = (File, File);

/// What the signed programs said about their version, so that each is asked once.
#[derive(Default)]
pub struct Asked(HashMap<Stamp, (Answer, u8)>);

#[derive(Clone, Debug, PartialEq)]
enum Answer {
    Version(String),
    /// It did not answer in time, or not with a version.
    Unknown,
    Broken,
}

enum Proof {
    /// The program is the CLI, with its version if a file names it.
    Known(Option<String>),
    Signed(PathBuf),
}

/// The agent CLIs installed on this computer.
pub fn installed(asked: &mut Asked) -> Vec<Installed> {
    find(&folders(), asked, &ask)
}

/// The program of an installed CLI, proven to be it.
pub fn program(kind: &str) -> Option<PathBuf> {
    let cli = CLIS.iter().find(|cli| cli.kind == kind)?;
    folders()
        .iter()
        .flat_map(|dir| cli.commands.iter().map(move |name| dir.join(name)))
        .flat_map(files)
        .find(|file| prove(cli, file, 0).is_some())
}

fn find(folders: &[PathBuf], asked: &mut Asked, ask: &dyn Fn(&Path) -> Answer) -> Vec<Installed> {
    let mut used = HashSet::new();
    let found = CLIS
        .iter()
        .filter_map(|cli| {
            let version = folders
                .iter()
                .flat_map(|dir| cli.commands.iter().map(move |name| dir.join(name)))
                .flat_map(files)
                .find_map(|file| match prove(cli, &file, 0)? {
                    Proof::Known(version) => Some(version),
                    Proof::Signed(program) => {
                        let stamp = (stamp(&file)?, stamp(&program)?);
                        used.insert(stamp.clone());
                        asked.version(stamp, ask)
                    }
                })?;
            Some(Installed {
                kind: cli.kind,
                version,
            })
        })
        .collect();
    asked.0.retain(|stamp, _| used.contains(stamp));
    found
}

impl Asked {
    /// The version of a signed program; none if the program does not run.
    fn version(&mut self, stamp: Stamp, ask: &dyn Fn(&Path) -> Answer) -> Option<Option<String>> {
        let (answer, tries) = self.0.entry(stamp.clone()).or_insert((Answer::Unknown, 0));
        if !matches!(answer, Answer::Version(_)) && *tries < TRIES {
            *answer = ask(&stamp.0 .0);
            *tries += 1;
        }
        match answer {
            Answer::Version(version) => Some(Some(version.clone())),
            Answer::Unknown => Some(None),
            Answer::Broken => None,
        }
    }
}

fn stamp(file: &Path) -> Option<File> {
    let meta = std::fs::metadata(file).ok()?;
    Some((file.to_path_buf(), meta.modified().ok(), meta.len()))
}

/// The files a shell would start for a command in a folder.
fn files(command: PathBuf) -> Vec<PathBuf> {
    let names = if cfg!(windows) {
        ["exe", "cmd"]
            .map(|end| command.with_extension(end))
            .to_vec()
    } else {
        vec![command]
    };
    names.into_iter().filter(|file| runs(file)).collect()
}

#[cfg(unix)]
fn runs(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(file).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn runs(file: &Path) -> bool {
    file.is_file()
}

/// What shows that a program is this CLI. A script is followed to the programs it starts.
fn prove(cli: &Cli, file: &Path, depth: u8) -> Option<Proof> {
    let real = std::fs::canonicalize(file).ok()?;
    if let Some(version) = package(cli, &real) {
        return Some(Proof::Known(
            version
                .or_else(|| brewed(cli, &real))
                .or_else(|| folder_version(&real)),
        ));
    }
    if let Some(version) = brewed(cli, &real) {
        return Some(Proof::Known(Some(version)));
    }
    let known = match cli.kind {
        "cursor" => cursor(cli, &real),
        "pi" => managed_pi(cli, &real),
        "hermes" => hermes(&real),
        _ => None,
    };
    if let Some(version) = known {
        return Some(Proof::Known(version));
    }
    if !cli.signers.is_empty() {
        let end = tail(&real)?;
        if cli.signers.iter().any(|name| contains(&end, name)) {
            return Some(match folder_version(&real) {
                Some(version) => Proof::Known(Some(version)),
                None => Proof::Signed(real),
            });
        }
    }
    if depth == 2 {
        return None;
    }
    let from = [file.parent()?, real.parent()?];
    let text = script(&real)?;
    // Scoop's launchers are programs that read what to start from a file beside them.
    let mut targets = targets(&text, &from);
    targets.retain(|t| std::fs::canonicalize(t).is_ok_and(|t| t != real));
    targets.iter().find_map(|t| prove(cli, t, depth + 1))
}

fn contains(data: &[u8], text: &str) -> bool {
    data.windows(text.len()).any(|w| w == text.as_bytes())
}

fn tail(file: &Path) -> Option<Vec<u8>> {
    let mut file = std::fs::File::open(file).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
    let mut out = Vec::new();
    file.take(TAIL).read_to_end(&mut out).ok()?;
    Some(out)
}

fn small(file: &Path, max: u64) -> Option<Vec<u8>> {
    let len = std::fs::metadata(file).ok()?.len();
    (len <= max).then(|| std::fs::read(file).ok())?
}

/// The text of a script, or of the file in which a launcher of Scoop names its program.
fn script(file: &Path) -> Option<String> {
    let shim = file.with_extension("shim");
    let file = if shim.is_file() { &shim } else { file };
    String::from_utf8(small(file, SCRIPT)?).ok()
}

/// The files a script names. `from` are the folders its own place may stand for.
fn targets(text: &str, from: &[&Path]) -> Vec<PathBuf> {
    const HERE: [&str; 5] = [
        "%~dp0",
        "%dp0%",
        "$basedir_win",
        "$basedir",
        "$PSScriptRoot",
    ];
    let mut out: Vec<PathBuf> = Vec::new();
    let quoted = text.lines().flat_map(|line| line.split(['"', '\'']));
    for word in quoted.flat_map(|part| std::iter::once(part).chain(part.split_whitespace())) {
        let word = word.trim();
        if !word.contains(['/', '\\']) || word.len() > 1024 {
            continue;
        }
        let here = HERE.iter().find_map(|name| word.strip_prefix(name));
        let paths: Vec<PathBuf> = match here {
            Some(rest) => {
                let rest = rest.trim_start_matches(['/', '\\']);
                let rest = if cfg!(windows) {
                    rest.to_string()
                } else {
                    rest.replace('\\', "/")
                };
                from.iter().map(|dir| dir.join(&rest)).collect()
            }
            None => vec![PathBuf::from(word)],
        };
        for path in paths {
            if path.is_absolute() && !out.contains(&path) && path.is_file() {
                out.push(path);
            }
        }
    }
    out
}

fn manifest(dir: &Path) -> Option<Value> {
    let text = small(&dir.join("package.json"), LAUNCHER)?;
    serde_json::from_slice(&text).ok()
}

fn named(cli: &Cli, manifest: &Value) -> bool {
    manifest["name"]
        .as_str()
        .is_some_and(|name| cli.packages.contains(&name))
}

fn version_in(manifest: &Value) -> Option<String> {
    manifest["version"].as_str().map(str::to_owned)
}

/// The version of the npm package a file belongs to, if that is this CLI's.
fn package(cli: &Cli, file: &Path) -> Option<Option<String>> {
    if cli.packages.is_empty() {
        return None;
    }
    let own = file
        .ancestors()
        .skip(1)
        .take(8)
        .filter_map(manifest)
        .find(|m| m["name"].is_string())
        .filter(|m| named(cli, m));
    // Bun's launchers on Windows are programs of its own; the packages lie beside their folder.
    own.or_else(|| {
        if !file.with_extension("bunx").is_file() {
            return None;
        }
        let modules = file.parent()?.parent()?.join("install/global/node_modules");
        cli.packages
            .iter()
            .find_map(|name| manifest(&modules.join(name)))
    })
    .map(|m| version_in(&m))
}

fn names(file: &Path) -> Vec<&str> {
    file.components()
        .filter_map(|c| match c {
            Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect()
}

/// The version in Homebrew's folder of this CLI.
fn brewed(cli: &Cli, file: &Path) -> Option<String> {
    names(file)
        .windows(3)
        .find(|w| ["Cellar", "Caskroom"].contains(&w[0]) && cli.brew.contains(&w[1]))
        .and_then(|w| w[2].split(',').next().map(str::to_owned))
}

/// The version in a path like `versions/2.1.0/…` or `releases/0.17.0-x86_64-pc-windows-msvc/…`.
fn folder_version(file: &Path) -> Option<String> {
    let names = names(file);
    let at = names
        .iter()
        .rposition(|n| ["versions", "releases"].contains(n))?;
    let name = names.get(at + 1)?;
    let end = ["-x86_64-", "-aarch64-"]
        .iter()
        .find_map(|arch| name.find(arch));
    let version = &name[..end.unwrap_or(name.len())];
    version
        .starts_with(|c: char| c.is_ascii_digit())
        .then(|| version.to_string())
}

fn folders_in(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

/// On Windows, Cursor's launcher starts the newest of the versions beside it.
fn cursor(cli: &Cli, file: &Path) -> Option<Option<String>> {
    let mut versions: Vec<PathBuf> = folders_in(&file.parent()?.join("versions"))
        .into_iter()
        .filter(|dir| manifest(dir).is_some_and(|m| named(cli, &m)))
        .collect();
    versions.sort();
    let newest = versions.pop()?;
    Some(folder_version(&newest))
}

/// Pi's own installer keeps its releases beside the launcher and notes which one is current.
fn managed_pi(cli: &Cli, file: &Path) -> Option<Option<String>> {
    let install = file.parent()?.parent()?.join("install");
    let current = String::from_utf8(small(&install.join("current-version"), 256)?).ok()?;
    let modules = install
        .join("releases")
        .join(current.trim())
        .join("node_modules");
    cli.packages
        .iter()
        .find_map(|name| manifest(&modules.join(name)))
        .map(|m| version_in(&m))
}

/// Hermes is a Python program: its launchers load the module `hermes_cli` or point to a checkout.
fn hermes(file: &Path) -> Option<Option<String>> {
    let data = small(file, LAUNCHER)?;
    let text = String::from_utf8_lossy(&data);
    let checkout = |dir: &Path| dir.join("hermes_cli").is_dir().then(|| dir.to_path_buf());
    let beside = || {
        let around = file.parent()?.parent()?;
        folders_in(around).iter().find_map(|dir| checkout(dir))
    };
    if !text.contains("hermes_cli") {
        // `<checkout>/.hermes/bin/hermes`, or the app's own launcher beside its checkout.
        let place = text
            .split(['"', '\'', ' ', '\n'])
            .find_map(|word| word.strip_suffix("/.hermes/bin/hermes"))
            .map(PathBuf::from);
        return place
            .and_then(|dir| checkout(&dir))
            .or_else(beside)
            .map(|dir| hermes_version(&dir));
    }
    let named = text
        .split("sys.path.insert(0, ")
        .skip(1)
        .find_map(|rest| {
            let quote = rest.chars().next().filter(|c| ['\'', '"'].contains(c))?;
            rest[1..].split(quote).next()
        })
        .map(|path| PathBuf::from(path.replace("\\\\", "\\")));
    if let Some(dir) = named {
        return checkout(&dir).map(|dir| hermes_version(&dir));
    }
    let python = text
        .lines()
        .filter_map(|line| line.rsplit_once("#!").map(|(_, rest)| rest))
        .map(|rest| PathBuf::from(rest.trim().trim_matches('"')))
        .find(|path| path.is_file());
    let programs = [Some(file.to_path_buf()), python];
    let installed = programs
        .iter()
        .flatten()
        .filter_map(|program| program.parent()?.parent())
        .flat_map(site_packages)
        .find_map(|dir| {
            let version = folders_in(&dir).iter().find_map(|package| {
                let name = package.file_name()?.to_str()?;
                let version = name.strip_prefix("hermes_agent-")?;
                Some(version.strip_suffix(".dist-info")?.to_string())
            });
            (version.is_some() || dir.join("hermes_cli").is_dir()).then_some(version)
        });
    installed.or_else(|| beside().map(|dir| hermes_version(&dir)))
}

fn hermes_version(checkout: &Path) -> Option<String> {
    let stamp = small(&checkout.join("install-stamp.json"), LAUNCHER)?;
    let stamp: Value = serde_json::from_slice(&stamp).ok()?;
    ["displayVersion", "baseVersion"]
        .iter()
        .find_map(|key| stamp[*key].as_str().map(str::to_owned))
}

fn site_packages(environment: &Path) -> Vec<PathBuf> {
    let mut out = vec![environment.join("Lib").join("site-packages")];
    out.extend(
        folders_in(&environment.join("lib"))
            .iter()
            .map(|python| python.join("site-packages")),
    );
    out.retain(|dir| dir.is_dir());
    out
}

/// Asks a program for its version, without a window, without input and without letting it update.
fn ask(program: &Path) -> Answer {
    ask_within(program, PATIENCE)
}

fn ask_within(program: &Path, patience: Duration) -> Answer {
    let mut command = crate::proc::command(program);
    command
        .arg("--version")
        .env("DISABLE_AUTOUPDATER", "1")
        .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
        .env("COPILOT_AUTO_UPDATE", "false")
        .env("OPENCODE_DISABLE_AUTOUPDATE", "1")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(home) = dirs::home_dir() {
        command.current_dir(home);
    }
    let Ok(mut child) = command.spawn() else {
        return Answer::Broken;
    };
    let output = child.stdout.take();
    let (sent, received) = mpsc::channel();
    std::thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(output) = output {
            let _ = output.take(4096).read_to_end(&mut text);
        }
        let _ = sent.send(String::from_utf8_lossy(&text).into_owned());
    });
    let until = Instant::now() + patience;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Answer::Unknown;
            }
        }
    };
    if !status.success() {
        return Answer::Broken;
    }
    // A process the program left behind can hold the pipe open for as long as it lives.
    let left = until.saturating_duration_since(Instant::now());
    let Ok(text) = received.recv_timeout(left) else {
        return Answer::Unknown;
    };
    number(&text).map_or(Answer::Unknown, Answer::Version)
}

/// The first word that looks like a version, such as `2.1.0` in `codex-cli 2.1.0`.
fn number(text: &str) -> Option<String> {
    text.split_whitespace()
        .map(|word| word.trim_start_matches('v').trim_end_matches(['.', ',']))
        .find(|word| word.starts_with(|c: char| c.is_ascii_digit()) && word.contains('.'))
        .map(str::to_owned)
}

/// Where to look: the PATH, then where installers and package managers put programs, as an app
/// started by the system does not get the PATH of the shell.
fn folders() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::env::split_paths(&crate::term::path_now()).collect();
    if let Some(home) = crate::paths::home() {
        out.extend(usual(&home));
    }
    if cfg!(unix) {
        out.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
        out.extend(listed(Path::new("/etc/paths")));
        let more = std::fs::read_dir("/etc/paths.d").into_iter().flatten();
        out.extend(more.flatten().flat_map(|file| listed(&file.path())));
    }
    let mut seen = HashSet::new();
    out.retain(|dir| dir.is_absolute() && seen.insert(dir.clone()));
    out
}

fn listed(file: &Path) -> Vec<PathBuf> {
    let text = small(file, SCRIPT).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// The folders for programs below the user's folder.
fn usual(home: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = [
        ".local/bin",
        ".opencode/bin",
        ".bun/bin",
        ".pi/agent/bin",
        ".hermes/bin",
        ".volta/bin",
        ".npm-global/bin",
        ".local/share/mise/shims",
        "bin",
    ]
    .iter()
    .map(|dir| home.join(dir))
    .collect();
    let prefix = npm_prefix(home);
    if cfg!(windows) {
        let local = home.join("AppData").join("Local");
        out.extend(
            [
                r"agy\bin",
                "cursor-agent",
                r"hermes\bin",
                r"Programs\OpenAI\Codex\bin",
                r"Microsoft\WinGet\Links",
                "pnpm",
                r"pnpm\bin",
            ]
            .map(|dir| local.join(dir)),
        );
        out.push(home.join(r"AppData\Roaming\npm"));
        out.push(home.join(r"scoop\shims"));
        out.push(home.join(r"AppData\Roaming\uv\tools\hermes-agent\Scripts"));
        out.extend(prefix);
    } else {
        out.push(home.join("Library/pnpm"));
        out.push(home.join("Library/pnpm/bin"));
        out.push(home.join(".local/share/pnpm"));
        out.extend(prefix.map(|dir| dir.join("bin")));
        for (versions, bin) in [
            (".nvm/versions/node", "bin"),
            (".local/share/fnm/node-versions", "installation/bin"),
            (
                "Library/Application Support/fnm/node-versions",
                "installation/bin",
            ),
            (".local/share/mise/installs/node", "bin"),
            (".asdf/installs/nodejs", "bin"),
        ] {
            out.extend(folders_in(&home.join(versions)).iter().map(|v| v.join(bin)));
        }
    }
    // Volta and mise put launchers of their own on the PATH; the packages lie elsewhere.
    let volta = if cfg!(windows) {
        home.join(r"AppData\Local\Volta")
    } else {
        home.join(".volta")
    };
    for name in CLIS.iter().flat_map(|cli| cli.packages) {
        let image = volta.join("tools/image/packages").join(name);
        out.push(image.join("bin"));
        out.push(image);
    }
    for tool in folders_in(&home.join(".local/share/mise/installs")) {
        out.push(tool.join("latest/bin"));
        out.push(tool.join("latest"));
    }
    out
}

/// The folder for global packages if the user set one for npm.
fn npm_prefix(home: &Path) -> Option<PathBuf> {
    let text = String::from_utf8(small(&home.join(".npmrc"), SCRIPT)?).ok()?;
    let value = text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "prefix").then(|| value.trim().trim_matches('"'))
    })?;
    let below = ["~/", "${HOME}/", "$HOME/"]
        .iter()
        .find_map(|start| value.strip_prefix(start));
    Some(below.map_or_else(|| PathBuf::from(value), |rest| home.join(rest)))
}

#[cfg(test)]
#[path = "clis_tests.rs"]
mod tests;
