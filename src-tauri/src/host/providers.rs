//! Starting Codex and Antigravity agents: what is checked before one is started, and the options
//! it gets. What it may do is up to the user's own config of the two.

use std::path::PathBuf;

use serde_json::Value;

use super::agents::{agent_name, working_tools};
use super::task_issues::named;
use super::{Core, Msg};
use crate::accounts::Account;
use crate::bus::{self, Message, PaneState};
use crate::held::{antigravity, codex, Hold};

/// How the first prompt of such an agent names the file with its task.
pub(super) const IN_FILE: &str = "It stands in the file";

/// The file with the task (`md`) or the settings (`json`) of the agent of a terminal.
pub(super) fn start_file(tab: &str, end: &str) -> PathBuf {
    crate::paths::state_dir()
        .join("start")
        .join(format!("{tab}.{end}"))
}

/// Removes what was written for the agent of a terminal that is closed.
pub(super) fn forget(tab: &str) {
    for end in ["md", "json"] {
        let _ = std::fs::remove_file(start_file(tab, end));
    }
    let _ = std::fs::remove_file(crate::paths::trust_file(tab));
}

/// The provider a request names; Claude unless it names one.
pub(super) fn provider(params: &Value) -> Result<&'static str, String> {
    let asked = params["provider"].as_str().unwrap_or("").trim();
    match asked.to_lowercase().as_str() {
        "" | "claude" => Ok("claude"),
        "codex" => Ok("codex"),
        "antigravity" => Ok("antigravity"),
        _ => Err(format!(
            "{asked:?} is not a provider: use claude, codex or antigravity"
        )),
    }
}

/// The names a request lists under `key`, each short and only of allowed characters.
pub(super) fn listed(
    params: &Value,
    key: &str,
    ok: fn(char) -> bool,
) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for v in params[key].as_array().into_iter().flatten() {
        let v = v.as_str().unwrap_or("").trim();
        if v.is_empty() || v.len() > 80 || !v.chars().all(ok) {
            return Err(format!("{v:?} is not allowed in {key}"));
        }
        out.push(v.to_string());
    }
    Ok(out)
}

/// Whether the agent of a terminal was started by another agent, the desktop app or a task.
pub(super) fn was_handed_out(pane: &PaneState) -> bool {
    pane.starter.is_some() || pane.task.is_some()
}

/// A Codex or Antigravity agent that may be started.
pub(super) struct Other {
    pub(super) model: String,
    pub(super) effort: String,
    pub(super) account: String,
    pub(super) mcp: Vec<String>,
    pub(super) lite: bool,
}

/// The slow part of a start, which must not hold up the host's loop.
pub(super) struct Prepare {
    pub(super) folder: String,
    pub(super) branch: Option<String>,
    /// The branch exists already: a helper works on it.
    pub(super) existing: bool,
    /// The model and effort Antigravity is asked about.
    pub(super) model: Option<(String, String)>,
}

impl Prepare {
    pub(super) fn run(
        &self,
        tx: &std::sync::mpsc::Sender<Msg>,
    ) -> Result<Option<crate::worktree::Made>, String> {
        if let Some((model, effort)) = &self.model {
            let asked = bus::now();
            let list = antigravity::listed()?;
            let fits = antigravity::fits(&list, model, effort);
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.take_antigravity_models(asked, &list)
            })));
            fits?;
        }
        let Some(branch) = &self.branch else {
            return Ok(None);
        };
        match self.existing {
            true => crate::worktree::add_branch(&self.folder, branch),
            false => crate::worktree::add(&self.folder, branch),
        }
        .map(Some)
    }
}

impl Core {
    /// Whether an account has room and keeps its reserve.
    pub(super) fn has_room(&self, account: &Account, now: f64) -> bool {
        self.above_reserve(&account.id, now) && self.full_account(&account.id, now).is_none()
    }

    /// The folder of an account of Codex or Antigravity.
    fn home_of_account(&self, account: &str) -> PathBuf {
        crate::paths::home().unwrap_or_default().join(account)
    }

    /// The account of that name, or the one of this provider with the most room.
    pub(super) fn account_with(&self, kind: &'static str, name: &str) -> Result<String, String> {
        self.account_matching(kind, name, |_| Ok(()))
    }

    fn account_matching(
        &self,
        kind: &'static str,
        name: &str,
        check: impl Fn(&Account) -> Result<(), String>,
    ) -> Result<String, String> {
        let (here, called) = (self.computer_name(), agent_name(kind));
        let all: Vec<&Account> = self.visible_accounts().filter(|a| a.kind == kind).collect();
        if all.is_empty() {
            return Err(match kind {
                "codex" => format!("There is no Codex account on {here}: add one in shellrunner's settings. Nothing was started."),
                _ => format!("Nobody is signed in to {called} on {here}: start agy there once. Nothing was started."),
            });
        }
        if !name.is_empty() {
            let id = self
                .named_account(name, Some(kind))
                .map_err(|e| format!("{e} Nothing was started."))?;
            let account = all
                .into_iter()
                .find(|a| a.id == id)
                .ok_or("The account is no longer available.")?;
            check(account)?;
            return Ok(id);
        }
        let now = bus::now();
        let mut free: Vec<_> = all
            .iter()
            .copied()
            .filter(|a| self.has_room(a, now))
            .collect();
        free.sort_by(|a, b| self.before(&a.id, &b.id, now));
        let mut refused = None;
        for account in free {
            match check(account) {
                Ok(()) => return Ok(account.id.clone()),
                Err(error) => {
                    refused.get_or_insert(error);
                }
            }
        }
        if let Some(error) = refused {
            return Err(error);
        }
        let held = all.iter().find(|a| self.full_account(&a.id, now).is_none());
        Err(match held {
            Some(a) => {
                let name = self.settings.name_of(&a.id);
                format!("{name} keeps the rest of its limit as a reserve; name it in account to use it anyway. Nothing was started.")
            }
            None => {
                let until = all.iter().filter_map(|a| self.full_account(&a.id, now));
                let next = until.fold(f64::INFINITY, f64::min);
                format!(
                    "{called} is at its usage limit on {here} and has room again in {}. Nothing was started.",
                    super::brief::say((next - now).max(0.0) as u64)
                )
            }
        })
    }

    /// Checks a Codex or Antigravity agent that is to be started, without starting anything.
    pub(super) fn plan_other(
        &self,
        kind: &'static str,
        params: &Value,
        folder: &str,
    ) -> Result<Other, String> {
        let (here, name) = (self.computer_name(), agent_name(kind));
        let word = |key: &str| params[key].as_str().unwrap_or("").trim().to_string();
        let installed = match kind {
            "codex" => crate::codex::codex_exe(),
            _ => antigravity::exe(),
        };
        if installed.is_none() {
            return Err(format!(
                "{name} is not installed on {here}. Nothing was started."
            ));
        }
        for key in ["tools", "skills"] {
            if params[key].as_array().is_some_and(|l| !l.is_empty()) {
                return Err(format!(
                    "{name} cannot be limited to chosen {key}: leave {key} out or start a Claude agent."
                ));
            }
        }
        let model = word("model");
        if !model.is_empty() && !super::others::valid_model(&model) {
            return Err(format!("{model:?} is not a model name"));
        }
        let effort = Some(word("effort")).filter(|e| e != "default");
        let effort = effort.unwrap_or_default();
        let lite = match word("profile").as_str() {
            "" | "lite" => true,
            "full" => false,
            p => return Err(format!("{p:?} is not a profile: use lite or full")),
        };
        let mcp = listed(params, "mcp", |c| {
            c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')
        })?;
        if !lite && !mcp.is_empty() {
            return Err("mcp only applies to the lite profile".into());
        }
        let check = |account: &Account| {
            self.check_codex_model(account, &model, &effort)
                .map_err(|e| self.guide.explain(kind, &model, e))
        };
        let account_name = word("account");
        let account = match kind {
            "codex" => self.account_matching(kind, &account_name, check)?,
            _ => self.account_with(kind, &account_name)?,
        };
        let home = self.home_of_account(&account);
        let servers = match kind {
            "codex" => codex::servers(&home, folder)?,
            _ => {
                antigravity::check_effort(&model, &effort)?;
                antigravity::servers(&home, folder)?
            }
        };
        if !servers.iter().any(|s| s == "shellrunner") {
            return Err(format!(
                "{name} does not know shellrunner's MCP server on {here}: choose Set up in shellrunner's settings"
            ));
        }
        if let Some(unknown) = mcp.iter().find(|m| !servers.contains(m)) {
            return Err(format!("{name} has no MCP server {unknown:?} on {here}."));
        }
        let other = Other {
            model,
            effort,
            account,
            mcp,
            lite,
        };
        let hold = self.hold(&other.mcp, lite);
        if kind == "codex" {
            codex::args(&home, folder, &hold)?;
        } else {
            antigravity::session(&home, folder, &hold)?;
            antigravity::args(&home)?;
        }
        Ok(other)
    }

    fn hold<'a>(&self, mcp: &'a [String], lite: bool) -> Hold<'a> {
        Hold {
            mcp,
            lite,
            tools_allowed: self.settings.allow_tools,
        }
    }

    /// The options with which a session trusts the folder it starts in.
    fn trust_options(&self, tab: &str, kind: &str, account: &str, folder: &str) -> Vec<String> {
        if !self.settings.consented || folder.is_empty() {
            return Vec::new();
        }
        let home = self.home_of_account(account);
        let options = match kind {
            "codex" => codex::trust(&home, folder),
            _ => antigravity::trust(&home, folder, &crate::paths::trust_file(tab)),
        };
        options.unwrap_or_else(|e| {
            crate::log::note(&format!("could not trust the folder of an agent: {e}"));
            Vec::new()
        })
    }

    /// The options of a Codex or Antigravity agent that somebody else than the user started: its
    /// model, effort and MCP servers. The user's own session only gets the trust in its folder.
    pub(super) fn start_args(
        &self,
        tab: &str,
        kind: &str,
        account: &str,
        pane: &PaneState,
        folder: &str,
    ) -> Result<Vec<String>, String> {
        if !was_handed_out(pane) {
            return Ok(self.trust_options(tab, kind, account, folder));
        }
        let home = self.home_of_account(account);
        let chosen = |value: &Option<String>| {
            let own = pane.chosen_for.as_deref() == Some(kind);
            value.clone().filter(|v| own && !v.is_empty())
        };
        let (model, effort) = (chosen(&pane.model), chosen(&pane.effort));
        let hold = self.hold(&pane.mcp, pane.profile.as_deref() != Some("full"));
        let mut args = match kind {
            "codex" => {
                let mut args = codex::args(&home, folder, &hold)?;
                args.extend(self.trust_options(tab, kind, account, folder));
                args
            }
            _ => {
                let file = start_file(tab, "json");
                bus::write_json(&file, &antigravity::session(&home, folder, &hold)?)
                    .map_err(|e| format!("The settings of the agent could not be written: {e}"))?;
                let file = file.to_string_lossy().into_owned();
                let mut args = antigravity::args(&home)?;
                args.extend(["--settings".into(), file]);
                args
            }
        };
        if let Some(model) = model {
            args.extend(["--model".into(), model]);
        }
        if let Some(effort) = effort {
            match kind {
                "codex" => {
                    args.extend(["-c".into(), format!("model_reasoning_effort=\"{effort}\"")])
                }
                _ => args.extend(["--effort".into(), effort]),
            }
        }
        Ok(args)
    }

    /// The variable, its value and the command line that start such an agent on its task. The task
    /// stands in a file, as a command line keeps neither its lines nor its length.
    pub(super) fn first_line(
        &self,
        tab: &str,
        kind: &str,
        account: &str,
        pane: &PaneState,
        folder: &str,
        message: &Message,
    ) -> Result<(&'static str, Option<String>, Vec<String>), String> {
        let held = self.start_args(tab, kind, account, pane, folder)?;
        let file = start_file(tab, "md");
        std::fs::create_dir_all(file.parent().unwrap_or(&file))
            .and_then(|()| crate::mcp::write_private(&file, &message.text))
            .map_err(|e| format!("The task could not be written: {e}"))?;
        let from = pane.started_by.as_deref().unwrap_or("another agent");
        let prompt = format!(
            "{} {from}. {IN_FILE} {}: read all of it first, then do it.",
            super::others::NEW_TASK,
            file.to_string_lossy()
        );
        let (var, value, mut argv) = self.program(kind, account);
        argv.extend(held);
        argv.extend((kind == "antigravity").then(|| "-i".to_string()));
        argv.push(prompt);
        Ok((var, value, argv))
    }

    /// The variable that names the account, its value and the program.
    pub(super) fn program(
        &self,
        kind: &str,
        account: &str,
    ) -> (&'static str, Option<String>, Vec<String>) {
        match kind {
            "codex" => {
                let own = account != ".codex";
                let dir = own.then(|| self.home_of_account(account));
                let dir = dir.map(|d| d.to_string_lossy().into_owned());
                ("CODEX_HOME", dir, vec!["codex".into()])
            }
            _ => (
                crate::antigravity::REPORTS,
                Some("on".into()),
                vec!["agy".into()],
            ),
        }
    }

    /// Gives a Claude that takes over from such an agent what a light Claude agent starts with.
    pub(super) fn lighten(
        &self,
        tab: &str,
        account: &str,
        pane: &mut PaneState,
    ) -> Result<(), String> {
        let light = pane.profile.as_deref() == Some("lite") && pane.mcp_config.is_none();
        if !light || !was_handed_out(pane) {
            return Ok(());
        }
        let shared = &self.settings.shared_mcp;
        let has = |name: &&String| {
            let one = std::slice::from_ref(*name);
            crate::install::lean_mcp_servers(account, one, shared).is_ok()
        };
        let names: Vec<String> = pane.mcp.iter().filter(has).cloned().collect();
        let servers = crate::install::lean_mcp_servers(account, &names, shared)?;
        pane.mcp_config = Some(write_servers(tab, &servers)?);
        pane.tools = Some(working_tools().join(","));
        Ok(())
    }
}

/// Writes the MCP servers of a lean Claude and returns the file.
pub(super) fn write_servers(tab: &str, servers: &Value) -> Result<String, String> {
    let file = crate::paths::data_dir()
        .join("mcp")
        .join(format!("{tab}.json"));
    std::fs::create_dir_all(file.parent().unwrap_or(&file)).map_err(|e| e.to_string())?;
    crate::mcp::write_private(&file, &servers.to_string()).map_err(|e| e.to_string())?;
    Ok(file.to_string_lossy().into_owned())
}

/// How a task names what works on it: `Opus`, or `Codex with gpt-6-luna`.
pub(super) fn worker(provider: &str, model: &str) -> String {
    if matches!(provider, "" | "claude") {
        let mut c = model.chars();
        let first = c.next().map(|f| f.to_uppercase().chain(c).collect());
        return first.unwrap_or_default();
    }
    let name = agent_name(provider);
    match model {
        "" => name.to_string(),
        model => format!("{name} with {model}"),
    }
}

/// Older computers would start a Claude, as they know no provider, or leave out the issues: they
/// refuse the methods they do not know.
pub(super) fn method_for(plain: &'static str, params: &Value) -> Result<&'static str, String> {
    Ok(match (provider(params)?, plain) {
        (_, "peer.task") if named(params) => "peer.task_with_issues",
        ("claude", plain) => plain,
        (_, "peer.task") => "peer.task_with_provider",
        _ => "peer.start_with_provider",
    })
}

/// What a computer answers to a method its version does not know.
pub(crate) const UNKNOWN_THERE: &str = "Only the computer itself may do this";

pub(super) fn too_old(error: String, params: &Value) -> String {
    if error.contains(UNKNOWN_THERE) && named(params) {
        return "That computer runs an older shellrunner, which knows no issues: update shellrunner there. Nothing was started.".into();
    }
    if error.contains(UNKNOWN_THERE) && !matches!(provider(params), Ok("claude")) {
        return "That computer runs an older shellrunner, which only starts Claude agents: update shellrunner there. Nothing was started.".into();
    }
    error
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_known_providers_are_taken_and_none_is_claude() {
        let of = |p: Value| provider(&json!({ "provider": p }));
        assert_eq!(provider(&json!({})), Ok("claude"));
        assert_eq!(of(json!("")), Ok("claude"));
        assert_eq!(of(json!(" Codex ")), Ok("codex"));
        assert_eq!(of(json!("antigravity")), Ok("antigravity"));
        assert!(of(json!("gemini"))
            .unwrap_err()
            .contains("use claude, codex or antigravity"));
    }

    #[test]
    fn a_computer_that_knows_no_provider_never_starts_a_claude_instead() {
        let (claude, codex) = (json!({}), json!({"provider": "codex"}));
        assert_eq!(method_for("peer.start", &claude), Ok("peer.start"));
        assert_eq!(
            method_for("peer.start", &codex),
            Ok("peer.start_with_provider")
        );
        assert_eq!(
            method_for("peer.task", &codex),
            Ok("peer.task_with_provider")
        );
        assert!(too_old(UNKNOWN_THERE.into(), &codex).contains("update shellrunner there"));
        let issues = json!({"provider": "codex", "issues": [12]});
        assert_eq!(
            method_for("peer.task", &issues),
            Ok("peer.task_with_issues")
        );
        assert!(too_old(UNKNOWN_THERE.into(), &issues).contains("knows no issues"));
        assert_eq!(too_old(UNKNOWN_THERE.into(), &claude), UNKNOWN_THERE);
    }

    #[test]
    fn a_task_names_who_works_on_it() {
        assert_eq!(worker("", "opus"), "Opus");
        assert_eq!(worker("codex", ""), "Codex");
        assert_eq!(worker("codex", "gpt-6-luna"), "Codex with gpt-6-luna");
    }
}
