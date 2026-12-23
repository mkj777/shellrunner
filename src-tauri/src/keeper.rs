//! The terminal keeper owns every shell and agent process, so that the session host can be
//! replaced at any time. It does as little as possible and its protocol stays small.

use crate::proto::{open_endpoint, read_frame, write_frame, Frame};
use crate::term::{LocalPty, PtyEvent, Spawn};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

/// Raised only when the keeper and a host can no longer understand each other.
pub const PROTOCOL: u32 = 1;

pub const MISMATCH: &str =
    "The terminal keeper is of another version: quit shellrunner completely and start it again";

/// How much of a terminal's output the keeper keeps for a host that comes later.
const KEPT: usize = 2 * 1024 * 1024;

/// How long the keeper may take for an answer. It only looks something up, so one that needs longer hangs.
const PATIENCE: Duration = Duration::from_secs(4);
/// The same for the start of a shell, for which the system may need a while.
const SPAWN_PATIENCE: Duration = Duration::from_secs(15);

pub const SILENT: &str = "The terminal keeper does not answer";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn text(params: &Value, key: &str) -> String {
    params[key].as_str().unwrap_or_default().to_string()
}

fn size(params: &Value) -> (u16, u16) {
    (
        params["cols"].as_u64().unwrap_or(80) as u16,
        params["rows"].as_u64().unwrap_or(24) as u16,
    )
}

mod server {
    use super::*;

    struct Held {
        /// None while the shell is being started.
        pty: Option<LocalPty>,
        cols: u16,
        rows: u16,
        kept: Vec<u8>,
        ended: Option<Option<u32>>,
        watched: bool,
        generation: u64,
    }

    struct State {
        terms: HashMap<String, Held>,
        host: Option<(u64, UnboundedSender<Frame>)>,
        since: f64,
        alone_since: Option<Instant>,
        quit: bool,
    }

    type Shared = Arc<Mutex<State>>;

    fn tell(state: &State, frame: Frame) {
        if let Some((_, out)) = &state.host {
            let _ = out.send(frame);
        }
    }

    fn describe(tab: &str, t: &Held) -> Value {
        json!({"tab": tab, "pid": t.pty.as_ref().and_then(|p| p.pid), "cols": t.cols, "rows": t.rows,
            "alive": t.ended.is_none(), "code": t.ended.flatten()})
    }

    fn spawn(shared: &Shared, params: &Value) -> Result<Value, String> {
        static GENERATION: AtomicU64 = AtomicU64::new(1);
        let generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        let tab = text(params, "tab");
        let (cols, rows) = size(params);
        {
            let mut state = lock(shared);
            if tab.is_empty() || state.terms.contains_key(&tab) {
                return Err("There is a terminal with this id already".into());
            }
            state.terms.insert(
                tab.clone(),
                Held {
                    pty: None,
                    cols,
                    rows,
                    kept: Vec::new(),
                    ended: None,
                    watched: true,
                    generation,
                },
            );
        }
        let env: Vec<(String, String)> = params["env"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
            .collect();
        let cwd = text(params, "cwd");
        let config = params["config_dir"].as_str().map(std::path::PathBuf::from);
        let bus = text(params, "bus");
        let on = {
            let (shared, tab) = (shared.clone(), tab.clone());
            move |event: PtyEvent| {
                let mut state = lock(&shared);
                match event {
                    PtyEvent::Data(data) => {
                        let Some(t) = state
                            .terms
                            .get_mut(&tab)
                            .filter(|t| t.generation == generation)
                        else {
                            return;
                        };
                        t.kept.extend_from_slice(&data);
                        if t.kept.len() > KEPT {
                            let cut = t.kept.len() - KEPT;
                            t.kept.drain(..cut);
                        }
                        if t.watched {
                            tell(
                                &state,
                                Frame::Output {
                                    tab: tab.clone(),
                                    data,
                                },
                            );
                        }
                    }
                    PtyEvent::Exit(code) => {
                        if let Some(t) = state
                            .terms
                            .get_mut(&tab)
                            .filter(|t| t.generation == generation)
                        {
                            t.ended = Some(code);
                            tell(
                                &state,
                                Frame::Json(json!({"event": "exit", "tab": tab, "code": code})),
                            );
                        }
                    }
                }
            }
        };
        // The system may take its time here, and the other terminals must not wait for it.
        let started = Instant::now();
        let spawned = LocalPty::spawn(
            &Spawn {
                cwd: std::path::Path::new(&cwd),
                cols,
                rows,
                config_dir: config.as_deref(),
                pane: &tab,
                bus: std::path::Path::new(&bus),
                env: &env,
            },
            on,
        );
        crate::log::slow("starting a shell", started);
        let mut state = lock(shared);
        let held = state
            .terms
            .get_mut(&tab)
            .filter(|t| t.generation == generation);
        match (spawned, held) {
            (Ok(pty), Some(held)) => {
                let pid = pty.pid;
                if (held.cols, held.rows) != (cols, rows) {
                    pty.resize(held.cols, held.rows);
                }
                held.pty = Some(pty);
                Ok(json!({"pid": pid}))
            }
            (Ok(mut pty), None) => {
                pty.kill();
                Err("The terminal was closed while it started".into())
            }
            (Err(e), held) => {
                if held.is_some() {
                    state.terms.remove(&tab);
                }
                Err(e)
            }
        }
    }

    fn request(shared: &Shared, method: &str, params: &Value) -> Result<Value, String> {
        if method == "spawn" {
            return spawn(shared, params);
        }
        let tab = text(params, "tab");
        let mut state = lock(shared);
        match method {
            "hello" => Ok(
                json!({"protocol": PROTOCOL, "version": env!("CARGO_PKG_VERSION"),
                "pid": std::process::id(), "since": state.since}),
            ),
            "list" => Ok(
                json!({"terminals": state.terms.iter().map(|(t, h)| describe(t, h)).collect::<Vec<_>>()}),
            ),
            "attach" => {
                let state = &mut *state;
                let held = state.terms.get_mut(&tab).ok_or("No such terminal")?;
                held.watched = true;
                if let Some((_, out)) = &state.host {
                    for chunk in held.kept.chunks(64 * 1024) {
                        let _ = out.send(Frame::Output {
                            tab: tab.clone(),
                            data: chunk.to_vec(),
                        });
                    }
                }
                Ok(describe(&tab, held))
            }
            "resize" => {
                let held = state.terms.get_mut(&tab).ok_or("No such terminal")?;
                let (cols, rows) = size(params);
                held.cols = cols;
                held.rows = rows;
                if let Some(pty) = &held.pty {
                    pty.resize(cols, rows);
                }
                Ok(json!({}))
            }
            "kill" => {
                if let Some(mut pty) = state.terms.remove(&tab).and_then(|t| t.pty) {
                    pty.kill();
                }
                Ok(json!({}))
            }
            "quit" => {
                for pty in state.terms.values_mut().filter_map(|t| t.pty.as_mut()) {
                    pty.kill();
                }
                state.terms.clear();
                state.quit = true;
                Ok(json!({}))
            }
            _ => Err(format!("Unknown method {method}")),
        }
    }

    async fn connection(stream: Box<dyn crate::proto::Stream>, shared: Shared) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (mut read, mut write) = tokio::io::split(stream);
        let (out, mut queued) = unbounded_channel::<Frame>();
        tokio::spawn(async move {
            while let Some(frame) = queued.recv().await {
                if write_frame(&mut write, &frame).await.is_err() {
                    break;
                }
            }
        });
        while let Ok(frame) = read_frame(&mut read).await {
            match frame {
                Frame::Output { tab, data } => {
                    if let Some(pty) = lock(&shared).terms.get(&tab).and_then(|t| t.pty.as_ref()) {
                        pty.write(&data);
                    }
                }
                Frame::Json(message) => {
                    let method = text(&message, "method");
                    if method == "hello" && message["params"]["host"] == json!(true) {
                        let mut state = lock(&shared);
                        let held = state.terms.len();
                        crate::log::note(&format!("a session host connects, {held} terminals"));
                        state.host = Some((id, out.clone()));
                        state.alone_since = None;
                        for held in state.terms.values_mut() {
                            held.watched = false;
                        }
                    }
                    let asked = Instant::now();
                    let answer = request(&shared, &method, &message["params"]);
                    crate::log::slow(&format!("answering {method}"), asked);
                    let answer = match answer {
                        Ok(v) => json!({"id": message["id"], "ok": v}),
                        Err(e) => json!({"id": message["id"], "error": e}),
                    };
                    let _ = out.send(Frame::Json(answer));
                }
            }
        }
        let mut state = lock(&shared);
        if state
            .host
            .as_ref()
            .is_some_and(|(current, _)| *current == id)
        {
            crate::log::note("the session host is gone");
            state.host = None;
            state.alone_since = Some(Instant::now());
        }
    }

    pub fn run() -> i32 {
        crate::log::open("keeper");
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        {
            Ok(r) => r,
            Err(e) => {
                crate::log::note(&e.to_string());
                return 1;
            }
        };
        let endpoint = crate::paths::keeper_endpoint();
        let listener = {
            let _guard = runtime.enter();
            crate::ipc::bind(&endpoint)
        };
        let listener = match listener {
            Ok(l) => l,
            Err(e) => {
                crate::log::note(&e.to_string());
                return 1;
            }
        };
        let shared: Shared = Arc::new(Mutex::new(State {
            terms: HashMap::new(),
            host: None,
            since: crate::bus::now(),
            alone_since: Some(Instant::now()),
            quit: false,
        }));
        runtime.spawn({
            let shared = shared.clone();
            crate::ipc::serve(listener, move |stream, _| {
                tokio::spawn(connection(stream, shared.clone()));
            })
        });
        let idle = Duration::from_secs(crate::paths::idle_secs());
        loop {
            std::thread::sleep(Duration::from_millis(200));
            let state = lock(&shared);
            if state.quit {
                drop(state);
                crate::log::note("ends as it was told to");
                std::thread::sleep(Duration::from_millis(300));
                break;
            }
            if state.terms.is_empty() && state.alone_since.is_some_and(|at| at.elapsed() >= idle) {
                crate::log::note("ends as it holds nothing");
                break;
            }
        }
        #[cfg(unix)]
        let _ = std::fs::remove_file(&endpoint);
        0
    }
}

/// Runs the terminal keeper until it has nothing to keep or is told to quit.
pub fn run() -> i32 {
    server::run()
}

type Sink = Arc<dyn Fn(PtyEvent) + Send + Sync>;

/// The host's connection to the keeper.
pub struct Link {
    out: UnboundedSender<Frame>,
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, mpsc::Sender<Value>>>,
    sinks: Mutex<HashMap<String, Sink>>,
    replays: Mutex<HashMap<String, Vec<u8>>>,
    alive: AtomicBool,
    /// The keeper left a question unanswered and has sent nothing since.
    silent: AtomicBool,
    /// Whether the keeper said that it speaks this protocol.
    greeted: AtomicBool,
    /// When `watch` asked for a sign of life that has not come yet.
    probed: Mutex<Option<Instant>>,
    /// The keeper's process.
    pid: Option<u32>,
    reader: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

static LINK: Mutex<Option<Arc<Link>>> = Mutex::new(None);
static RUNTIME: Mutex<Option<tokio::runtime::Handle>> = Mutex::new(None);

impl Link {
    fn send(&self, id: u64, method: &str, params: Value) -> bool {
        self.out
            .send(Frame::Json(
                json!({"id": id, "method": method, "params": params}),
            ))
            .is_ok()
    }

    /// Asks the keeper and waits for its answer, but not for one that hangs.
    pub fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        if self.is_silent() {
            return Err(SILENT.into());
        }
        let (tx, rx) = mpsc::channel();
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        lock(&self.waiting).insert(id, tx);
        let sent = self.send(id, method, params);
        if !sent || !self.alive.load(Ordering::Relaxed) {
            lock(&self.waiting).remove(&id);
            return Err("The terminal keeper is gone".into());
        }
        let patience = match method {
            "spawn" => SPAWN_PATIENCE,
            _ => PATIENCE,
        };
        let answer = rx.recv_timeout(patience);
        lock(&self.waiting).remove(&id);
        let answer = match answer {
            Ok(answer) => answer,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err("The terminal keeper is gone".into())
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                crate::log::note(&format!("the terminal keeper does not answer {method}"));
                self.silent.store(true, Ordering::Relaxed);
                return Err(SILENT.into());
            }
        };
        match answer.get("error").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(answer["ok"].clone()),
        }
    }

    fn fire(&self, method: &str, params: Value) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.send(id, method, params);
    }

    fn is_silent(&self) -> bool {
        self.silent.load(Ordering::Relaxed)
    }

    /// Something came from the keeper.
    fn heard(&self) {
        *lock(&self.probed) = None;
        self.silent.store(false, Ordering::Relaxed);
    }

    /// Asks for a sign of life without waiting for it.
    fn probe(&self) {
        let mut probed = lock(&self.probed);
        match *probed {
            None => {
                *probed = Some(Instant::now());
                self.fire("hello", json!({}));
            }
            Some(at) if at.elapsed() >= PATIENCE && !self.is_silent() => {
                crate::log::note("the terminal keeper gives no sign of life");
                self.silent.store(true, Ordering::Relaxed);
            }
            Some(_) => {}
        }
    }

    /// Takes the place of the host at the keeper, once, and makes sure that both speak the same protocol.
    fn greet(&self) -> Result<(), String> {
        if self.greeted.load(Ordering::Relaxed) {
            return Ok(());
        }
        let hello = self.request("hello", json!({"host": true}))?;
        if hello["protocol"] != json!(PROTOCOL) {
            return Err(MISMATCH.into());
        }
        crate::log::note(&format!(
            "connected to the terminal keeper {}, version {}",
            hello["pid"],
            hello["version"].as_str().unwrap_or("?")
        ));
        self.greeted.store(true, Ordering::Relaxed);
        Ok(())
    }
}

async fn reader(link: Arc<Link>, mut read: tokio::io::ReadHalf<Box<dyn crate::proto::Stream>>) {
    while let Ok(frame) = read_frame(&mut read).await {
        link.heard();
        match frame {
            Frame::Output { tab, data } => {
                if let Some(replay) = lock(&link.replays).get_mut(&tab) {
                    replay.extend_from_slice(&data);
                    continue;
                }
                let sink = lock(&link.sinks).get(&tab).cloned();
                if let Some(sink) = sink {
                    sink(PtyEvent::Data(data));
                }
            }
            Frame::Json(v) if v.get("id").is_some() => {
                let id = v["id"].as_u64().unwrap_or(0);
                if let Some(waiter) = lock(&link.waiting).get(&id) {
                    let _ = waiter.send(v);
                }
            }
            Frame::Json(v) if v["event"] == "exit" => {
                let sink = lock(&link.sinks)
                    .get(v["tab"].as_str().unwrap_or(""))
                    .cloned();
                if let Some(sink) = sink {
                    sink(PtyEvent::Exit(v["code"].as_u64().map(|c| c as u32)));
                }
            }
            Frame::Json(_) => {}
        }
    }
    link.lost();
}

async fn open_link(handle: &tokio::runtime::Handle, start: bool) -> Result<Arc<Link>, String> {
    let endpoint = crate::paths::keeper_endpoint();
    let mut opened = crate::ipc::reach(&endpoint).await;
    if start && !matches!(&opened, Err(e) if crate::ipc::is_busy(e)) {
        if opened.is_err() {
            crate::log::note("starts a terminal keeper");
            crate::spawn::start_keeper()?;
        }
        for _ in 0..200 {
            if opened.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            opened = crate::ipc::reach(&endpoint).await;
        }
    }
    let (stream, pid) = match opened {
        Ok(opened) => opened,
        Err(e) if crate::ipc::is_busy(&e) => return Err(SILENT.into()),
        Err(_) => return Err("No terminal keeper is running".into()),
    };
    let (read, mut write) = tokio::io::split(stream);
    let (out, mut queued) = unbounded_channel::<Frame>();
    let link = Arc::new(Link {
        out,
        next: AtomicU64::new(1),
        waiting: Mutex::new(HashMap::new()),
        sinks: Mutex::new(HashMap::new()),
        replays: Mutex::new(HashMap::new()),
        alive: AtomicBool::new(true),
        silent: AtomicBool::new(false),
        greeted: AtomicBool::new(false),
        probed: Mutex::new(None),
        pid,
        reader: Mutex::new(None),
    });
    let written = Arc::downgrade(&link);
    handle.spawn(async move {
        while let Some(frame) = queued.recv().await {
            if write_frame(&mut write, &frame).await.is_err() {
                if let Some(link) = written.upgrade() {
                    link.close();
                }
                break;
            }
        }
    });
    *lock(&link.reader) = Some(handle.spawn(reader(link.clone(), read)));
    Ok(link)
}

impl Link {
    /// Closes the connection once the last reference is gone.
    fn close(&self) {
        if let Some(task) = lock(&self.reader).take() {
            task.abort();
        }
        self.lost();
    }

    /// Nothing comes from the keeper any more. That says nothing about its terminals.
    fn lost(&self) {
        self.alive.store(false, Ordering::Relaxed);
        lock(&self.waiting).clear();
    }
}

/// Connects to the keeper, starting it if it is not there. One that does not answer keeps the
/// connection, on which it may still come back. Call from a thread that is not a runtime's.
pub fn connect(handle: &tokio::runtime::Handle) -> Result<Arc<Link>, String> {
    *lock(&RUNTIME) = Some(handle.clone());
    let link = handle.block_on(open_link(handle, true))?;
    let greeted = link.greet();
    if greeted.is_ok() || link.is_silent() {
        *lock(&LINK) = Some(link.clone());
    } else {
        link.close();
    }
    greeted.map(|_| link)
}

/// Asks the keeper for a sign of life and says whether it hangs. Never waits.
pub fn watch() -> bool {
    let link = lock(&LINK).clone();
    let Some(link) = link.filter(|l| l.alive.load(Ordering::Relaxed)) else {
        return false;
    };
    link.probe();
    link.is_silent()
}

/// Whether the keeper hangs, as far as is known.
pub fn is_silent() -> bool {
    let link = lock(&LINK).clone();
    link.is_some_and(|l| l.alive.load(Ordering::Relaxed) && l.is_silent())
}

/// What a running keeper reports, without starting one.
pub async fn status_if_running(handle: &tokio::runtime::Handle) -> Option<Value> {
    let link = open_link(handle, false).await.ok()?;
    let mut hello = link.request("hello", json!({})).ok()?;
    hello["terminals"] = link.request("list", json!({})).ok()?["terminals"].clone();
    Some(hello)
}

/// Ends a running keeper and its terminals, without starting one.
pub async fn quit_if_running(handle: &tokio::runtime::Handle) {
    if let Ok(link) = open_link(handle, false).await {
        let told = link.request("quit", json!({}));
        link.close();
        if told.is_err_and(|e| e == SILENT) {
            crate::ending::end_keeper(link.pid);
        }
        drop(link);
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until
            && open_endpoint(&crate::paths::keeper_endpoint())
                .await
                .is_ok()
        {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

/// The connection to the keeper, made again if it broke.
pub fn link() -> Result<Arc<Link>, String> {
    let known = lock(&LINK).clone();
    if let Some(link) = known.filter(|l| l.alive.load(Ordering::Relaxed)) {
        if link.is_silent() {
            return Err(SILENT.into());
        }
        if let Err(e) = link.greet() {
            if !link.is_silent() {
                link.close();
            }
            return Err(e);
        }
        return Ok(link);
    }
    let handle = lock(&RUNTIME)
        .clone()
        .ok_or("The terminal keeper is not connected")?;
    connect(&handle)
}

/// What the keeper reports of itself and of its terminals.
pub fn status() -> Result<Value, String> {
    let link = link()?;
    let mut hello = link.request("hello", json!({}))?;
    hello["terminals"] = link.request("list", json!({}))?["terminals"].clone();
    Ok(hello)
}

/// The keeper's process id.
pub fn pid() -> Option<u32> {
    let hello = link().ok()?.request("hello", json!({})).ok()?;
    u32::try_from(hello["pid"].as_u64()?).ok()
}

/// Ends every terminal and the keeper, by force if it hangs. Only for what the user decided.
pub fn quit() {
    let known = lock(&LINK).clone().and_then(|l| l.pid);
    if is_silent() {
        return crate::ending::end_keeper(known);
    }
    let asked = link().or_else(|e| {
        let handle = lock(&RUNTIME).clone().ok_or(e)?;
        handle.block_on(open_link(&handle, false))
    });
    let pid = asked.as_ref().map_or(known, |l| l.pid);
    let told = asked.and_then(|link| link.request("quit", json!({})));
    if told.is_err_and(|e| e == SILENT) {
        crate::ending::end_keeper(pid);
    }
}

/// A terminal the keeper already holds, with what it printed before.
pub struct Adopted {
    pub replay: Vec<u8>,
    pub cols: u16,
    pub rows: u16,
    pub alive: bool,
    /// How its shell ended, if it did.
    pub code: Option<u32>,
}

/// The shell of a terminal, held by the keeper.
pub struct Pty {
    tab: String,
    link: Arc<Link>,
    pub pid: Option<u32>,
}

impl Pty {
    /// Starts the system's shell in the keeper; its output and end are sent to `on`.
    pub fn spawn(s: &Spawn, on: impl Fn(PtyEvent) + Send + Sync + 'static) -> Result<Pty, String> {
        let link = link()?;
        let tab = s.pane.to_string();
        lock(&link.sinks).insert(tab.clone(), Arc::new(on));
        let env: serde_json::Map<String, Value> = std::env::vars()
            .chain([("SHELLRUNNER_OPENCODE".into(), "1".into())])
            .map(|(k, v)| (k, json!(v)))
            .collect();
        let answer = link.request(
            "spawn",
            json!({"tab": tab, "cwd": s.cwd, "cols": s.cols, "rows": s.rows,
                "config_dir": s.config_dir, "bus": s.bus, "env": env}),
        );
        match answer {
            Ok(a) => Ok(Pty {
                tab,
                link,
                pid: a["pid"].as_u64().map(|p| p as u32),
            }),
            Err(e) => {
                lock(&link.sinks).remove(&tab);
                Err(e)
            }
        }
    }

    /// Takes over a terminal that the keeper already holds.
    pub fn adopt(
        tab: &str,
        on: impl Fn(PtyEvent) + Send + Sync + 'static,
    ) -> Result<(Pty, Adopted), String> {
        let link = link()?;
        lock(&link.sinks).insert(tab.to_string(), Arc::new(on));
        lock(&link.replays).insert(tab.to_string(), Vec::new());
        let answer = link.request("attach", json!({"tab": tab}));
        let replay = lock(&link.replays).remove(tab).unwrap_or_default();
        let held = match answer {
            Ok(a) => a,
            Err(e) => {
                lock(&link.sinks).remove(tab);
                return Err(e);
            }
        };
        let adopted = Adopted {
            replay,
            cols: held["cols"].as_u64().unwrap_or(80) as u16,
            rows: held["rows"].as_u64().unwrap_or(24) as u16,
            alive: held["alive"] == json!(true),
            code: held["code"].as_u64().map(|c| c as u32),
        };
        let pty = Pty {
            tab: tab.to_string(),
            link,
            pid: held["pid"].as_u64().map(|p| p as u32),
        };
        Ok((pty, adopted))
    }

    /// Whether the connection to the keeper broke since; the shell may still run.
    pub fn lost(&self) -> bool {
        !self.link.alive.load(Ordering::Relaxed)
    }

    pub fn write(&self, data: &[u8]) {
        let _ = self.link.out.send(Frame::Output {
            tab: self.tab.clone(),
            data: data.to_vec(),
        });
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        self.link.fire(
            "resize",
            json!({"tab": self.tab, "cols": cols, "rows": rows}),
        );
    }

    /// Ends the shell and lets the keeper forget the terminal.
    pub fn kill(&mut self) {
        self.link.fire("kill", json!({"tab": self.tab}));
        lock(&self.link.sinks).remove(&self.tab);
    }
}

/// The terminals the keeper holds: tab and whether its shell still runs.
pub fn held() -> Result<HashMap<String, bool>, String> {
    let status = status()?;
    let terminals = status["terminals"].as_array().into_iter().flatten();
    Ok(terminals
        .filter_map(|t| Some((t["tab"].as_str()?.to_string(), t["alive"] == json!(true))))
        .collect())
}
