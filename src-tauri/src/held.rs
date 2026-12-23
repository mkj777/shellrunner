//! The options of a Codex or Antigravity agent that another agent started, and what the two know
//! about models, MCP servers and trusted folders. What the agent may do is up to the user's config.

use std::path::Path;

use crate::codex::same_folder;

/// What an agent that was started keeps of the MCP servers of its account.
pub struct Hold<'a> {
    /// The servers it was given besides shellrunner's.
    pub mcp: &'a [String],
    /// Every other server is off.
    pub lite: bool,
    /// The user allowed shellrunner's tools without a question.
    pub tools_allowed: bool,
}

impl Hold<'_> {
    fn is_off(&self, server: &str) -> bool {
        self.lite && server != "shellrunner" && !self.mcp.iter().any(|m| m == server)
    }
}

/// The folders from `folder` up to the root of its repository, or only itself outside of one.
fn project_folders(folder: &str) -> Vec<&Path> {
    let folder = Path::new(folder);
    let depth = folder.ancestors().position(|dir| dir.join(".git").exists());
    folder.ancestors().take(depth.unwrap_or(0) + 1).collect()
}

/// The folder with its long name and without detours, as the CLIs write it.
fn real(folder: &str) -> Option<String> {
    let real = std::fs::canonicalize(folder).ok()?;
    let real = real.to_string_lossy().into_owned();
    Some(match real.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => real.trim_start_matches(r"\\?\").to_string(),
    })
}

/// Whether both name one folder, which Windows may also know by a short name.
fn same(a: &str, b: &str) -> bool {
    same_folder(a, b) || real(a).is_some_and(|a| real(b).is_some_and(|b| same_folder(&a, &b)))
}

fn listing(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [most @ .., last] => format!("{} or {last}", most.join(", ")),
    }
}

pub mod codex {
    use super::{listing, project_folders, same, Hold};
    use crate::codex_config::read;
    use serde_json::Value;
    use std::path::Path;

    const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

    /// The MCP servers a session in `folder` starts with, those of plugins left out.
    pub fn servers(home: &Path, folder: &str) -> Result<Vec<String>, String> {
        let mut out: Vec<String> = Vec::new();
        let own = project_folders(folder)
            .into_iter()
            .map(|dir| dir.join(".codex"));
        for dir in own.chain([home.to_path_buf()]) {
            let config = read(&dir.join("config.toml"))
                .ok_or("Codex's config.toml cannot be read. Nothing was started.")?;
            for (name, _) in config["mcp_servers"].as_object().into_iter().flatten() {
                if !out.contains(name) {
                    out.push(name.clone());
                }
            }
        }
        Ok(out)
    }

    /// Whether Codex starts in `folder` without asking: it trusts the folder, its repository or
    /// the main checkout of its worktree.
    pub fn trusts(home: &Path, folder: &str) -> bool {
        let config = read(&home.join("config.toml")).unwrap_or_default();
        let level = |dir: &str| {
            let projects = config["projects"].as_object()?;
            let (_, project) = projects.iter().find(|(path, _)| same(path, dir))?;
            project["trust_level"].as_str()
        };
        let root = project_folders(folder).last().map(|dir| dir.to_path_buf());
        let main = crate::repo::main_checkout(Path::new(folder));
        let repo = [root, main].into_iter().flatten();
        let repo = repo.map(|dir| dir.to_string_lossy().into_owned());
        std::iter::once(folder.to_string())
            .chain(repo)
            .find_map(|dir| level(&dir))
            == Some("trusted")
    }

    /// Refuses a model or an effort that the account's list of models does not have.
    pub fn check_model(home: &Path, model: &str, effort: &str) -> Result<(), String> {
        let config = read(&home.join("config.toml")).unwrap_or_default();
        let known: Value =
            crate::bus::read_json(&home.join("models_cache.json")).unwrap_or_default();
        let known = known["models"].as_array().filter(|_| {
            let provider = config["model_provider"].as_str();
            provider.is_none_or(|p| p == "openai")
        });
        let slug = |m: &Value| m["slug"].as_str().unwrap_or("").to_string();
        let wanted = match model {
            "" => config["model"].as_str().unwrap_or(""),
            model => model,
        };
        let found = known
            .into_iter()
            .flatten()
            .find(|m| !wanted.is_empty() && slug(m) == wanted);
        if let Some(known) = known.filter(|k| !model.is_empty() && !k.is_empty()) {
            if found.is_none() {
                let shown = known.iter().filter(|m| m["visibility"] == "list");
                let shown: Vec<String> = shown.map(slug).collect();
                let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
                return Err(format!(
                    "Codex has no model {model:?}: use {}.",
                    listing(&shown)
                ));
            }
        }
        if effort.is_empty() {
            return Ok(());
        }
        let levels = found.and_then(|m| m["supported_reasoning_levels"].as_array());
        let levels: Vec<&str> = match levels {
            Some(levels) => levels.iter().filter_map(|l| l["effort"].as_str()).collect(),
            None => EFFORTS.to_vec(),
        };
        if levels.contains(&effort) {
            return Ok(());
        }
        let of = found.map(|_| format!(" of {wanted}")).unwrap_or_default();
        Err(format!(
            "{effort:?} is not an effort{of} in Codex: use {}",
            listing(&levels)
        ))
    }

    /// The options of a session: a process of its own and the MCP servers it gets. Sandbox,
    /// network and approvals stay as the user's config has them.
    pub fn args(home: &Path, folder: &str, hold: &Hold) -> Result<Vec<String>, String> {
        // One process of its own, so that shellrunner's tools know their terminal.
        let mut args = vec!["--no-daemon".to_string()];
        let mut set = |key: &str, value: &str| args.extend(["-c".into(), format!("{key}={value}")]);
        let servers = servers(home, folder)?;
        let trusted = trusts(home, folder);
        let user = read(&home.join("config.toml")).unwrap_or_default();
        for server in servers.iter().filter(|s| hold.is_off(s)) {
            let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
            if !server.chars().all(plain) {
                return Err(format!(
                    "Codex's MCP server {server:?} cannot be switched off for one agent because of its name: start it with the profile full."
                ));
            }
            // Codex reads no project config of an untrusted folder, and refuses a server
            // that has neither a command nor a URL.
            if !trusted && user["mcp_servers"][server.as_str()].is_null() {
                let by_url = project_folders(folder)
                    .into_iter()
                    .filter_map(|dir| read(&dir.join(".codex").join("config.toml")))
                    .any(|config| config["mcp_servers"][server.as_str()]["url"].is_string());
                let (key, value) = match by_url {
                    true => ("url", "\"http://localhost\""),
                    false => ("command", "\"off\""),
                };
                set(&format!("mcp_servers.{server}.{key}"), value);
            }
            set(&format!("mcp_servers.{server}.enabled"), "false");
        }
        if hold.tools_allowed && servers.iter().any(|s| s == "shellrunner") {
            set(
                "mcp_servers.shellrunner.default_tools_approval_mode",
                "\"approve\"",
            );
        }
        if hold.lite {
            args.extend(["--disable", "apps", "--disable", "plugins"].map(String::from));
        }
        Ok(args)
    }
}

pub mod antigravity {
    use super::{listing, project_folders, real, same, Hold};
    use serde_json::{json, Value};
    use std::path::{Path, PathBuf};
    use std::process::Stdio;
    use std::time::Duration;

    const EFFORTS: [&str; 6] = ["none", "low", "medium", "high", "xhigh", "max"];
    const PATIENCE: Duration = Duration::from_secs(15);

    pub fn exe() -> Option<PathBuf> {
        let names: &[&str] = match cfg!(windows) {
            true => &["agy.exe", "agy.cmd"],
            false => &["agy"],
        };
        crate::shells::first_on_path(names).or_else(|| {
            dirs::data_local_dir()
                .filter(|_| cfg!(windows) && !crate::paths::is_isolated())
                .map(|d| d.join(r"agy\bin\agy.exe"))
                .filter(|p| p.is_file())
        })
    }

    fn object(file: &Path) -> Result<Value, String> {
        match std::fs::read_to_string(file) {
            Ok(text) if !text.trim().is_empty() => {
                serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| {
                    format!(
                        "Antigravity's {} cannot be read. Nothing was started.",
                        file.file_name().unwrap_or_default().to_string_lossy()
                    )
                })
            }
            _ => Ok(json!({})),
        }
    }

    fn settings(home: &Path) -> Result<Value, String> {
        object(&home.join("antigravity-cli").join("settings.json"))
    }

    /// The MCP servers a session in `folder` starts with, those of plugins left out.
    pub fn servers(home: &Path, folder: &str) -> Result<Vec<String>, String> {
        let mut out: Vec<String> = Vec::new();
        let own = project_folders(folder)
            .into_iter()
            .map(|dir| dir.join(".agents").join("mcp_config.json"));
        for file in own.chain([crate::antigravity::mcp_config(home)]) {
            for (name, _) in object(&file)?["mcpServers"]
                .as_object()
                .into_iter()
                .flatten()
            {
                if !out.contains(name) {
                    out.push(name.clone());
                }
            }
        }
        Ok(out)
    }

    fn trusted(settings: &Value) -> Vec<String> {
        let list = settings["trustedWorkspaces"].as_array();
        let list = list.into_iter().flatten().filter_map(Value::as_str);
        list.map(str::to_owned).collect()
    }

    /// Whether the user trusts `folder` or the main checkout of the worktree it is.
    pub fn trusts(home: &Path, folder: &str) -> bool {
        let list = trusted(&settings(home).unwrap_or_default());
        let has = |dir: &str| list.iter().any(|path| same(path, dir));
        let worktree = Path::new(folder).join(".git").is_file();
        let main = crate::repo::main_checkout(Path::new(folder)).filter(|_| worktree);
        has(folder) || main.is_some_and(|main| has(&main.to_string_lossy()))
    }

    pub fn check_effort(model: &str, effort: &str) -> Result<(), String> {
        if effort.is_empty() {
            return Ok(());
        }
        if !EFFORTS.contains(&effort) {
            return Err(format!(
                "{effort:?} is not an effort in Antigravity: use {}",
                listing(&EFFORTS)
            ));
        }
        if model.is_empty() {
            return Err("In Antigravity the effort belongs to the model: name a model too.".into());
        }
        Ok(())
    }

    /// Refuses what `agy` does not have: it would only warn and take another model. Asks the CLI,
    /// which takes a moment.
    pub fn check_model(model: &str, effort: &str) -> Result<(), String> {
        fits(&listed()?, model, effort)
    }

    /// What `agy models` prints.
    pub fn listed() -> Result<String, String> {
        let unread = "The models of Antigravity could not be read, so nothing was started.";
        let mut command = crate::proc::command(exe().ok_or(unread)?);
        command
            .arg("models")
            .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
            .stdin(Stdio::null());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let mut command = tokio::process::Command::from(command);
        let out = runtime
            .block_on(async {
                tokio::time::timeout(PATIENCE, command.kill_on_drop(true).output()).await
            })
            .ok()
            .and_then(Result::ok)
            .filter(|out| out.status.success())
            .ok_or(unread)?;
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// The models in the list of `agy models`, each with its efforts.
    pub fn models(list: &str) -> Vec<(String, Vec<String>)> {
        let mut out: Vec<(String, Vec<String>)> = Vec::new();
        let slugs = list.lines().filter_map(|line| line.split('\t').next());
        for slug in slugs
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.contains(' '))
        {
            let split = slug.rsplit_once('-').filter(|(_, e)| EFFORTS.contains(e));
            let (model, effort) = split.map_or((slug, None), |(m, e)| (m, Some(e.to_string())));
            match out.iter_mut().find(|(known, _)| known == model) {
                Some((_, efforts)) => efforts.extend(effort),
                None => out.push((model.to_string(), effort.into_iter().collect())),
            }
        }
        out
    }

    /// Whether the list of `agy models` has the model, whose name may end with its effort.
    pub(super) fn fits(list: &str, model: &str, effort: &str) -> Result<(), String> {
        let slugs: Vec<&str> = list
            .lines()
            .filter_map(|line| line.split('\t').next())
            .map(str::trim)
            .filter(|slug| !slug.is_empty() && !slug.contains(' '))
            .collect();
        let of = |slug: &str| {
            let (base, effort) = slug.rsplit_once('-')?;
            (base == model && EFFORTS.contains(&effort)).then(|| effort.to_string())
        };
        let efforts: Vec<String> = slugs.iter().filter_map(|slug| of(slug)).collect();
        let whole = slugs.contains(&model);
        if !whole && efforts.is_empty() {
            return Err(format!(
                "Antigravity has no model {model:?}: use {}.",
                listing(&slugs)
            ));
        }
        let ok = effort.is_empty()
            || efforts.iter().any(|e| e == effort)
            || whole && model.ends_with(&format!("-{effort}"));
        if ok {
            return Ok(());
        }
        let efforts: Vec<&str> = efforts.iter().map(String::as_str).collect();
        Err(match efforts.is_empty() {
            true => format!("{model} has no effort {effort:?} in Antigravity."),
            false => format!(
                "{model} has no effort {effort:?} in Antigravity: use {}.",
                listing(&efforts)
            ),
        })
    }

    /// The options before the settings: a process of its own, so that shellrunner's tools know their
    /// terminal, and auto mode like a Claude agent, unless the user chose a mode.
    pub fn args(home: &Path) -> Result<Vec<String>, String> {
        let mut args = vec!["--no-server".to_string()];
        if settings(home)?["agentMode"].is_null() {
            args.extend(["--mode", "auto"].map(String::from));
        }
        Ok(args)
    }

    /// The settings of one session, which `agy` puts above the user's and never saves. Its lists of
    /// rules replace the user's, so those are repeated.
    pub fn session(home: &Path, folder: &str, hold: &Hold) -> Result<Value, String> {
        let user = settings(home)?;
        let rules = |key: &str| {
            let list = user["permissions"][key].as_array();
            list.cloned().unwrap_or_default()
        };
        let mut deny = rules("deny");
        let servers = servers(home, folder)?;
        let off = servers.iter().filter(|s| hold.is_off(s));
        deny.extend(off.map(|server| json!(format!("mcp({server}/*)"))));
        let mut allow = rules("allow");
        if hold.tools_allowed {
            allow.push(json!("mcp(shellrunner/*)"));
        }
        let mut trusted = trusted(&user);
        // `agy` compares the text, and git writes the folders of Windows with slashes.
        let own = match cfg!(windows) {
            true => folder.replace('/', "\\"),
            false => folder.to_string(),
        };
        if trusts(home, folder) {
            for own in [Some(own), real(folder)].into_iter().flatten() {
                if !trusted.contains(&own) {
                    trusted.push(own);
                }
            }
        }
        Ok(json!({
            "trustedWorkspaces": trusted,
            "permissions": {"allow": allow, "ask": rules("ask"), "deny": deny},
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Dir {
            let dir = std::env::temp_dir().join(format!("sr-held-{}", crate::bus::unique()));
            std::fs::create_dir_all(dir.join("home")).unwrap();
            // A repository with one worktree beside it, as git writes them.
            std::fs::create_dir_all(dir.join("shop/.git/worktrees/wt")).unwrap();
            std::fs::create_dir_all(dir.join("shop-wt")).unwrap();
            std::fs::create_dir_all(dir.join("fake")).unwrap();
            let d = Dir(dir);
            let own = d.path("shop/.git/worktrees/wt");
            d.write("shop-wt/.git", &format!("gitdir: {own}\n"));
            d.write("fake/.git", &format!("gitdir: {own}\n"));
            d.write("shop/.git/worktrees/wt/commondir", "../..\n");
            let back = d.path("shop-wt/.git");
            d.write("shop/.git/worktrees/wt/gitdir", &format!("{back}\n"));
            d
        }

        fn path(&self, sub: &str) -> String {
            let path = sub.split('/').fold(self.0.clone(), |p, part| p.join(part));
            path.to_string_lossy().into_owned()
        }

        fn write(&self, sub: &str, text: &str) {
            let file = PathBuf::from(self.path(sub));
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }

        fn home(&self) -> PathBuf {
            self.0.join("home")
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn hold(mcp: &[String], lite: bool, tools_allowed: bool) -> Hold<'_> {
        Hold {
            mcp,
            lite,
            tools_allowed,
        }
    }

    const LOOSE: &str = "approval_policy = \"never\"\nsandbox_mode = \"danger-full-access\"\n\
        [mcp_servers.shellrunner]\ncommand = 'x'\n[mcp_servers.mail]\ncommand = 'x'\n\
        [mcp_servers.docs]\ncommand = 'x'\n";

    #[test]
    fn codex_gets_its_servers_and_keeps_the_rights_of_the_users_config() {
        let d = Dir::new();
        d.write("home/config.toml", LOOSE);
        d.write(
            "shop/.codex/config.toml",
            "[mcp_servers.repo]\ncommand = 'x'\n",
        );
        let args = |hold: Hold| {
            codex::args(&d.home(), &d.path("shop"), &hold)
                .unwrap()
                .join(" ")
        };
        let docs = ["docs".to_string()];
        let light = args(hold(&docs, true, false));
        for part in [
            "--no-daemon",
            "mcp_servers.mail.enabled=false",
            "mcp_servers.repo.command=\"off\"",
            "mcp_servers.repo.enabled=false",
            "--disable apps --disable plugins",
        ] {
            assert!(light.contains(part), "{part} is missing in {light}");
        }
        assert!(!light.contains("mcp_servers.docs") && !light.contains("mcp_servers.shellrunner"));
        let full = args(hold(&[], false, true));
        assert!(
            !full.contains("enabled=false") && !full.contains("--disable"),
            "{full}"
        );
        for rights in ["sandbox", "approval ", "approvals_reviewer", "network"] {
            assert!(!light.contains(rights) && !full.contains(rights), "{full}");
        }
        assert!(full.contains("shellrunner.default_tools_approval_mode=\"approve\""));
    }

    #[test]
    fn a_server_that_cannot_be_switched_off_is_not_left_on_in_silence() {
        let d = Dir::new();
        d.write(
            "home/config.toml",
            "[mcp_servers.\"my mail\"]\ncommand = 'x'\n",
        );
        let args = |lite| codex::args(&d.home(), &d.path("shop"), &hold(&[], lite, false));
        assert!(args(true).unwrap_err().contains("my mail"));
        assert!(args(false).is_ok());
        d.write("home/config.toml", "not = = toml");
        assert!(args(false).is_err());
    }

    #[test]
    fn antigravity_gets_its_servers_and_keeps_the_rights_of_the_users_settings() {
        let d = Dir::new();
        let user = json!({"toolPermission": "always-proceed", "model": "Gemini",
            "trustedWorkspaces": [d.path("shop")], "permissions": {
                "allow": ["command(*)"], "ask": ["command(git push)"], "deny": ["command(rm)"]}});
        d.write("home/antigravity-cli/settings.json", &user.to_string());
        let servers = json!({"mcpServers": {"shellrunner": {}, "mail": {}, "docs": {}}});
        d.write("home/config/mcp_config.json", &servers.to_string());
        let docs = ["docs".to_string()];
        let wt = d.path("shop-wt");
        let s = antigravity::session(&d.home(), &wt, &hold(&docs, true, false)).unwrap();
        let keys: Vec<&String> = s.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["trustedWorkspaces", "permissions"], "no rights");
        assert_eq!(s["permissions"]["allow"], json!(["command(*)"]));
        assert_eq!(s["permissions"]["ask"], json!(["command(git push)"]));
        assert_eq!(
            s["permissions"]["deny"],
            json!(["command(rm)", "mcp(mail/*)"])
        );
        let trusted = s["trustedWorkspaces"].as_array().unwrap();
        assert!(trusted.contains(&json!(d.path("shop"))) && trusted.contains(&json!(wt)));
        let slashes = wt.replace('\\', "/");
        let same = antigravity::session(&d.home(), &slashes, &hold(&docs, true, false)).unwrap();
        assert_eq!(same["trustedWorkspaces"], s["trustedWorkspaces"]);
        let s = antigravity::session(&d.home(), &wt, &hold(&[], false, true)).unwrap();
        let allow = json!(["command(*)", "mcp(shellrunner/*)"]);
        assert_eq!(s["permissions"]["allow"], allow);
        let args = || antigravity::args(&d.home()).unwrap().join(" ");
        assert_eq!(args(), "--no-server --mode auto");
        let plan = json!({"agentMode": "plan"}).to_string();
        d.write("home/antigravity-cli/settings.json", &plan);
        assert_eq!(args(), "--no-server", "the user's own mode counts");
        assert_eq!(s["permissions"]["deny"], json!(["command(rm)"]));
        d.write("home/antigravity-cli/settings.json", "{broken");
        assert!(antigravity::session(&d.home(), &wt, &hold(&[], true, false)).is_err());
    }

    #[test]
    fn trust_reaches_a_worktree_of_the_repository_but_no_folder_that_poses_as_one() {
        let d = Dir::new();
        let list = json!({"trustedWorkspaces": [d.path("shop")]});
        d.write("home/antigravity-cli/settings.json", &list.to_string());
        let config = format!(
            "[projects.'{}']\ntrust_level = \"trusted\"\n",
            d.path("shop")
        );
        d.write("home/config.toml", &config);
        for (folder, trusted) in [
            ("shop", true),
            ("shop-wt", true),
            ("fake/../shop-wt", true),
            ("fake", false),
        ] {
            let folder = d.path(folder);
            assert_eq!(antigravity::trusts(&d.home(), &folder), trusted, "{folder}");
            assert_eq!(codex::trusts(&d.home(), &folder), trusted, "{folder}");
        }
    }

    #[test]
    fn codex_refuses_a_model_or_effort_it_does_not_have() {
        let d = Dir::new();
        let check = |model: &str, effort: &str| codex::check_model(&d.home(), model, effort);
        assert!(check("whatever", "high").is_ok(), "nothing is known yet");
        assert!(check("", "none").unwrap_err().contains("low, medium"));
        let levels =
            |all: &[&str]| -> Vec<_> { all.iter().map(|e| json!({"effort": e})).collect() };
        let models = json!({"models": [
            {"slug": "gpt-6-luna", "visibility": "list", "supported_reasoning_levels": levels(&["low", "high"])},
            {"slug": "gpt-old", "visibility": "hide", "supported_reasoning_levels": levels(&["ultra"])},
        ]});
        d.write("home/models_cache.json", &models.to_string());
        assert!(check("gpt-6-luna", "high").is_ok() && check("gpt-old", "ultra").is_ok());
        let error = check("gpt-7", "").unwrap_err();
        assert!(
            error.contains("gpt-6-luna") && !error.contains("gpt-old"),
            "{error}"
        );
        let error = check("gpt-6-luna", "ultra").unwrap_err();
        assert!(
            error.contains("of gpt-6-luna") && error.contains("low or high"),
            "{error}"
        );
        d.write("home/config.toml", "model = \"gpt-6-luna\"\n");
        assert!(check("", "max").unwrap_err().contains("gpt-6-luna"));
    }

    #[test]
    fn antigravity_refuses_a_model_or_effort_it_does_not_have() {
        let list = "gemini-4-carbon-low\tGemini Carbon (Low)\ngemini-4-carbon-high\tGemini Carbon (High)\ngemini-pro\tPro\n";
        let fits = |model: &str, effort: &str| antigravity::fits(list, model, effort);
        for (model, effort) in [
            ("gemini-4-carbon", ""),
            ("gemini-4-carbon", "high"),
            ("gemini-4-carbon-high", ""),
            ("gemini-4-carbon-high", "high"),
            ("gemini-pro", ""),
        ] {
            assert_eq!(fits(model, effort), Ok(()), "{model} {effort}");
        }
        let low_high = vec!["low".to_string(), "high".to_string()];
        assert_eq!(
            antigravity::models(list),
            [
                ("gemini-4-carbon".to_string(), low_high),
                ("gemini-pro".to_string(), vec![])
            ]
        );
        assert!(fits("gemini-9", "").unwrap_err().contains("gemini-pro"));
        assert!(fits("gemini-4-carbon", "max")
            .unwrap_err()
            .contains("low or high"));
        assert!(fits("gemini-4-carbon-high", "low").is_err());
        assert!(fits("gemini-pro", "high").is_err());
        assert!(antigravity::check_effort("", "high")
            .unwrap_err()
            .contains("name a model"));
        assert!(antigravity::check_effort("gemini-pro", "ultra").is_err());
    }
}
