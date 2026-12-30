//! The state of the model overview that counts here: the shipped or the last downloaded one, the
//! user's own changes and what the accounts can run.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{state_file, Core, Msg};
use crate::bus;
use crate::guide::{day, parse, plain, Catalog, Here, Own, Pick, LARGEST, SHIPPED};
use crate::held::{antigravity, codex};
use crate::limits::Usage;

const URL: &str = "https://raw.githubusercontent.com/mkj777/shellrunner/main/models/catalog.json";
/// Seconds between two downloads, and after one that failed.
const EVERY: f64 = 12.0 * 3600.0;
const AGAIN: f64 = 3600.0;
const MODEL_TTL: f64 = 300.0;
/// How many tasks the user can change or add.
const MOST_OWN: usize = 50;

type Listed = Vec<(String, Vec<String>)>;

/// What is kept of the last download.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Kept {
    text: Option<String>,
    checked: Option<f64>,
    error: Option<String>,
}

pub(super) struct Guide {
    now: Catalog,
    /// The state that came with this version. Only it may refuse a model.
    shipped: Catalog,
    kept: Kept,
    asked: f64,
    loading: bool,
    /// The models `agy` listed.
    antigravity: Option<Listed>,
    antigravity_asked: f64,
    antigravity_read_at: f64,
    antigravity_loading: bool,
}

fn today() -> i64 {
    (bus::now() / 86_400.0) as i64
}

/// Tests of the whole host ask nobody unless they name where.
fn url() -> Option<String> {
    let own = std::env::var("SHELLRUNNER_MODELS_URL").ok();
    own.or_else(|| (!crate::paths::is_isolated()).then(|| URL.to_string()))
}

/// The newer of two states. One as old as the known one replaces it, as it can be a correction.
fn newer(known: &Catalog, text: &str, today: i64) -> Result<Option<Catalog>, String> {
    let other = parse(text, today)?;
    Ok((day(&other.updated) >= day(&known.updated)).then_some(other))
}

async fn download(url: String) -> Result<String, String> {
    let offline = |_| "Offline".to_string();
    let mut answer = reqwest::Client::new()
        .get(url)
        .header("User-Agent", "shellrunner")
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(offline)?;
    if !answer.status().is_success() {
        return Err(format!("Error {}", answer.status().as_u16()));
    }
    let mut body = Vec::new();
    while let Some(part) = answer.chunk().await.map_err(offline)? {
        body.extend_from_slice(&part);
        if body.len() > LARGEST {
            return Err("The new state was refused: it is too large".into());
        }
    }
    String::from_utf8(body).map_err(|_| "The new state was refused: it is not text".into())
}

/// The models and efforts Codex lists for an account; none if it has not asked yet.
fn codex_models(cache: &Value) -> Option<Listed> {
    let shown = cache["models"].as_array()?.iter();
    let shown = shown.filter(|m| m["visibility"] == "list");
    let one = |m: &Value| {
        let efforts = m["supported_reasoning_levels"].as_array();
        let efforts = efforts.into_iter().flatten();
        let efforts = efforts.filter_map(|l| l["effort"].as_str().map(str::to_owned));
        Some((m["slug"].as_str()?.to_string(), efforts.collect()))
    };
    let all: Listed = shown.filter_map(one).collect();
    (!all.is_empty()).then_some(all)
}

fn fetched_at(cache: &Value) -> Option<f64> {
    cache["fetched_at"]
        .as_str()
        .and_then(crate::limits::unix_time)
}

fn codex_cache_fits_plan(cache: &Value, usage: Option<&Usage>) -> bool {
    let changed = usage
        .filter(|u| u.plan.is_some())
        .and_then(|u| u.plan_changed_at);
    changed
        .is_none_or(|changed| fetched_at(cache).is_some_and(|at| at > (changed / 1000.0).floor()))
}

fn codex_cache_is_current(cache: &Value, usage: Option<&Usage>, now: f64) -> bool {
    if usage.is_none_or(|u| u.plan.is_none()) {
        return true;
    }
    codex_cache_fits_plan(cache, usage)
        && fetched_at(cache).is_some_and(|at| (0.0..MODEL_TTL).contains(&(now - at)))
}

/// What the plan alone says about a start; nothing if the catalog does not know plan or model.
fn check_by_plan(
    catalog: &Catalog,
    plan: &str,
    model: &str,
    effort: &str,
) -> Option<Result<(), String>> {
    let mut codex = catalog.models.iter().filter(|m| m.provider == "codex");
    let mut plans = codex.clone().flat_map(|m| m.plans.iter().flatten());
    if !plans.any(|p| p == plan) {
        return None;
    }
    let entry = codex.find(|m| m.cli.as_deref() == Some(model))?;
    Some(
        Catalog::for_plan(entry, Some(plan), false).and_then(|efforts| {
            if effort.is_empty() || efforts.iter().any(|e| e == effort) {
                return Ok(());
            }
            Err(format!(
                "{effort:?} is not an effort of {model} in Codex: use {}",
                efforts.join(", ")
            ))
        }),
    )
}

impl Guide {
    pub(super) fn load() -> Guide {
        let shipped = parse(SHIPPED, i64::MAX - 2).expect("the shipped overview is valid");
        let kept: Kept = bus::read_json(&state_file("models.json")).unwrap_or_default();
        let downloaded = kept.text.as_deref();
        let downloaded = downloaded.and_then(|text| newer(&shipped, text, today()).ok().flatten());
        Guide {
            now: downloaded.unwrap_or_else(|| shipped.clone()),
            shipped,
            asked: kept.checked.unwrap_or(0.0),
            kept,
            loading: false,
            antigravity: None,
            antigravity_asked: 0.0,
            antigravity_read_at: 0.0,
            antigravity_loading: false,
        }
    }

    pub(super) fn models(&self) -> &[crate::guide::Model] {
        &self.now.models
    }

    pub(super) fn catalog(&self) -> &Catalog {
        &self.now
    }

    fn took(&mut self, answer: Result<String, String>) {
        self.loading = false;
        self.asked = bus::now();
        let taken = answer.and_then(|text| {
            let state = newer(&self.now, &text, today());
            let state = state.map_err(|e| format!("The new state was refused: {e}"))?;
            Ok(state.map(|state| (state, text)))
        });
        match taken {
            Ok(state) => {
                self.kept.error = None;
                self.kept.checked = Some(self.asked);
                if let Some((state, text)) = state {
                    self.now = state;
                    self.kept.text = Some(text);
                }
            }
            Err(e) => self.kept.error = Some(e),
        }
        let _ = bus::write_json(&state_file("models.json"), &self.kept);
    }

    /// Adds what became of a model to a refusal of it.
    pub(super) fn explain(&self, provider: &str, model: &str, error: String) -> String {
        match self.now.gone(provider, model) {
            Some(gone) => format!("{error} {gone}"),
            None => error,
        }
    }

    /// Why a Claude model cannot be started: Claude Code only says so once it runs.
    pub(super) fn refuses(&self, model: &str) -> Option<String> {
        let gone = self.shipped.gone("claude", model)?;
        Some(format!("{gone} Nothing was started."))
    }
}

impl Core {
    /// Looks for a newer state of the overview and asks Antigravity for its models, when it is time.
    pub(super) fn watch_guide(&mut self, now: f64) {
        let wait = if self.guide.kept.error.is_some() {
            AGAIN
        } else {
            EVERY
        };
        if (now - self.guide.asked).abs() >= wait {
            self.fetch_guide();
        }
        if (now - self.guide.antigravity_asked).abs() >= self.antigravity_wait() {
            self.fetch_antigravity(now);
        }
    }

    fn antigravity_wait(&self) -> f64 {
        match self.guide.antigravity {
            Some(_) => EVERY,
            None => AGAIN,
        }
    }

    /// Asks Antigravity more often while someone looks at the overview.
    pub(super) fn look_at_guide(&mut self) {
        let now = bus::now();
        if (now - self.guide.antigravity_asked).abs() >= MODEL_TTL {
            self.fetch_antigravity(now);
        }
    }

    fn fetch_antigravity(&mut self, now: f64) {
        if self.guide.antigravity_loading
            || url().is_none()
            || !self.visible_accounts().any(|a| a.kind == "antigravity")
            || antigravity::exe().is_none()
        {
            return;
        }
        self.guide.antigravity_asked = now;
        self.guide.antigravity_loading = true;
        let tx = self.tx.clone();
        self.runtime.spawn_blocking(move || {
            let list = antigravity::listed();
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.guide.antigravity_loading = false;
                if let Ok(list) = list {
                    core.take_antigravity_models(now, &list);
                }
            })));
        });
    }

    pub(super) fn take_antigravity_models(&mut self, asked: f64, text: &str) {
        let list = antigravity::models(text);
        if asked >= self.guide.antigravity_read_at && !list.is_empty() {
            self.guide.antigravity_read_at = asked;
            self.guide.antigravity_asked = self.guide.antigravity_asked.max(asked);
            self.guide.antigravity = Some(list);
        }
    }

    pub(super) fn refresh_guide(&mut self) {
        self.fetch_guide();
        self.fetch_antigravity(bus::now());
        let accounts: Vec<_> = self
            .visible_accounts()
            .filter(|a| a.kind == "codex")
            .map(|a| a.id.clone())
            .collect();
        for id in accounts {
            self.refresh_usage(&id);
        }
    }

    fn codex_usage(&self, account: &crate::accounts::Account) -> Option<&Usage> {
        self.usage
            .by_account
            .get(&account.id)
            .filter(|u| u.owner == account.owner)
    }

    fn codex_cache(&self, account: &crate::accounts::Account) -> Option<Value> {
        bus::read_json(&account.config_dir.join("models_cache.json"))
    }

    /// The account's list. An older one does not hide what the plan has besides it, and one from
    /// before a plan change does not count.
    fn codex_listed(&self, account: &crate::accounts::Account) -> Option<Listed> {
        let cache = self.codex_cache(account)?;
        let usage = self.codex_usage(account);
        if !codex_cache_fits_plan(&cache, usage) {
            return None;
        }
        let mut list = codex_models(&cache)?;
        if !codex_cache_is_current(&cache, usage, bus::now()) {
            let plan = usage.and_then(|u| u.plan.as_deref());
            let codex = self.guide.now.models.iter();
            for model in codex.filter(|m| m.provider == "codex") {
                let Some(cli) = model.cli.as_ref() else {
                    continue;
                };
                if list.iter().any(|(slug, _)| slug == cli) {
                    continue;
                }
                if let Ok(efforts) = Catalog::for_plan(model, plan, false) {
                    list.push((cli.clone(), efforts.to_vec()));
                }
            }
        }
        Some(list)
    }

    pub(super) fn check_codex_model(
        &self,
        account: &crate::accounts::Account,
        model: &str,
        effort: &str,
    ) -> Result<(), String> {
        let config =
            crate::codex_config::read(&account.config_dir.join("config.toml")).unwrap_or_default();
        if !codex::uses_openai(&config) {
            return codex::check_model(&config, None, model, effort);
        }
        let cache = self.codex_cache(account).unwrap_or_default();
        let known = cache["models"]
            .as_array()
            .map(Vec::as_slice)
            .filter(|models| !models.is_empty());
        let usage = self.codex_usage(account);
        let wanted = match model {
            "" if effort.is_empty() => "",
            "" => config["model"].as_str().unwrap_or(""),
            model => model,
        };
        let listed = codex_cache_fits_plan(&cache, usage)
            && known.is_some_and(|all| all.iter().any(|m| m["slug"] == wanted));
        let current = known.is_some() && codex_cache_is_current(&cache, usage, bus::now());
        if !current && !listed {
            let plan = usage.and_then(|u| u.plan.as_deref());
            let said =
                plan.and_then(|plan| check_by_plan(&self.guide.shipped, plan, wanted, effort));
            if let Some(said) = said {
                return said;
            }
        }
        codex::check_model(&config, known, model, effort)
    }

    pub(super) fn fetch_guide(&mut self) {
        let Some(url) = url().filter(|_| !self.guide.loading) else {
            return;
        };
        self.guide.loading = true;
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let answer = download(url).await;
            let _ = tx.send(Msg::Run(Box::new(move |core| core.guide.took(answer))));
        });
    }

    fn accounts_for_guide(&self) -> Vec<Here> {
        let now = bus::now();
        let codex = crate::codex::codex_exe().is_some();
        let agy = antigravity::exe().is_some();
        let one = |a: &crate::accounts::Account| Here {
            name: self.settings.name_of(&a.id),
            kind: a.kind,
            plan: match a.kind {
                "claude" => crate::accounts::plan(&a.config_dir),
                "codex" => self.codex_usage(a).and_then(|u| u.plan.clone()),
                _ => None,
            },
            models: match a.kind {
                "codex" => self.codex_listed(a),
                "antigravity" => self.guide.antigravity.clone(),
                _ => None,
            },
            room: self.has_room(a, now),
            installed: match a.kind {
                "codex" => codex,
                "antigravity" => agy,
                _ => true,
            },
        };
        self.visible_accounts().map(one).collect()
    }

    pub(super) fn guide_view(&self) -> Value {
        let here = self.accounts_for_guide();
        let mut view = self
            .guide
            .now
            .view(&self.settings.own_models, &here, today());
        view["checked"] = json!(self.guide.kept.checked);
        view["error"] = json!(self.guide.kept.error);
        let reading_plan = self.visible_accounts().any(|a| {
            a.kind == "codex" && self.usage.by_account.get(&a.id).is_some_and(|u| u.loading)
        });
        view["loading"] =
            json!(self.guide.loading || self.guide.antigravity_loading || reading_plan);
        view
    }

    /// Names no main account, as an agent would then ask for it by that name.
    pub(super) fn accounts_for_agents(&self) -> Vec<Here> {
        let mut here = self.accounts_for_guide();
        let main = &self.settings.main_account;
        if self.is_kept_free(main) {
            let name = self.settings.name_of(main);
            here.retain(|a| a.kind != "claude" || a.name != name);
        }
        here
    }

    pub(super) fn guide_brief(&self) -> String {
        let here = self.accounts_for_agents();
        self.guide
            .now
            .brief(&self.settings.own_models, &here, today())
    }

    pub(super) fn guide_tell(&self, about: &str) -> Result<String, String> {
        let here = self.accounts_for_agents();
        self.guide
            .now
            .tell(about, &self.settings.own_models, &here, today())
    }

    /// Changes what the user chose for a task, adds a task of theirs or takes it back.
    pub(super) fn set_own_model(&mut self, p: &Value) -> Result<Value, String> {
        let word = |key: &str| p[key].as_str().unwrap_or("").trim().to_string();
        let task = word("task");
        if p["remove"] == true {
            self.settings.own_models.remove(&task);
            self.save_settings();
            return Ok(Value::Null);
        }
        let all = &self.settings.own_models;
        let shipped = self.guide.now.tasks.iter().any(|t| t.id == task);
        let before = all.get(&task).and_then(|o| o.name.clone());
        let own = Own {
            name: match (shipped, word("name")) {
                (true, _) => None,
                (false, name) if name.is_empty() => before,
                (false, name) => Some(name),
            },
            model: word("model"),
            effort: word("effort"),
            note: word("note"),
        };
        if !shipped && own.name.as_ref().is_none_or(|n| !plain(n, 40)) {
            return Err("The task needs a name of at most 40 characters.".into());
        }
        if !plain(&own.note, 200) {
            return Err("The note can have at most 200 characters on one line.".into());
        }
        let pick = Pick {
            model: own.model.clone(),
            effort: own.effort.clone(),
        };
        if !self.guide.now.fits(&pick) {
            return Err("The overview has no such model with this effort.".into());
        }
        let id = match task.is_empty() {
            false => task,
            true => (1..)
                .map(|n| format!("own-{n}"))
                .find(|id| !all.contains_key(id))
                .unwrap_or_default(),
        };
        if !all.contains_key(&id) && all.len() >= MOST_OWN {
            return Err("There are too many changes of your own.".into());
        }
        self.settings.own_models.insert(id.clone(), own);
        self.save_settings();
        Ok(json!({"task": id}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dated(date: &str) -> String {
        let mut v: Value = serde_json::from_str(SHIPPED).unwrap();
        v["updated"] = json!(date);
        v.to_string()
    }

    #[test]
    fn only_a_state_that_is_valid_and_not_older_replaces_the_known_one() {
        let known = parse(&dated("2026-12-23"), i64::MAX - 2).unwrap();
        let later = day("2027-06-01").unwrap();
        let updated = |text: &str| newer(&known, text, later).map(|c| c.map(|c| c.updated));
        assert_eq!(updated(&dated("2027-01-05")), Ok(Some("2027-01-05".into())));
        assert_eq!(updated(&dated("2026-12-23")), Ok(Some("2026-12-23".into())));
        assert_eq!(updated(&dated("2026-12-01")), Ok(None));
        assert!(updated(&dated("2028-01-01")).is_err());
        assert!(updated("404: Not Found").is_err());
    }

    #[test]
    fn the_plan_refuses_only_what_the_catalog_knows() {
        let shipped = parse(SHIPPED, i64::MAX - 2).unwrap();
        let check =
            |plan, model, effort| check_by_plan(&shipped, plan, model, effort).map(|r| r.is_ok());
        assert_eq!(check("go", "gpt-6.3-astra", ""), Some(false));
        assert_eq!(check("plus", "gpt-6.3-astra", "max"), Some(true));
        assert_eq!(check("plus", "gpt-6.3-astra", "ultra"), Some(false));
        assert_eq!(check("a-new-plan", "gpt-6.3-astra", ""), None);
        assert_eq!(check("plus", "gpt-9", ""), None);
    }

    #[test]
    fn a_fresh_codex_list_takes_precedence_after_the_subscription_changed() {
        let mut usage = Usage::default();
        let now = crate::limits::unix_time("2026-12-29T12:00:00Z").unwrap();
        let cache = |age| json!({"fetched_at": crate::codex::iso(now as i64 - age)});
        usage.set_plan(Some("go".into()), (now - 90.0) * 1000.0, None);
        usage.set_plan(Some("plus".into()), (now - 60.0) * 1000.0, None);
        usage.set_plan(Some("plus".into()), (now - 10.0) * 1000.0, None);
        assert!(!codex_cache_is_current(&cache(61), Some(&usage), now));
        assert!(codex_cache_is_current(&cache(59), Some(&usage), now));
        assert!(!codex_cache_is_current(&cache(301), Some(&usage), now));
        assert!(codex_cache_fits_plan(&cache(59), Some(&usage)));
        assert!(!codex_cache_fits_plan(&cache(61), Some(&usage)));
        usage.set_plan(Some("go".into()), now * 1000.0, None);
        assert!(!codex_cache_is_current(&cache(59), Some(&usage), now));
    }
}
