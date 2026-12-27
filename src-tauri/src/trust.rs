//! Trust for the folder an agent starts in, so that none of the three programs asks for it: Codex
//! and Antigravity take it for one session, Claude Code only from its config. Every other question
//! and right stays as the user set it.

use std::path::{Path, PathBuf};

use base64::Engine;
use serde_json::{json, Value};

use crate::held::{antigravity, codex, project_folders, real};

/// The subcommands of each program that never ask, as they start no session in the folder.
const COMMANDS: [(&str, &[&str]); 3] = [
    (
        "claude",
        &[
            "accept-program",
            "agents",
            "attach",
            "auth",
            "auto-mode",
            "config",
            "doctor",
            "gateway",
            "import",
            "install",
            "kill",
            "logs",
            "mcp",
            "plugin",
            "plugins",
            "purge",
            "respawn",
            "rm",
            "setup-token",
            "stop",
            "ultrareview",
            "update",
            "upgrade",
        ],
    ),
    (
        "codex",
        &[
            "app",
            "app-server",
            "apply",
            "archive",
            "completion",
            "debug",
            "delete",
            "doctor",
            "e",
            "exec",
            "exec-server",
            "features",
            "help",
            "login",
            "logout",
            "mcp",
            "migrate-nfs-db",
            "migrate-rollouts",
            "plugin",
            "queue",
            "remote-control",
            "review",
            "sandbox",
            "unarchive",
            "update",
        ],
    ),
    (
        "antigravity",
        &[
            "acp",
            "agent",
            "agents",
            "changelog",
            "conversations",
            "help",
            "install",
            "login",
            "logout",
            "mcp",
            "mic-serve",
            "models",
            "plugin",
            "plugins",
            "remote-control",
            "server",
            "update",
            "usage",
        ],
    ),
];

/// Options with which a program prints something and ends, or already has its answer.
const SILENT: [(&str, &[&str]); 3] = [
    (
        "claude",
        &["-p", "--print", "-v", "--version", "-h", "--help"],
    ),
    ("codex", &["-V", "--version", "-h", "--help"]),
    (
        "antigravity",
        &[
            "-p",
            "--print",
            "--prompt",
            "--settings",
            "--version",
            "-h",
            "--help",
        ],
    ),
];

/// The folder as Claude Code writes it: with slashes, and where it really is if a link leads there.
fn key(folder: &Path) -> String {
    let given = folder.to_string_lossy().replace('\\', "/");
    let given = match given.trim_end_matches('/') {
        "" => "/".to_string(),
        drive if drive.ends_with(':') => format!("{drive}/"),
        path => path.to_string(),
    };
    let found = real(&given).map(|r| r.replace('\\', "/"));
    let elsewhere = |r: &String| match cfg!(windows) {
        true => r.to_lowercase() != given.to_lowercase(),
        false => *r != given,
    };
    found.filter(elsewhere).unwrap_or(given)
}

/// Whether Claude Code starts in `folder` without asking: inside a repository one of the folders up
/// to its root or the main checkout of its worktree counts, outside of one every folder above.
fn covered(config: &Value, folder: &Path) -> bool {
    let has = |dir: &Path| config["projects"][key(dir).as_str()]["hasTrustDialogAccepted"] == true;
    if !folder.ancestors().any(|dir| dir.join(".git").exists()) {
        return folder.ancestors().any(has);
    }
    crate::repo::main_checkout(folder).is_some_and(|main| has(&main))
        || project_folders(&folder.to_string_lossy())
            .into_iter()
            .any(has)
}

/// Lets the Claude account with this config file trust `folder`, for a worktree through the
/// repository it belongs to, which is one entry for all of them. A folder that holds the home
/// folder is left out, as Claude Code would then trust nearly everything of the user.
pub fn claude(config: &Path, folder: &str, home: &Path) -> Result<bool, String> {
    let folder = Path::new(folder);
    if crate::paths::is_dev_on_real_accounts() || !folder.is_absolute() {
        return Ok(false);
    }
    let worktree = project_folders(&folder.to_string_lossy())
        .last()
        .is_some_and(|root| root.join(".git").is_file());
    let own = key(folder);
    let entry = crate::repo::main_checkout(folder)
        .filter(|_| worktree)
        .map_or_else(|| own.clone(), |main| key(&main));
    let below = |dir: &str| format!("{}/", dir.trim_end_matches('/').to_lowercase());
    let homes = [Some(home.to_path_buf()), dirs::home_dir()];
    let mut homes = homes.into_iter().flatten().map(|h| below(&key(&h)));
    let held = [below(&own), below(&entry)];
    if homes.any(|home| held.iter().any(|dir| home.starts_with(dir))) {
        return Ok(false);
    }
    crate::install::update_obj(config, false, |config| {
        if covered(config, folder) {
            return false;
        }
        let projects = config
            .as_object_mut()
            .map(|c| c.entry("projects").or_insert_with(|| json!({})))
            .and_then(Value::as_object_mut);
        let project = projects
            .map(|p| p.entry(entry.clone()).or_insert_with(|| json!({})))
            .and_then(Value::as_object_mut);
        let Some(project) = project else {
            return false;
        };
        project.insert("hasTrustDialogAccepted".into(), json!(true));
        true
    })
}

/// The folder in which a program the user typed asks for trust, if it does with these arguments.
fn asks_in(kind: &str, args: &[String], here: &Path) -> Option<PathBuf> {
    let of = |lists: &[(&str, &'static [&'static str])]| {
        let list = lists.iter().find(|(k, _)| *k == kind);
        list.map_or(&[][..], |(_, list)| *list)
    };
    let given = args.iter().take_while(|a| *a != "--");
    let given: Vec<&str> = given.map(String::as_str).collect();
    let is = |arg: &str, option: &str| {
        arg == option || arg.starts_with(option) && arg[option.len()..].starts_with('=')
    };
    let first = given.first().copied().unwrap_or("");
    if of(&COMMANDS).contains(&first)
        || given
            .iter()
            .any(|arg| of(&SILENT).iter().any(|option| is(arg, option)))
    {
        return None;
    }
    if kind != "codex" {
        return Some(here.to_path_buf());
    }
    let mut folder = here.to_path_buf();
    for (i, arg) in given.iter().enumerate() {
        let value = |short: &str, long: &str| match *arg == short || *arg == long {
            true => given.get(i + 1).copied(),
            false => arg.strip_prefix(long)?.strip_prefix('='),
        };
        if value("-c", "--config").is_some_and(|set| set.starts_with("projects")) {
            return None;
        }
        if let Some(named) = value("-C", "--cd") {
            folder = here.join(named);
        }
    }
    Some(folder)
}

/// `agent trust <kind> <arguments>`, which the shell calls before a program the user typed: takes
/// care of the trust and prints the options to add, each on a line, for PowerShell in base64.
pub fn run(args: &[String]) -> i32 {
    let (Some((kind, args)), Ok(here)) = (args.split_first(), std::env::current_dir()) else {
        return 2;
    };
    let settings: crate::settings::Settings =
        crate::bus::read_json(&crate::paths::state_dir().join("settings.json")).unwrap_or_default();
    let (Some(folder), Some(home)) = (asks_in(kind, args, &here), crate::paths::home()) else {
        return 0;
    };
    if !settings.consented {
        return 0;
    }
    let folder = folder.to_string_lossy();
    let dir = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let options = match kind.as_str() {
        "claude" => {
            let config = dir("CLAUDE_CONFIG_DIR").map(PathBuf::from);
            let config = config.unwrap_or_else(|| home.clone()).join(".claude.json");
            claude(&config, &folder, &home).map(|_| Vec::new())
        }
        "codex" => {
            let codex_home = dir("CODEX_HOME").map(PathBuf::from);
            let codex_home = codex_home.unwrap_or_else(|| home.join(".codex"));
            codex::trust(&codex_home, &folder)
        }
        "antigravity" => {
            let pane = std::env::var("SHELLRUNNER_PANE").unwrap_or_default();
            match crate::bus::valid_id(&pane) {
                true => antigravity::trust(
                    &home.join(".gemini"),
                    &folder,
                    &crate::paths::trust_file(&pane),
                ),
                false => Ok(Vec::new()),
            }
        }
        _ => return 2,
    };
    for option in options.unwrap_or_default() {
        match cfg!(windows) {
            true => println!(
                "{}",
                base64::engine::general_purpose::STANDARD.encode(option)
            ),
            false => println!("{option}"),
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Place(PathBuf);

    impl Place {
        fn new() -> Place {
            let dir = std::env::temp_dir().join(format!("sr-trust-{}", crate::bus::unique()));
            for sub in [
                "home",
                "plain/deep",
                "all/shop/.git/worktrees/wt",
                "all/shop/sub",
            ] {
                std::fs::create_dir_all(dir.join(sub)).unwrap();
            }
            let dir = PathBuf::from(real(&dir.to_string_lossy()).unwrap());
            let p = Place(dir);
            std::fs::create_dir_all(p.0.join("all/shop-wt/sub")).unwrap();
            let own = p.0.join("all/shop/.git/worktrees/wt");
            let link = format!("gitdir: {}\n", own.display());
            std::fs::write(p.0.join("all/shop-wt/.git"), link).unwrap();
            let back = p.0.join("all/shop-wt/.git").display().to_string();
            std::fs::write(own.join("gitdir"), back).unwrap();
            std::fs::write(own.join("commondir"), "../..").unwrap();
            crate::paths::TEST_ROOT.set(Some(p.0.clone()));
            p.config(&json!({"theme": "dark"}).to_string());
            p
        }

        fn at(&self, sub: &str) -> String {
            let path = sub.split('/').fold(self.0.clone(), |p, part| p.join(part));
            path.to_string_lossy().into_owned()
        }

        fn key(&self, sub: &str) -> String {
            self.at(sub).replace('\\', "/")
        }

        fn file(&self) -> PathBuf {
            self.0.join("claude.json")
        }

        fn config(&self, text: &str) {
            std::fs::write(self.file(), text).unwrap();
        }

        fn trusting(&self, sub: &str) {
            let yes = json!({"hasTrustDialogAccepted": true});
            self.config(&json!({"projects": {self.key(sub): yes}}).to_string());
        }

        fn trust(&self, sub: &str) -> Result<bool, String> {
            claude(&self.file(), &self.at(sub), &self.0.join("home"))
        }

        /// The folders the config trusts.
        fn trusted(&self) -> Vec<String> {
            let config: Value = crate::bus::read_json(&self.file()).unwrap();
            let projects = config["projects"].as_object().into_iter().flatten();
            projects
                .filter(|(_, p)| p["hasTrustDialogAccepted"] == true)
                .map(|(key, _)| key.clone())
                .collect()
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            crate::paths::TEST_ROOT.set(None);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn claude_trusts_exactly_the_folder_and_for_a_worktree_its_repository() {
        for (sub, entry) in [
            ("plain", "plain"),
            ("all/shop", "all/shop"),
            ("all/shop/sub", "all/shop/sub"),
            ("all/shop-wt", "all/shop"),
            ("all/shop-wt/sub", "all/shop"),
        ] {
            let p = Place::new();
            assert_eq!(p.trust(sub), Ok(true), "{sub}");
            assert_eq!(p.trusted(), [p.key(entry)], "{sub}");
            assert_eq!(p.trust(sub), Ok(false), "{sub} is trusted once");
            let config: Value = crate::bus::read_json(&p.file()).unwrap();
            assert_eq!(config["theme"], "dark");
        }
    }

    #[test]
    fn a_trusted_folder_above_a_repository_does_not_count_for_it() {
        let p = Place::new();
        p.trusting("all");
        assert_eq!(p.trust("all/shop-wt"), Ok(true));
        assert_eq!(p.trusted(), [p.key("all"), p.key("all/shop")]);
        p.trusting("all");
        assert_eq!(p.trust("all/shop"), Ok(true));
        p.trusting("plain");
        assert_eq!(p.trust("plain/deep"), Ok(false), "Claude trusts it already");
        for sub in ["all/shop/sub", "all/shop-wt"] {
            p.trusting("all/shop");
            assert_eq!(p.trust(sub), Ok(false), "{sub}");
        }
    }

    #[test]
    fn what_the_user_wrote_stays_and_a_config_that_cannot_be_read_is_left_alone() {
        let p = Place::new();
        let shop = json!({"allowedTools": ["Bash(ls)"], "hasTrustDialogAccepted": false});
        p.config(&json!({"projects": {p.key("plain"): shop}}).to_string());
        assert_eq!(p.trust("plain"), Ok(true));
        let config: Value = crate::bus::read_json(&p.file()).unwrap();
        let project = &config["projects"][p.key("plain").as_str()];
        assert_eq!(project["allowedTools"], json!(["Bash(ls)"]));
        for broken in ["{\"projects\": ", "[]", "{\"projects\": 1}"] {
            p.config(broken);
            assert_ne!(p.trust("plain"), Ok(true), "{broken}");
            assert_eq!(std::fs::read_to_string(p.file()).unwrap(), broken);
        }
        std::fs::remove_file(p.file()).unwrap();
        assert_eq!(p.trust("plain"), Ok(false));
        assert!(!p.file().exists());
    }

    #[test]
    fn a_folder_that_holds_the_home_folder_is_never_trusted_for_good() {
        let p = Place::new();
        assert_eq!(p.trust("home"), Ok(false));
        assert_eq!(p.trust(""), Ok(false));
        assert!(p.trusted().is_empty());
    }

    #[test]
    fn a_worktree_of_a_home_folder_that_is_a_repository_gets_no_trust() {
        let p = Place::new();
        let own = p.0.join("home/.git/worktrees/dots");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(p.0.join("dots")).unwrap();
        let link = format!("gitdir: {}\n", own.display());
        std::fs::write(p.0.join("dots/.git"), link).unwrap();
        let back = p.0.join("dots/.git").display().to_string();
        std::fs::write(own.join("gitdir"), back).unwrap();
        assert_eq!(p.trust("dots"), Ok(false));
        assert!(p.trusted().is_empty());
    }

    #[test]
    fn a_trusted_folder_above_a_submodule_does_not_count_for_it() {
        let p = Place::new();
        std::fs::create_dir_all(p.0.join("all/shop/.git/modules/lib")).unwrap();
        std::fs::create_dir_all(p.0.join("all/shop/lib")).unwrap();
        std::fs::write(
            p.0.join("all/shop/lib/.git"),
            "gitdir: ../.git/modules/lib\n",
        )
        .unwrap();
        p.trusting("all");
        assert_eq!(p.trust("all/shop/lib"), Ok(true));
        assert_eq!(p.trusted(), [p.key("all"), p.key("all/shop/lib")]);
    }

    #[test]
    fn only_a_start_that_asks_gets_trust() {
        let here = std::env::temp_dir();
        let asks = |kind: &str, args: &str| {
            let args: Vec<String> = args.split_whitespace().map(str::to_owned).collect();
            asks_in(kind, &args, &here)
        };
        for (kind, args) in [
            ("claude", ""),
            ("claude", "--resume abc"),
            ("claude", "--model opus fix -- -p"),
            ("codex", ""),
            ("codex", "resume --last"),
            ("codex", "projects are what this is about"),
            ("codex", "-c model=x fix"),
            ("antigravity", "-i hello"),
        ] {
            assert_eq!(asks(kind, args), Some(here.clone()), "{kind} {args}");
        }
        for (kind, args) in [
            ("claude", "-p hello"),
            ("claude", "mcp list"),
            ("claude", "--version"),
            ("codex", "exec hello"),
            ("codex", "-c projects={} fix"),
            ("codex", "--config=projects={} fix"),
            ("antigravity", "--print hello"),
            ("antigravity", "--settings x.json"),
            ("antigravity", "models"),
        ] {
            assert_eq!(asks(kind, args), None, "{kind} {args}");
        }
        assert_eq!(asks("codex", "-C sub fix"), Some(here.join("sub")));
        assert_eq!(asks("codex", "--cd=sub"), Some(here.join("sub")));
    }
}
