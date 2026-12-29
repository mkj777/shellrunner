//! How large the context of each agent is, and which share of its account's limits each terminal
//! used. Both come from the session files the CLIs write. Each file is read once and then only on
//! from where the last look ended, on a thread of its own, a piece at a time.
//!
//! The CLIs do not say how much of a limit a session takes. The turns of all sessions of an
//! account are therefore weighed by the list prices of their models, and a terminal gets its part
//! of what the account says is used. What was used elsewhere is spread over the sessions here.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use memchr::memmem::Finder;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{state_file, Core, Msg};
use crate::bus;
use crate::guide::Model;
use crate::limits::{unix_time, Usage};

/// Ticks between two looks at the sessions of the terminals.
pub(super) const EVERY: u64 = 30;
/// Every how many looks all sessions of the computer are looked at.
const ALL_EVERY: u64 = 20;
/// How many bytes one look reads at most.
const PIECE: u64 = 64 * 1024 * 1024;
const SAVE_EVERY: f64 = 300.0;
/// What was used is added up in steps of this many seconds.
const SLOT: f64 = 300.0;
const FIVE_HOURS: f64 = 5.0 * 3600.0;
const WEEK: f64 = 7.0 * 86_400.0;
const KEPT: f64 = WEEK + 86_400.0;
/// Seconds after the last turn from which Claude's cache of one hour counts as gone.
const COLD: f64 = 55.0 * 60.0;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    #[default]
    Claude,
    Codex,
    Antigravity,
}

impl Kind {
    fn of(name: &str) -> Option<Kind> {
        match name {
            "claude" => Some(Kind::Claude),
            "codex" => Some(Kind::Codex),
            "antigravity" => Some(Kind::Antigravity),
            _ => None,
        }
    }
}

/// What a model costs per million tokens.
#[derive(Clone, Debug)]
struct Price {
    kind: Kind,
    cli: String,
    input: f64,
    output: f64,
}

/// The cheapest first.
struct Prices(Vec<Price>);

impl Prices {
    fn of(models: &[Model]) -> Prices {
        let price = |m: &Model| {
            let [input, output] = m.price?;
            Some(Price {
                kind: Kind::of(&m.provider)?,
                cli: m.cli.clone()?,
                input,
                output,
            })
        };
        let mut all: Vec<Price> = models.iter().filter_map(price).collect();
        all.sort_by(|a, b| a.input.total_cmp(&b.input));
        Prices(all)
    }

    /// The price of a model by the name a session gives it. An unknown one counts like the one
    /// in the middle of its provider's.
    fn find(&self, kind: Kind, model: &str) -> (f64, f64) {
        let of_kind = || self.0.iter().filter(|p| p.kind == kind);
        of_kind()
            .filter(|p| model.contains(&p.cli))
            .max_by_key(|p| p.cli.len())
            .or_else(|| of_kind().nth(of_kind().count() / 2))
            .map_or((0.0, 0.0), |p| (p.input, p.output))
    }
}

/// The tokens of one turn by what they cost.
#[derive(Default)]
struct Tokens {
    fresh: u64,
    cached: u64,
    /// Written to the cache for 5 minutes and for an hour.
    written: [u64; 2],
    output: u64,
}

impl Tokens {
    fn context(&self) -> u64 {
        self.fresh + self.cached + self.written[0] + self.written[1]
    }

    fn cost(&self, (input, output): (f64, f64)) -> f64 {
        let weighed = self.fresh as f64
            + 0.1 * self.cached as f64
            + 1.25 * self.written[0] as f64
            + 2.0 * self.written[1] as f64;
        (weighed * input + self.output as f64 * output) / 1e6
    }
}

/// The turn counted last; its lines repeat its usage.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Turn {
    id: String,
    owner: String,
    slot: u32,
    cost: f64,
}

/// What is known of one session file.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct Session {
    kind: Kind,
    id: String,
    /// The session whose subagent wrote it.
    parent: Option<String>,
    read: u64,
    /// Whose limits its turns use now.
    owner: String,
    model: String,
    context: u64,
    at: f64,
    last: Option<Turn>,
    /// What was used, by owner and slot.
    used: BTreeMap<String, BTreeMap<u32, f64>>,
}

static MARKS: LazyLock<[Finder<'static>; 7]> = LazyLock::new(|| {
    [
        "\"usage\":{",
        "\"session-owner\"",
        "\"compact_boundary\"",
        "\"token_count\"",
        "\"turn_context\"",
        "\"session_meta\"",
        "\"cache_read_tokens\":",
    ]
    .map(Finder::new)
});

fn count(v: &Value) -> u64 {
    v.as_u64().unwrap_or(0)
}

impl Session {
    /// A session file as its place names it.
    fn at(kind: Kind, path: &Path, owner: &str) -> Session {
        let name = |p: Option<&Path>| {
            let name = p.and_then(Path::file_stem).unwrap_or_default();
            name.to_string_lossy().into_owned()
        };
        let mut session = Session {
            kind,
            id: name(Some(path)),
            owner: owner.into(),
            ..Session::default()
        };
        if kind == Kind::Antigravity {
            session.id = name(path.ancestors().nth(3));
        }
        let mut above = path.ancestors().skip(1);
        if kind == Kind::Claude && above.any(|p| p.file_name().is_some_and(|n| n == "subagents")) {
            session.parent = Some(name(above.next()));
        }
        session
    }

    /// Reads on, at most `left` bytes and the rest of a line. Says whether something came.
    fn read_on(
        &mut self,
        path: &Path,
        len: u64,
        left: &mut u64,
        prices: &Prices,
        now: f64,
    ) -> bool {
        if len < self.read {
            *self = Session::at(self.kind, path, &self.owner);
        }
        if len == self.read || *left == 0 {
            return false;
        }
        let Ok(mut file) = std::fs::File::open(path) else {
            return false;
        };
        if file.seek(SeekFrom::Start(self.read)).is_err() {
            return false;
        }
        let from = self.read;
        let mut lines = std::io::BufReader::with_capacity(256 * 1024, file);
        let mut line = Vec::new();
        while *left > 0 && lines.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            *left = left.saturating_sub(line.len() as u64);
            if line.last() != Some(&b'\n') {
                break;
            }
            self.read += line.len() as u64;
            if MARKS.iter().any(|m| m.find(&line).is_some()) {
                if let Ok(entry) = serde_json::from_slice(&line) {
                    self.entry(&entry, prices, now);
                }
            }
            line.clear();
        }
        self.read > from
    }

    fn entry(&mut self, e: &Value, prices: &Prices, now: f64) {
        match self.kind {
            Kind::Claude => self.claude(e, prices, now),
            Kind::Codex => self.codex(e, prices, now),
            Kind::Antigravity => self.antigravity(e, prices, now),
        }
    }

    fn claude(&mut self, e: &Value, prices: &Prices, now: f64) {
        match e["type"].as_str() {
            Some("session-owner") => {
                let id = |key: &str| e[key].as_str().unwrap_or("");
                let owner =
                    crate::accounts::owner("claude", id("accountUuid"), id("organizationUuid"));
                if let Some(owner) = owner {
                    self.owner = owner;
                }
            }
            Some("system") if e["subtype"] == "compact_boundary" => {
                if let Some(after) = e["compactMetadata"]["postTokens"].as_u64() {
                    self.context = after;
                }
            }
            Some("assistant") => {
                let (message, usage) = (&e["message"], &e["message"]["usage"]);
                let written = &usage["cache_creation"];
                let long = count(&written["ephemeral_1h_input_tokens"]);
                let tokens = Tokens {
                    fresh: count(&usage["input_tokens"]),
                    cached: count(&usage["cache_read_input_tokens"]),
                    written: [
                        count(&usage["cache_creation_input_tokens"]).saturating_sub(long),
                        long,
                    ],
                    output: count(&usage["output_tokens"]),
                };
                let model = message["model"].as_str().unwrap_or("");
                let id = message["id"].as_str().unwrap_or("");
                let beside = e["isSidechain"] == true && self.parent.is_none();
                if tokens.context() > 0 {
                    self.model = model.into();
                    self.turn(id, &e["timestamp"], &tokens, !beside, prices, now);
                }
            }
            _ => {}
        }
    }

    fn codex(&mut self, e: &Value, prices: &Prices, now: f64) {
        let p = &e["payload"];
        match (e["type"].as_str(), p["type"].as_str()) {
            (Some("session_meta"), _) => {
                if let Some(id) = p["id"].as_str() {
                    self.id = id.into();
                }
                let spawned = &p["source"]["subagent"]["thread_spawn"]["parent_thread_id"];
                let parent = p["parent_thread_id"].as_str().or_else(|| spawned.as_str());
                self.parent = parent.map(str::to_owned);
            }
            (Some("turn_context"), _) => {
                self.model = p["model"].as_str().unwrap_or("").into();
            }
            (_, Some("token_count")) => {
                let (last, total) = (
                    &p["info"]["last_token_usage"],
                    &p["info"]["total_token_usage"]["total_tokens"],
                );
                let (input, cached) = (
                    count(&last["input_tokens"]),
                    count(&last["cached_input_tokens"]),
                );
                let tokens = Tokens {
                    fresh: input.saturating_sub(cached),
                    cached,
                    output: count(&last["output_tokens"]),
                    ..Tokens::default()
                };
                if input > 0 {
                    // The same total again is only news about the limits.
                    self.turn(
                        &total.to_string(),
                        &e["timestamp"],
                        &tokens,
                        true,
                        prices,
                        now,
                    );
                }
            }
            _ => {}
        }
    }

    fn antigravity(&mut self, e: &Value, prices: &Prices, now: f64) {
        let tokens = Tokens {
            fresh: count(&e["input_tokens"]),
            cached: count(&e["cache_read_tokens"]),
            output: count(&e["output_tokens"]),
            ..Tokens::default()
        };
        if tokens.context() > 0 {
            self.model = e["model"].as_str().unwrap_or("").into();
            let id = e["step_index"].to_string();
            self.turn(&id, &e["created_at"], &tokens, true, prices, now);
        }
    }

    fn turn(
        &mut self,
        id: &str,
        at: &Value,
        tokens: &Tokens,
        main: bool,
        prices: &Prices,
        now: f64,
    ) {
        let Some(at) = at.as_str().and_then(unix_time) else {
            return;
        };
        if main {
            self.context = tokens.context();
            self.at = at;
        }
        if let Some(last) = self.last.take_if(|last| last.id == id) {
            let slots = self.used.get_mut(&last.owner);
            if let Some(cost) = slots.and_then(|s| s.get_mut(&last.slot)) {
                *cost -= last.cost;
            }
        }
        if now - at > KEPT {
            return;
        }
        let turn = Turn {
            id: id.into(),
            owner: self.owner.clone(),
            slot: (at / SLOT) as u32,
            cost: tokens.cost(prices.find(self.kind, &self.model)),
        };
        let slots = self.used.entry(turn.owner.clone()).or_default();
        *slots.entry(turn.slot).or_default() += turn.cost;
        self.last = Some(turn);
    }

    fn used_since(&self, owner: &str, since: f64) -> f64 {
        let slots = self.used.get(owner).into_iter();
        slots
            .flat_map(|s| s.range((since / SLOT) as u32..))
            .map(|(_, cost)| cost)
            .sum()
    }
}

/// Where the sessions of an account are. Claude's name their account themselves.
struct Root {
    kind: Kind,
    dir: PathBuf,
    owner: String,
}

/// An account and when its running windows began.
struct Windows {
    account: String,
    owner: String,
    five_hour: Option<f64>,
    seven_day: Option<f64>,
}

/// What a look needs to know.
struct Ask {
    now: f64,
    file: PathBuf,
    /// Look at all sessions, not only at those of the terminals.
    all: bool,
    tabs: HashSet<String>,
    /// Terminal, kind and session file of each agent.
    agents: Vec<(String, Kind, PathBuf)>,
    roots: Vec<Root>,
    windows: Vec<Windows>,
    prices: Prices,
}

/// The part of an account's used limits that belongs to a session of a terminal, from 0 to 1.
#[derive(Clone, Debug, PartialEq)]
struct Share {
    session: String,
    account: String,
    five_hour: Option<f64>,
    seven_day: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Context {
    tokens: u64,
    at: f64,
    /// Whether the provider keeps the cache for an hour.
    hour: bool,
}

impl Context {
    fn cold(&self, now: f64) -> bool {
        self.hour && now - self.at > COLD
    }
}

struct Seen {
    contexts: HashMap<String, Context>,
    /// Missing while not all sessions are read or when only the terminals were looked at.
    shares: Option<HashMap<String, Vec<Share>>>,
}

/// All sessions of the last days by file, and those each terminal had.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Book {
    sessions: BTreeMap<PathBuf, Session>,
    tabs: BTreeMap<String, Vec<String>>,
    #[serde(skip)]
    caught_up: bool,
    #[serde(skip)]
    saved: f64,
    #[serde(skip)]
    changed: bool,
}

/// The files with sessions below a folder, each with when it was last written.
fn files(kind: Kind, dir: &Path) -> Vec<(PathBuf, f64)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let mut path = e.path();
            let mut data = e.metadata();
            if data.as_ref().is_ok_and(|m| m.is_dir()) {
                if kind != Kind::Antigravity {
                    stack.push(path);
                    continue;
                }
                path = path.join(".system_generated/logs/transcript.jsonl");
                data = std::fs::metadata(&path);
            }
            let named = path.extension().is_some_and(|x| x == "jsonl");
            if let (true, Ok(data)) = (named, data) {
                out.push((path, modified(&data)));
            }
        }
    }
    out
}

fn modified(data: &std::fs::Metadata) -> f64 {
    let at = data.modified().ok();
    at.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0.0, |d| d.as_secs_f64())
}

impl Book {
    fn look(&mut self, ask: &Ask, mut left: u64) -> Seen {
        let mut own: Vec<(&String, PathBuf)> = Vec::new();
        for (tab, kind, path) in &ask.agents {
            // The accounts of Claude share one folder under several names.
            let Ok(path) = std::fs::canonicalize(path) else {
                continue;
            };
            let root = ask.roots.iter().find(|r| path.starts_with(&r.dir));
            let owner = root.map_or("", |r| &r.owner);
            let session = self.sessions.entry(path.clone());
            session.or_insert_with(|| Session::at(*kind, &path, owner));
            own.push((tab, path));
        }
        if ask.all {
            self.find(ask, &own);
        }
        self.read(ask, &own, &mut left);
        for (tab, path) in &own {
            let id = &self.sessions[path].id;
            let had = self.tabs.entry(tab.to_string()).or_default();
            if !had.contains(id) {
                had.push(id.clone());
                self.changed = true;
            }
        }
        if ask.all && left > 0 {
            self.caught_up = true;
        }
        let context = |(tab, path): &(&String, PathBuf)| {
            let s = &self.sessions[path];
            let context = Context {
                tokens: s.context,
                at: s.at,
                hour: s.kind == Kind::Claude,
            };
            (s.context > 0).then(|| (tab.to_string(), context))
        };
        Seen {
            contexts: own.iter().filter_map(context).collect(),
            shares: (ask.all && self.caught_up).then(|| self.shares(&ask.windows)),
        }
    }

    /// Adds sessions that are new and forgets what is too old to count.
    fn find(&mut self, ask: &Ask, own: &[(&String, PathBuf)]) {
        let recent = |at: f64| ask.now - at < KEPT;
        for root in &ask.roots {
            for (path, at) in files(root.kind, &root.dir) {
                if recent(at) && !self.sessions.contains_key(&path) {
                    let session = Session::at(root.kind, &path, &root.owner);
                    self.sessions.insert(path, session);
                }
            }
        }
        let oldest = ((ask.now - KEPT) / SLOT) as u32;
        self.sessions.retain(|path, s| {
            for slots in s.used.values_mut() {
                slots.retain(|slot, _| *slot >= oldest);
            }
            s.used.retain(|_, slots| !slots.is_empty());
            own.iter().any(|(_, p)| p == path)
                || std::fs::metadata(path).is_ok_and(|m| recent(modified(&m)))
        });
        self.tabs.retain(|tab, _| ask.tabs.contains(tab));
    }

    /// Reads what is new, first for the terminals. A session comes before its subagents, as only
    /// its file says whose limits they use.
    fn read(&mut self, ask: &Ask, own: &[(&String, PathBuf)], left: &mut u64) {
        let ids: HashSet<String> = own
            .iter()
            .map(|(_, path)| self.sessions[path].id.clone())
            .collect();
        let of_tab = |path: &PathBuf, s: &Session| {
            own.iter().any(|(_, p)| p == path)
                || s.parent.as_ref().is_some_and(|id| ids.contains(id))
        };
        let mut order: Vec<(bool, bool, PathBuf)> = self
            .sessions
            .iter()
            .map(|(path, s)| (!of_tab(path, s), s.parent.is_some(), path.clone()))
            .filter(|(other, ..)| ask.all || !other)
            .collect();
        order.sort();
        let mut owners: HashMap<String, String> = HashMap::new();
        for s in self.sessions.values().filter(|s| s.parent.is_none()) {
            owners.insert(s.id.clone(), s.owner.clone());
        }
        for (_, _, path) in order {
            let Ok(len) = std::fs::metadata(&path).map(|m| m.len()) else {
                continue;
            };
            let Some(s) = self.sessions.get_mut(&path) else {
                continue;
            };
            // A folder of Codex or Antigravity may have changed its login.
            if s.kind != Kind::Claude {
                if let Some(root) = ask.roots.iter().find(|r| path.starts_with(&r.dir)) {
                    s.owner.clone_from(&root.owner);
                }
            }
            if let Some(owner) = s.parent.as_ref().and_then(|p| owners.get(p)) {
                s.owner = owner.clone();
            }
            self.changed |= s.read_on(&path, len, left, &ask.prices, ask.now);
            if s.parent.is_none() {
                owners.insert(s.id.clone(), s.owner.clone());
            }
            if *left == 0 {
                break;
            }
        }
    }

    fn shares(&self, windows: &[Windows]) -> HashMap<String, Vec<Share>> {
        let mut out: HashMap<String, Vec<Share>> = HashMap::new();
        for w in windows {
            let used = |since: Option<f64>, id: Option<&String>| {
                let mine =
                    |s: &&Session| id.is_none_or(|id| s.id == *id || s.parent.as_ref() == Some(id));
                let of = self.sessions.values().filter(mine);
                since.map(|since| of.map(|s| s.used_since(&w.owner, since)).sum::<f64>())
            };
            let all = [w.five_hour, w.seven_day].map(|since| (since, used(since, None)));
            for (tab, ids) in &self.tabs {
                for id in ids {
                    let [five_hour, seven_day] = all.map(|(since, all)| {
                        let share = used(since, Some(id))? / all.filter(|all| *all > 0.0)?;
                        Some((share * 10_000.0).round() / 10_000.0)
                    });
                    if five_hour.unwrap_or(0.0) > 0.0 || seven_day.unwrap_or(0.0) > 0.0 {
                        out.entry(tab.clone()).or_default().push(Share {
                            session: id.clone(),
                            account: w.account.clone(),
                            five_hour,
                            seven_day,
                        });
                    }
                }
            }
        }
        out
    }

    fn load(file: &Path) -> Book {
        bus::read_json(file).unwrap_or_default()
    }

    fn save(&mut self, file: &Path, now: f64) {
        if self.changed && self.caught_up && now - self.saved >= SAVE_EVERY {
            self.changed = false;
            self.saved = now;
            let _ = bus::write_json(file, self);
        }
    }
}

/// What the host knows of contexts and shares.
#[derive(Default)]
pub(super) struct Contexts {
    book: Option<Box<Book>>,
    looking: bool,
    looks: u64,
    seen: HashMap<String, Context>,
    shares: HashMap<String, Vec<Share>>,
}

impl Contexts {
    pub(super) fn of(&self, tab: &str, now: f64) -> Value {
        let context = self.seen.get(tab);
        json!(context.map(|c| json!({"tokens": c.tokens, "at": c.at, "cold": c.cold(now)})))
    }

    /// How many percent of the limits of each account these terminals used together.
    pub(super) fn spent(&self, tabs: &[String], usage: &HashMap<String, Usage>) -> Value {
        let mut by_account: BTreeMap<&str, [Option<f64>; 2]> = BTreeMap::new();
        // Two terminals may have had the same session.
        let mut counted = HashSet::new();
        for share in tabs.iter().filter_map(|t| self.shares.get(t)).flatten() {
            if !counted.insert((&share.session, &share.account)) {
                continue;
            }
            let Some(usage) = usage.get(&share.account) else {
                continue;
            };
            let sum = by_account.entry(&share.account).or_default();
            let parts = [
                (share.five_hour, &usage.five_hour),
                (share.seven_day, &usage.seven_day),
            ];
            for (sum, (share, window)) in sum.iter_mut().zip(parts) {
                let used = window.as_ref().and_then(|w| w.utilization);
                if let (Some(share), Some(used)) = (share, used) {
                    *sum = Some(sum.unwrap_or(0.0) + share * used);
                }
            }
        }
        let each = by_account.into_iter().map(|(account, [five, week])| {
            json!({"account": account, "fiveHour": five, "sevenDay": week})
        });
        each.collect()
    }
}

impl Core {
    /// Reads on in the sessions while somebody looks at the workspaces.
    pub(super) fn watch_contexts(&mut self) {
        if self.contexts.looking || !self.clients.values().any(|c| c.greeted) {
            return;
        }
        self.contexts.looking = true;
        let all = self.contexts.looks.is_multiple_of(ALL_EVERY);
        self.contexts.looks += 1;
        let ask = self.context_ask(all);
        let book = self.contexts.book.take();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let mut book = book.unwrap_or_else(|| Box::new(Book::load(&ask.file)));
            let seen = book.look(&ask, PIECE);
            book.save(&ask.file, ask.now);
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                core.saw_contexts(book, seen)
            })));
        });
    }

    fn saw_contexts(&mut self, book: Box<Book>, seen: Seen) {
        let known = &mut self.contexts;
        known.looking = false;
        if !book.caught_up {
            known.looks = 0;
        }
        known.book = Some(book);
        if known.seen != seen.contexts {
            known.seen = seen.contexts;
            self.state_dirty = true;
        }
        if let Some(shares) = seen.shares.filter(|s| *s != known.shares) {
            known.shares = shares;
            self.state_dirty = true;
        }
    }

    fn context_ask(&self, all: bool) -> Ask {
        let now = bus::now();
        let agents = self.layout.tabs.iter().filter_map(|(tab, t)| {
            let agent = t.agent.as_ref()?;
            let path = agent.transcript.as_ref()?;
            Some((tab.clone(), Kind::of(&agent.kind)?, path.into()))
        });
        let mut roots: Vec<Root> = Vec::new();
        let mut windows = Vec::new();
        for a in &self.accounts {
            let Some(kind) = Kind::of(a.kind) else {
                continue;
            };
            let (folder, owner) = match kind {
                Kind::Claude => ("projects", a.owner.clone()),
                Kind::Codex => ("sessions", a.owner.clone().or_else(|| Some(a.id.clone()))),
                Kind::Antigravity => ("antigravity-cli/brain", Some(a.id.clone())),
            };
            if let Ok(dir) = std::fs::canonicalize(a.config_dir.join(folder)) {
                if roots.iter().all(|r| r.dir != dir) {
                    let named = kind != Kind::Claude;
                    roots.push(Root {
                        kind,
                        dir,
                        owner: owner.clone().filter(|_| named).unwrap_or_default(),
                    });
                }
            }
            let (Some(owner), Some(usage)) = (owner, self.usage.by_account.get(&a.id)) else {
                continue;
            };
            let began = |window: &Option<crate::limits::Window>, lasts: f64| {
                let reset = window.as_ref()?.resets_at.as_deref().and_then(unix_time)?;
                (reset > now).then_some(reset - lasts)
            };
            windows.push(Windows {
                account: a.id.clone(),
                owner,
                five_hour: began(&usage.five_hour, FIVE_HOURS),
                seven_day: began(&usage.seven_day, WEEK),
            });
        }
        Ask {
            now,
            file: state_file("contexts.json"),
            all,
            tabs: self.layout.tabs.keys().cloned().collect(),
            agents: agents.collect(),
            roots,
            windows,
            prices: Prices::of(self.guide.models()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::Window;
    use std::io::Write;

    /// 2027-01-15T08:00:00Z
    const NOW: f64 = 1_800_000_000.0;

    fn iso(ago: f64) -> String {
        crate::codex::iso((NOW - ago) as i64)
    }

    fn prices() -> Prices {
        let price = |kind, cli: &str, input, output| Price {
            kind,
            cli: cli.into(),
            input,
            output,
        };
        Prices(vec![
            price(Kind::Claude, "haiku", 1.0, 5.0),
            price(Kind::Claude, "opus", 4.0, 20.0),
            price(Kind::Codex, "gpt-6", 2.0, 10.0),
            price(Kind::Codex, "gpt-6.2-sol", 3.0, 12.0),
            price(Kind::Codex, "gpt-6.3-astra", 8.0, 40.0),
            price(Kind::Antigravity, "gemini-4-neon", 3.0, 15.0),
        ])
    }

    /// A turn that reads `cached` tokens from the cache.
    fn turn(id: &str, model: &str, cached: u64, ago: f64) -> Value {
        json!({"type": "assistant", "timestamp": iso(ago), "message": {"id": id, "model": model,
            "usage": {"input_tokens": 0, "cache_read_input_tokens": cached, "output_tokens": 0}}})
    }

    fn owned_by(account: &str) -> Value {
        json!({"type": "session-owner", "accountUuid": account, "organizationUuid": "o"})
    }

    fn owner(account: &str) -> String {
        crate::accounts::owner("claude", account, "o").unwrap()
    }

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Folder {
            let dir = std::env::temp_dir().join(format!("sr-contexts-{}", bus::unique()));
            std::fs::create_dir_all(&dir).unwrap();
            Folder(std::fs::canonicalize(dir).unwrap())
        }

        fn add(&self, name: &str, lines: &[Value]) -> PathBuf {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut file = std::fs::OpenOptions::new();
            let mut file = file.create(true).append(true).open(&path).unwrap();
            for line in lines {
                writeln!(file, "{line}").unwrap();
            }
            let now = std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(NOW);
            file.set_modified(now).unwrap();
            path
        }

        fn ask(&self, agents: &[(&str, &PathBuf)]) -> Ask {
            let agents = agents.iter();
            let agents: Vec<_> = agents
                .map(|(tab, path)| (tab.to_string(), Kind::Claude, path.to_path_buf()))
                .collect();
            Ask {
                now: NOW,
                file: self.0.join("contexts.json"),
                all: true,
                tabs: agents.iter().map(|(tab, ..)| tab.clone()).collect(),
                agents,
                roots: vec![Root {
                    kind: Kind::Claude,
                    dir: self.0.clone(),
                    owner: String::new(),
                }],
                windows: vec![Windows {
                    account: ".claude".into(),
                    owner: owner("a"),
                    five_hour: Some(NOW - 3600.0),
                    seven_day: Some(NOW - 86_400.0),
                }],
                prices: prices(),
            }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn read(kind: Kind, lines: &[Value]) -> Session {
        let mut s = Session::at(kind, Path::new("x/s.jsonl"), "me");
        lines.iter().for_each(|l| s.entry(l, &prices(), NOW));
        s
    }

    fn cost(s: &Session) -> f64 {
        s.used_since("me", 0.0)
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn a_claude_turn_is_weighed_once_by_what_its_tokens_cost() {
        let line = |output: u64| {
            json!({"type": "assistant", "timestamp": iso(60.0), "message": {"id": "m", "model": "claude-opus-5-6",
                "usage": {"input_tokens": 1000, "cache_read_input_tokens": 100_000, "cache_creation_input_tokens": 30_000,
                    "cache_creation": {"ephemeral_1h_input_tokens": 20_000, "ephemeral_5m_input_tokens": 10_000}, "output_tokens": output}}})
        };
        let s = read(Kind::Claude, &[line(1), line(2000)]);
        assert_eq!((s.context, s.at), (131_000, NOW - 60.0));
        let input = 1000.0 + 0.1 * 100_000.0 + 1.25 * 10_000.0 + 2.0 * 20_000.0;
        assert!(near(cost(&s), (input * 4.0 + 2000.0 * 20.0) / 1e6));
    }

    #[test]
    fn a_compacted_or_failed_turn_leaves_the_right_context() {
        let compacted = json!({"type": "system", "subtype": "compact_boundary", "compactMetadata": {"postTokens": 5000}});
        let mut aside = turn("side", "claude-haiku-5-5", 9000, 5.0);
        aside["isSidechain"] = json!(true);
        let failed = turn("e", "<synthetic>", 0, 1.0);
        let s = read(
            Kind::Claude,
            &[
                turn("m", "claude-opus-5-6", 300_000, 9.0),
                compacted,
                aside,
                failed,
            ],
        );
        assert_eq!(s.context, 5000);
    }

    #[test]
    fn codex_and_antigravity_say_it_their_way() {
        let tokens = |total: u64| {
            json!({"type": "event_msg", "timestamp": iso(60.0), "payload": {"type": "token_count", "info": {
                "total_token_usage": {"total_tokens": total},
                "last_token_usage": {"input_tokens": 58_000, "cached_input_tokens": 50_000, "output_tokens": 1000}}}})
        };
        let limits_only =
            json!({"type": "event_msg", "payload": {"type": "token_count", "info": null}});
        let s = read(
            Kind::Codex,
            &[
                json!({"type": "session_meta", "payload": {"id": "c1", "parent_thread_id": "c0"}}),
                json!({"type": "turn_context", "payload": {"model": "gpt-6.3-astra"}}),
                tokens(1),
                tokens(1),
                limits_only,
            ],
        );
        assert_eq!((s.id.as_str(), s.parent.as_deref()), ("c1", Some("c0")));
        assert_eq!(s.context, 58_000);
        assert!(near(cost(&s), (13_000.0 * 8.0 + 1000.0 * 40.0) / 1e6));

        let spawned = json!({"type": "session_meta", "payload": {"id": "c2",
            "source": {"subagent": {"thread_spawn": {"parent_thread_id": "c0"}}}}});
        let s = read(Kind::Codex, &[spawned]);
        assert_eq!(s.parent.as_deref(), Some("c0"));

        let step = json!({"step_index": 4, "type": "PLANNER_RESPONSE", "created_at": iso(60.0), "model": "gemini-4-neon-high",
            "input_tokens": 3000, "cache_read_tokens": 17_000, "output_tokens": 100});
        let s = read(Kind::Antigravity, &[step]);
        assert_eq!(s.context, 20_000);
        assert!(near(cost(&s), (4700.0 * 3.0 + 100.0 * 15.0) / 1e6));
        let path = Path::new("brain/a1/.system_generated/logs/transcript.jsonl");
        assert_eq!(Session::at(Kind::Antigravity, path, "").id, "a1");
    }

    #[test]
    fn a_model_without_a_price_counts_like_the_one_in_the_middle() {
        let p = prices();
        assert_eq!(p.find(Kind::Codex, "gpt-6.3-astra"), (8.0, 40.0));
        assert_eq!(p.find(Kind::Codex, "codex-auto-review"), (3.0, 12.0));
        assert_eq!(p.find(Kind::Claude, "claude-haiku-5-5"), (1.0, 5.0));
        let shipped = crate::guide::parse(crate::guide::SHIPPED, i64::MAX - 2).unwrap();
        let shipped = Prices::of(&shipped.models);
        for kind in [Kind::Claude, Kind::Codex, Kind::Antigravity] {
            assert!(shipped.find(kind, "unheard-of").0 > 0.0, "{kind:?}");
        }
    }

    #[test]
    fn only_new_and_whole_lines_are_read() {
        let folder = Folder::new();
        let path = folder.add("p/s.jsonl", &[turn("1", "opus", 1000, 60.0)]);
        let mut book = Book::default();
        let ask = folder.ask(&[("t", &path)]);
        assert_eq!(book.look(&ask, PIECE).contexts["t"].tokens, 1000);
        let read = book.sessions[&path].read;
        assert_eq!(read, std::fs::metadata(&path).unwrap().len());

        let next = turn("2", "opus", 2000, 50.0).to_string();
        let (half, rest) = next.split_at(40);
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        file.write_all(half.as_bytes()).unwrap();
        assert_eq!(book.look(&ask, PIECE).contexts["t"].tokens, 1000);
        assert_eq!(book.sessions[&path].read, read);
        file.write_all(format!("{rest}\n").as_bytes()).unwrap();

        // What was read stands in the kept state, so a new host goes on from there.
        let kept = serde_json::to_string(&book).unwrap();
        let mut book: Book = serde_json::from_str(&kept).unwrap();
        assert_eq!(book.look(&ask, PIECE).contexts["t"].tokens, 2000);
        assert!(near(
            book.sessions[&path].used_since("", 0.0),
            0.1 * 3000.0 * 4.0 / 1e6
        ));

        std::fs::write(&path, format!("{}\n", turn("3", "opus", 7, 40.0))).unwrap();
        assert_eq!(book.look(&ask, PIECE).contexts["t"].tokens, 7);
    }

    #[test]
    fn a_look_reads_a_piece_and_the_terminals_come_first() {
        let folder = Folder::new();
        folder.add("p/a.jsonl", &[owned_by("a"), turn("1", "opus", 1000, 60.0)]);
        let own = folder.add("p/b.jsonl", &[owned_by("a"), turn("2", "opus", 1000, 60.0)]);
        let ask = folder.ask(&[("t", &own)]);
        let mut book = Book::default();
        let len = std::fs::metadata(&own).unwrap().len();
        let first = book.look(&ask, len);
        assert!(first.contexts.contains_key("t") && first.shares.is_none());
        let then = book.look(&ask, PIECE).shares.unwrap();
        assert_eq!(then["t"][0].five_hour, Some(0.5));
    }

    #[test]
    fn a_terminal_gets_its_part_of_what_the_account_used() {
        let folder = Folder::new();
        let old = 2.0 * 3600.0;
        let own = folder.add(
            "p/own.jsonl",
            &[
                owned_by("a"),
                turn("1", "opus", 1000, 60.0),
                turn("2", "opus", 4000, old),
            ],
        );
        folder.add(
            "p/own/subagents/agent-1.jsonl",
            &[turn("3", "opus", 1000, 60.0)],
        );
        folder.add(
            "p/other.jsonl",
            &[owned_by("a"), turn("4", "opus", 2000, 60.0)],
        );
        folder.add(
            "p/foreign.jsonl",
            &[owned_by("b"), turn("5", "opus", 90_000, 60.0)],
        );
        let mut book = Book::default();
        let shares = book
            .look(&folder.ask(&[("t", &own)]), PIECE)
            .shares
            .unwrap();
        let share = Share {
            session: "own".into(),
            account: ".claude".into(),
            five_hour: Some(0.5),
            seven_day: Some(0.75),
        };
        assert_eq!(shares["t"], [share]);

        // After `/clear` the terminal has another session and still used what it did before.
        let next = folder.add(
            "p/next.jsonl",
            &[owned_by("a"), turn("6", "opus", 4000, 60.0)],
        );
        let seen = book.look(&folder.ask(&[("t", &next)]), PIECE);
        assert_eq!(seen.contexts["t"].tokens, 4000);

        let known = Contexts {
            shares: seen.shares.unwrap(),
            ..Contexts::default()
        };
        let window = |used| {
            Some(Window {
                utilization: Some(used),
                resets_at: None,
            })
        };
        let usage = Usage {
            five_hour: window(40.0),
            ..Usage::default()
        };
        let usage = HashMap::from([(".claude".to_string(), usage)]);
        assert_eq!(
            known.spent(&["t".into(), "u".into()], &usage),
            json!([{"account": ".claude", "fiveHour": 30.0, "sevenDay": null}])
        );
        assert_eq!(known.spent(&["u".into()], &usage), json!([]));

        // Another terminal resumes the session; together they used it once.
        let ask = folder.ask(&[("t", &next), ("u", &own)]);
        let known = Contexts {
            shares: book.look(&ask, PIECE).shares.unwrap(),
            ..Contexts::default()
        };
        assert_eq!(
            known.spent(&["t".into(), "u".into()], &usage),
            json!([{"account": ".claude", "fiveHour": 30.0, "sevenDay": null}])
        );
    }

    #[test]
    fn a_codex_folder_with_another_login_counts_for_that_one() {
        let folder = Folder::new();
        let turn = |total: u64| {
            json!({"type": "event_msg", "timestamp": iso(60.0), "payload": {"type": "token_count", "info": {
                "total_token_usage": {"total_tokens": total},
                "last_token_usage": {"input_tokens": 1000, "cached_input_tokens": 0, "output_tokens": 0}}}})
        };
        let path = folder.add("s.jsonl", &[turn(1)]);
        let ask = |owner: &str| {
            let mut ask = folder.ask(&[]);
            ask.roots[0].kind = Kind::Codex;
            ask.roots[0].owner = owner.into();
            ask
        };
        let mut book = Book::default();
        book.look(&ask("old"), PIECE);
        folder.add("s.jsonl", &[turn(2)]);
        book.look(&ask("new"), PIECE);
        let s = &book.sessions[&path];
        let of = |owner| s.used_since(owner, 0.0);
        assert!(near(of("old"), of("new")) && of("new") > 0.0);
    }

    #[test]
    fn a_session_that_moved_counts_for_each_account() {
        let folder = Folder::new();
        let own = folder.add(
            "p/s.jsonl",
            &[
                owned_by("a"),
                turn("1", "opus", 1000, 60.0),
                owned_by("b"),
                turn("2", "opus", 3000, 50.0),
            ],
        );
        let mut book = Book::default();
        book.look(&folder.ask(&[("t", &own)]), PIECE);
        let s = &book.sessions[&own];
        let of = |account| s.used_since(&owner(account), 0.0);
        assert!(near(of("b"), 3.0 * of("a")) && of("a") > 0.0);
    }

    #[test]
    fn the_cache_of_claude_is_cold_after_55_minutes() {
        let known = |hour| Contexts {
            seen: HashMap::from([(
                "t".to_string(),
                Context {
                    tokens: 9,
                    at: NOW,
                    hour,
                },
            )]),
            ..Contexts::default()
        };
        let cold = |hour, after| known(hour).of("t", NOW + after)["cold"] == true;
        assert!(!cold(true, 54.0 * 60.0) && cold(true, 56.0 * 60.0));
        assert!(
            !cold(false, 56.0 * 60.0),
            "others do not say how long they keep it"
        );
        assert!(known(true).of("u", NOW).is_null());
    }

    #[test]
    fn what_is_gone_or_old_is_forgotten() {
        let folder = Folder::new();
        let gone = folder.add("p/gone.jsonl", &[turn("1", "opus", 1000, 60.0)]);
        let old = folder.add("p/old.jsonl", &[turn("2", "opus", 1000, KEPT + 600.0)]);
        let mut book = Book::default();
        book.look(&folder.ask(&[("t", &gone), ("u", &old)]), PIECE);
        assert_eq!(book.sessions[&old].context, 1000);
        assert!(book.sessions[&old].used.is_empty());
        std::fs::remove_file(&gone).unwrap();
        let seen = book.look(&folder.ask(&[]), PIECE);
        assert!(!book.sessions.contains_key(&gone) && book.tabs.is_empty());
        assert!(seen.contexts.is_empty() && seen.shares.unwrap().is_empty());
    }

    #[test]
    fn the_state_says_what_the_session_of_a_terminal_holds_and_used() {
        use crate::host::codex_flow::{Stage, TAB};
        let mut s = Stage::new(&[".claude", ".codex"]);
        let day = s.core.accounts[1].config_dir.join("sessions/2027/01/15");
        std::fs::create_dir_all(&day).unwrap();
        let now = bus::now();
        let turn = json!({"type": "event_msg", "timestamp": crate::codex::iso(now as i64 - 5), "payload": {
            "type": "token_count", "info": {"total_token_usage": {"total_tokens": 1},
            "last_token_usage": {"input_tokens": 150_000, "cached_input_tokens": 0, "output_tokens": 9}}}});
        let paths = ["own", "other"].map(|id| {
            let path = day.join(format!("rollout-{id}.jsonl"));
            let meta = json!({"type": "session_meta", "payload": {"id": id}});
            std::fs::write(&path, format!("{meta}\n{turn}\n")).unwrap();
            path
        });
        let pane = s.core.layout.workspaces[0].root.panes()[0].0.to_string();
        s.core.layout.show(TAB, &pane, "").unwrap();
        let tab = s.core.layout.tabs.get_mut(TAB).unwrap();
        tab.agent = Some(crate::model::Agent {
            kind: "codex".into(),
            transcript: Some(paths[0].to_string_lossy().into_owned()),
            ..Default::default()
        });
        let state = s.core.snapshot();
        assert!(state["tabs"][TAB]["context"].is_null());
        assert_eq!(state["workspaces"][0]["spent"], json!([]));

        let five_hour = Some(Window {
            utilization: Some(40.0),
            resets_at: Some(crate::codex::iso(now as i64 + 3600)),
        });
        let usage = Usage {
            five_hour,
            ..Usage::default()
        };
        s.core.usage.by_account.insert(".codex".into(), usage);
        let ask = s.core.context_ask(true);
        let mut book = Box::new(Book::load(&ask.file));
        let seen = book.look(&ask, PIECE);
        s.core.saw_contexts(book, seen);
        let state = s.core.snapshot();
        assert_eq!(state["tabs"][TAB]["context"]["tokens"], 150_000);
        assert_eq!(
            state["workspaces"][0]["spent"],
            json!([{"account": ".codex", "fiveHour": 20.0, "sevenDay": null}])
        );
    }
}
