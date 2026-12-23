//! The keeper's own side. What changes here only takes effect once the keeper is replaced.

use super::*;
use crate::pty::LocalPty;

/// How much of a terminal's output the keeper keeps for a host that comes later.
const KEPT: usize = 2 * 1024 * 1024;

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
