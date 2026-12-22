use super::*;
use serde_json::json;
use std::cell::RefCell;

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let dir = std::env::temp_dir().join(format!("sr-clis-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Place(std::fs::canonicalize(dir).unwrap())
    }

    fn at(&self, path: &str) -> PathBuf {
        path.split('/')
            .fold(self.0.clone(), |dir, name| dir.join(name))
    }

    fn write(&self, path: &str, data: impl AsRef<[u8]>) -> PathBuf {
        let file = self.at(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, data).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        file
    }

    /// A program as a compiler would build it, with its signer's certificate at the end.
    fn program(&self, path: &str, signer: &str) -> PathBuf {
        let mut data = vec![0u8; 200_000];
        data.extend(signer.as_bytes());
        data.extend([0u8; 9_000]);
        self.write(&exe(path), data)
    }

    /// A globally installed npm package with the launcher npm writes for it.
    fn npm(&self, command: &str, package: &str, version: &str) {
        let (modules, main) = if cfg!(windows) {
            ("npm/node_modules", "dist/cli.js")
        } else {
            ("lib/node_modules", "dist/cli.js")
        };
        let manifest = json!({"name": package, "version": version}).to_string();
        self.write(&format!("{modules}/{package}/package.json"), manifest);
        let main = self.write(
            &format!("{modules}/{package}/{main}"),
            "#!/usr/bin/env node",
        );
        #[cfg(windows)]
        {
            let _ = main;
            let package = package.replace('/', "\\");
            let start = format!(
                "@ECHO off\r\n\"%_prog%\"  \"%dp0%\\node_modules\\{package}\\dist\\cli.js\" %*\r\n"
            );
            self.write(&format!("npm/{command}.cmd"), start);
        }
        #[cfg(unix)]
        self.link(&main, &format!("npm/{command}"));
    }

    #[cfg(unix)]
    fn link(&self, to: &Path, path: &str) {
        let link = self.at(path);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(to, link).unwrap();
    }

    fn find(&self, folders: &[&str]) -> Vec<(&'static str, Option<String>)> {
        self.look(folders, &mut Asked::default(), &|_| {
            Answer::Version("9.9.9".into())
        })
    }

    fn look(
        &self,
        folders: &[&str],
        asked: &mut Asked,
        ask: &dyn Fn(&Path) -> Answer,
    ) -> Vec<(&'static str, Option<String>)> {
        let folders: Vec<PathBuf> = folders.iter().map(|dir| self.at(dir)).collect();
        find(&folders, asked, ask)
            .into_iter()
            .map(|cli| (cli.kind, cli.version))
            .collect()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn exe(path: &str) -> String {
    format!("{path}{}", std::env::consts::EXE_SUFFIX)
}

fn is(kind: &'static str, version: &str) -> (&'static str, Option<String>) {
    (kind, Some(version.to_string()))
}

#[test]
fn packages_of_npm_are_found_with_their_version() {
    let place = Place::new("npm");
    place.npm("claude", "@anthropic-ai/claude-code", "2.1.0");
    place.npm("codex", "@openai/codex", "0.17.0");
    place.npm("copilot", "@github/copilot", "1.0.1");
    place.npm("opencode", "opencode-ai", "1.19.0");
    place.npm("pi", "@earendil-works/pi-coding-agent", "1.11.0");
    assert_eq!(
        place.find(&["npm"]),
        [
            is("claude", "2.1.0"),
            is("codex", "0.17.0"),
            is("copilot", "1.0.1"),
            is("opencode", "1.19.0"),
            is("pi", "1.11.0"),
        ]
    );
}

#[test]
fn programs_of_the_installers_are_found_by_their_signer() {
    let place = Place::new("signed");
    for (command, windows, mac) in [
        ("claude", "Anthropic, PBC", "Anthropic PBC (Q6L2SF6YDW)"),
        ("codex", "OpenAI OpCo, LLC", "OpenAI OpCo, LLC (2DC432GLL2)"),
        ("agy", "Google LLC", "Google LLC (EQHXZ8M8AV)"),
        ("copilot", "GitHub, Inc.", "GitHub (VEKTX9H2N7)"),
        (
            "opencode",
            "Anomaly Innovations, Inc",
            "Anomaly Innovations, Inc. (5NZ4Q7NXJ4)",
        ),
    ] {
        place.program(&format!("windows/{command}"), windows);
        place.program(
            &format!("mac/{command}"),
            &format!("Developer ID Application: {mac}"),
        );
    }
    let all = ["claude", "codex", "antigravity", "copilot", "opencode"].map(|k| is(k, "9.9.9"));
    assert_eq!(place.find(&["windows"]), all);
    assert_eq!(place.find(&["mac"]), all);
}

#[test]
fn other_programs_with_the_same_names_do_not_count() {
    let place = Place::new("foreign");
    let ask = |file: &Path| -> Answer { panic!("{} was started", file.display()) };
    for (command, package) in [
        ("pi", "pi"),
        ("claude", "claude"),
        ("codex", "codex"),
        ("copilot", "@aws/copilot"),
        ("agent", "agent"),
        ("hermes", "hermes-engine"),
    ] {
        place.npm(command, package, "1.0.0");
        place.program(&format!("signed/{command}"), "Microsoft Corporation");
        let script = if cfg!(windows) {
            format!("scripts/{command}.cmd")
        } else {
            format!("scripts/{command}")
        };
        place.write(&script, format!("echo {command} \"{command}/bin\"\n"));
        place.write(&exe(&format!("empty/{command}")), "");
    }
    let folders = ["npm", "signed", "scripts", "empty", "missing"];
    let mut asked = Asked::default();
    assert_eq!(place.look(&folders, &mut asked, &ask), []);

    place.npm("other", "@earendil-works/pi-coding-agent", "1.11.0");
    #[cfg(windows)]
    std::fs::rename(place.at("npm/other.cmd"), place.write("later/pi.cmd", "")).unwrap();
    #[cfg(unix)]
    std::fs::rename(place.at("npm/other"), place.write("later/pi", "")).unwrap();
    #[cfg(windows)]
    {
        let text = std::fs::read_to_string(place.at("later/pi.cmd")).unwrap();
        place.write("later/pi.cmd", text.replace("%dp0%", "%dp0%\\..\\npm"));
    }
    let folders = ["npm", "signed", "scripts", "empty", "later"];
    assert_eq!(
        place.look(&folders, &mut asked, &ask),
        [is("pi", "1.11.0")],
        "the real one behind a foreign one is found"
    );
}

#[test]
fn a_launcher_whose_program_is_gone_does_not_count() {
    let place = Place::new("broken");
    place.npm("pi", "@earendil-works/pi-coding-agent", "1.11.0");
    assert_eq!(place.find(&["npm"]).len(), 1);
    for modules in ["npm/node_modules", "lib/node_modules"] {
        let _ = std::fs::remove_dir_all(place.at(modules));
    }
    assert_eq!(place.find(&["npm"]), []);

    place.program("bin/agy", "Google LLC");
    let mut asked = Asked::default();
    assert_eq!(place.look(&["bin"], &mut asked, &|_| Answer::Broken), []);
    let found = place.look(&["bin"], &mut Asked::default(), &|_| Answer::Unknown);
    assert_eq!(found, [("antigravity", None)]);
}

#[test]
fn what_comes_and_goes_is_seen_and_each_program_is_asked_once() {
    let place = Place::new("changes");
    let count = RefCell::new(0);
    let ask = |_: &Path| {
        *count.borrow_mut() += 1;
        Answer::Version(format!("1.{}", count.borrow()))
    };
    let mut asked = Asked::default();
    assert_eq!(place.look(&["bin"], &mut asked, &ask), []);
    let agy = place.program("bin/agy", "Google LLC");
    for _ in 0..3 {
        assert_eq!(
            place.look(&["bin"], &mut asked, &ask),
            [is("antigravity", "1.1")]
        );
    }
    place.program("bin/agy", "Google LLC and an update");
    assert_eq!(
        place.look(&["bin"], &mut asked, &ask),
        [is("antigravity", "1.2")]
    );
    std::fs::remove_file(agy).unwrap();
    assert_eq!(place.look(&["bin"], &mut asked, &ask), []);
    assert!(asked.0.is_empty());
}

#[test]
fn a_program_updated_behind_its_launcher_is_asked_again() {
    let place = Place::new("behind");
    let program = place.program("apps/agy", "Google LLC");
    if cfg!(windows) {
        place.write("bin/agy.exe", "launcher");
        place.write("bin/agy.shim", format!("path = \"{}\"", program.display()));
    } else {
        let start = format!("#!/bin/sh\nexec \"{}\" \"$@\"\n", program.display());
        place.write("bin/agy", start);
    }
    let count = RefCell::new(0);
    let ask = |_: &Path| {
        *count.borrow_mut() += 1;
        Answer::Version(format!("1.{}", count.borrow()))
    };
    let mut asked = Asked::default();
    for _ in 0..2 {
        assert_eq!(
            place.look(&["bin"], &mut asked, &ask),
            [is("antigravity", "1.1")]
        );
    }
    place.program("apps/agy", "Google LLC and an update");
    assert_eq!(
        place.look(&["bin"], &mut asked, &ask),
        [is("antigravity", "1.2")]
    );
}

#[cfg(unix)]
#[test]
fn a_process_left_behind_does_not_hold_up_the_answer() {
    let place = Place::new("left-behind");
    let program = place.write("agy", "#!/bin/sh\nsleep 30 &\necho 1.0.0\n");
    let start = Instant::now();
    let answer = ask_within(&program, Duration::from_secs(2));
    assert_eq!(answer, Answer::Unknown);
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn cursor_is_found_through_its_versions() {
    let place = Place::new("cursor");
    let manifest = r#"{"name": "@anysphere/agent-cli-runtime", "private": true}"#;
    for version in ["2026.11.02-aaaaaaa", "2026.12.15-99da7c2"] {
        place.write(
            &format!("cursor-agent/versions/{version}/package.json"),
            manifest,
        );
        place.write(
            &format!("cursor-agent/versions/{version}/cursor-agent"),
            "#!/bin/sh",
        );
    }
    if cfg!(windows) {
        place.write("cursor-agent/agent.cmd", "@echo off");
        assert_eq!(
            place.find(&["cursor-agent"]),
            [is("cursor", "2026.12.15-99da7c2")]
        );
    }
    #[cfg(unix)]
    {
        let program = place.at("cursor-agent/versions/2026.11.02-aaaaaaa/cursor-agent");
        place.link(&program, "bin/agent");
        assert_eq!(place.find(&["bin"]), [is("cursor", "2026.11.02-aaaaaaa")]);
    }
}

#[test]
fn hermes_is_found_as_checkout_and_as_python_package() {
    let place = Place::new("hermes");
    let (name, windows) = (exe("hermes"), cfg!(windows));
    place.write("home/hermes-agent/hermes_cli/main.py", "");
    place.write(
        "home/hermes-agent/install-stamp.json",
        r#"{"baseVersion": "1.0.2"}"#,
    );
    let root = place
        .at("home/hermes-agent")
        .to_string_lossy()
        .replace('\\', "\\\\");
    let start =
        format!("import os\nsys.path.insert(0, '{root}')\nfrom hermes_cli.main import main\n");
    place.write(
        &format!("bin/{name}"),
        [&[0u8, 255, 7], start.as_bytes()].concat(),
    );
    assert_eq!(place.find(&["bin"]), [is("hermes", "1.0.2")]);
    std::fs::remove_dir_all(place.at("home/hermes-agent/hermes_cli")).unwrap();
    assert_eq!(place.find(&["bin"]), []);

    let (bin, site) = if windows {
        ("tool/Scripts", "tool/Lib/site-packages")
    } else {
        ("tool/bin", "tool/lib/python3.14/site-packages")
    };
    let start = "#!/usr/bin/python\nfrom hermes_cli.main import main\n";
    place.write(&format!("{bin}/{name}"), start);
    assert_eq!(place.find(&[bin]), []);
    place.write(
        &format!("{site}/hermes_agent-0.22.4.dist-info/METADATA"),
        "",
    );
    assert_eq!(place.find(&[bin]), [is("hermes", "0.22.4")]);
}

#[test]
fn pi_is_found_where_its_own_installer_puts_it() {
    let place = Place::new("managed-pi");
    let name = if cfg!(windows) { "pi.cmd" } else { "pi" };
    place.write(&format!("agent/bin/{name}"), "read install/current-version");
    place.write("agent/install/current-version", "1.11.0\n");
    assert_eq!(place.find(&["agent/bin"]), []);
    place.write(
        "agent/install/releases/1.11.0/node_modules/@earendil-works/pi-coding-agent/package.json",
        r#"{"name": "@earendil-works/pi-coding-agent", "version": "1.11.0"}"#,
    );
    assert_eq!(place.find(&["agent/bin"]), [is("pi", "1.11.0")]);
}

#[cfg(unix)]
#[test]
fn homebrew_is_found_through_links_and_wrappers() {
    let place = Place::new("brew");
    for (command, program) in [
        ("claude", "Caskroom/claude-code/2.1.352/claude"),
        ("codex", "Caskroom/codex/0.179.0/bin/codex"),
        ("copilot", "Caskroom/copilot-cli/1.0.129/copilot"),
        ("opencode", "Cellar/opencode/2.5.1/bin/opencode"),
        ("hermes", "Cellar/hermes-agent/0.22.4/bin/hermes"),
        ("pi", "Cellar/pi-coding-agent/1.10.0/bin/pi"),
    ] {
        let file = place.write(program, "program");
        place.link(&file, &format!("bin/{command}"));
    }
    let folder = "Caskroom/cursor-cli/2026.12.15-99da7c2/dist-package";
    let cursor = place.write(&format!("{folder}/cursor-agent"), "#!/bin/sh");
    place.write(
        &format!("{folder}/package.json"),
        r#"{"name": "@anysphere/agent-cli-runtime"}"#,
    );
    place.link(&cursor, "bin/cursor-agent");
    let agy = place.write("Caskroom/antigravity-cli/1.6.1,583/antigravity", "program");
    let wrapper = format!(
        "#!/bin/bash\nAGY_CLI_DISABLE_AUTO_UPDATE=\"true\" exec \"{}\"  \"$@\"\n",
        agy.display()
    );
    place.write("bin/agy", wrapper);
    assert_eq!(
        place.find(&["bin"]),
        [
            is("claude", "2.1.352"),
            is("codex", "0.179.0"),
            is("antigravity", "1.6.1"),
            is("copilot", "1.0.129"),
            is("cursor", "2026.12.15-99da7c2"),
            is("opencode", "2.5.1"),
            is("pi", "1.10.0"),
            is("hermes", "0.22.4"),
        ]
    );
    std::fs::remove_file(agy).unwrap();
    assert!(!place
        .find(&["bin"])
        .iter()
        .any(|(kind, _)| *kind == "antigravity"));
}

#[test]
fn launchers_of_pnpm_and_scoop_are_followed() {
    let place = Place::new("launchers");
    let package = "store/node_modules/@openai/codex";
    place.write(
        &format!("{package}/package.json"),
        r#"{"name": "@openai/codex", "version": "0.17.0"}"#,
    );
    place.write(&format!("{package}/bin/codex.js"), "");
    if cfg!(windows) {
        let start = "@node  \"%~dp0\\..\\store\\node_modules\\@openai\\codex\\bin\\codex.js\" %*";
        place.write("pnpm/codex.cmd", start);
        let real = place.program("apps/opencode", "Anomaly Innovations, Inc");
        place.write("pnpm/opencode.exe", "launcher");
        place.write(
            "pnpm/opencode.shim",
            format!("path = \"{}\"", real.display()),
        );
        let found = place.find(&["pnpm"]);
        assert_eq!(found, [is("codex", "0.17.0"), is("opencode", "9.9.9")]);
    } else {
        let start =
            "exec node  \"$basedir/../store/node_modules/@openai/codex/bin/codex.js\" \"$@\"";
        place.write("pnpm/codex", start);
        assert_eq!(place.find(&["pnpm"]), [is("codex", "0.17.0")]);
    }
}

#[test]
fn versions_are_read_from_paths_and_answers() {
    let version = |path: &str| folder_version(Path::new(path));
    let codex =
        "home/.codex/packages/standalone/releases/0.178.0-x86_64-pc-windows-msvc/bin/codex.exe";
    assert_eq!(version(codex).as_deref(), Some("0.178.0"));
    let claude = "home/.local/share/claude/versions/2.1.355";
    assert_eq!(version(claude).as_deref(), Some("2.1.355"));
    assert_eq!(version("home/.nvm/versions/node/v24.0.0/bin/codex"), None);
    assert_eq!(number("codex-cli 0.178.0\n").as_deref(), Some("0.178.0"));
    assert_eq!(number("opencode v2.5.1").as_deref(), Some("2.5.1"));
    assert_eq!(
        number("GitHub Copilot CLI 1.0.129.").as_deref(),
        Some("1.0.129")
    );
    assert_eq!(number("no version here"), None);
}

#[test]
fn folders_of_managers_that_a_shell_adds_are_looked_at() {
    let place = Place::new("folders");
    place.write(".npmrc", "audit=false\nprefix=~/packages\n");
    place.write(".nvm/versions/node/v24.0.0/bin/node", "");
    let folders = usual(&place.0);
    if cfg!(windows) {
        assert!(folders.contains(&place.at("packages")));
        assert!(folders.contains(&place.at("AppData/Roaming/npm")));
    } else {
        assert!(folders.contains(&place.at("packages/bin")));
        assert!(folders.contains(&place.at(".nvm/versions/node/v24.0.0/bin")));
    }
}
