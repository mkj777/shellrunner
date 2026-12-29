//! The state of the model overview that counts here: the shipped or the last downloaded one, the
//! user's own changes and what the accounts can run.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{state_file, Core, Msg};
use crate::bus;
use crate::guide::{day, parse, plain, Catalog, Here, Own, Pick, LARGEST, SHIPPED};
use crate::held::antigravity;

const URL: &str = "https://raw.githubusercontent.com/mkj777/shellrunner/main/models/catalog.json";
/// Seconds between two downloads, and after one that failed.
const EVERY: f64 = 12.0 * 3600.0;
const AGAIN: f64 = 3600.0;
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
fn codex_models(home: &Path) -> Option<Listed> {
    let cache: Value = bus::read_json(&home.join("models_cache.json"))?;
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
        }
    }

    pub(super) fn models(&self) -> &[crate::guide::Model] {
        &self.now.models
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
        let signed_in = self.visible_accounts().any(|a| a.kind == "antigravity");
        let wait = if self.guide.antigravity.is_some() {
            EVERY
        } else {
            AGAIN
        };
        if !signed_in || url().is_none() || (now - self.guide.antigravity_asked).abs() < wait {
            return;
        }
        self.guide.antigravity_asked = now;
        let tx = self.tx.clone();
        self.runtime.spawn_blocking(move || {
            let list = antigravity::listed().map(|text| antigravity::models(&text));
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                if let Some(list) = list.ok().filter(|l| !l.is_empty()) {
                    core.guide.antigravity = Some(list);
                }
            })));
        });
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
                _ => self
                    .usage
                    .by_account
                    .get(&a.id)
                    .and_then(|u| u.plan.clone()),
            },
            models: match a.kind {
                "codex" => codex_models(&a.config_dir),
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
        view["loading"] = json!(self.guide.loading);
        view
    }

    pub(super) fn guide_brief(&self) -> String {
        let here = self.accounts_for_guide();
        self.guide
            .now
            .brief(&self.settings.own_models, &here, today())
    }

    pub(super) fn guide_tell(&self, about: &str) -> Result<String, String> {
        let here = self.accounts_for_guide();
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
}
