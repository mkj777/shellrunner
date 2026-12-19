//! MCP servers that shellrunner starts for sessions: a direct `node` call instead of `npx`, and one
//! shared copy of a stdio server that every session reaches over local HTTP.

use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::oneshot;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_BODY: usize = 8 << 20;

/// Writes a file that only the user can read.
pub fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(0o600);
        let mut file = options.open(path)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        file.write_all(text.as_bytes())
    }
    #[cfg(not(unix))]
    {
        options.open(path)?.write_all(text.as_bytes())
    }
}

fn split_spec(spec: &str) -> (&str, Option<&str>) {
    match spec.rfind('@').filter(|&i| i > 0) {
        Some(i) => (&spec[..i], Some(&spec[i + 1..])),
        None => (spec, None),
    }
}

/// Folders that hold installed npm packages: the global ones and the packages `npx` has fetched.
pub fn package_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut npx_caches = Vec::new();
    if cfg!(windows) {
        if let Some(dir) = dirs::config_dir() {
            roots.push(dir.join("npm").join("node_modules"));
        }
        if let Some(dir) = dirs::data_local_dir() {
            npx_caches.push(dir.join("npm-cache").join("_npx"));
        }
    } else {
        if let Some(home) = dirs::home_dir() {
            roots.push(home.join(".npm-global/lib/node_modules"));
            npx_caches.push(home.join(".npm").join("_npx"));
        }
        roots.push("/usr/local/lib/node_modules".into());
        roots.push("/opt/homebrew/lib/node_modules".into());
    }
    let mut cached: Vec<(std::time::SystemTime, PathBuf)> = npx_caches
        .iter()
        .filter_map(|c| std::fs::read_dir(c).ok())
        .flatten()
        .flatten()
        .filter_map(|e| {
            let modified = e.metadata().ok()?.modified().ok()?;
            Some((modified, e.path().join("node_modules")))
        })
        .collect();
    cached.sort_by_key(|a| std::cmp::Reverse(a.0));
    roots.extend(cached.into_iter().map(|(_, p)| p));
    roots
}

/// The script a package's `bin` names, if the package is installed in one of `roots`.
fn installed_entry(roots: &[PathBuf], package: &str, version: Option<&str>) -> Option<PathBuf> {
    roots.iter().find_map(|root| {
        let dir = root.join(package);
        let manifest: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("package.json")).ok()?).ok()?;
        if let Some(wanted) = version.filter(|v| *v != "latest") {
            if manifest["version"].as_str() != Some(wanted) {
                return None;
            }
        }
        let short = package.rsplit('/').next().unwrap_or(package);
        let bin = match &manifest["bin"] {
            Value::String(s) => s.clone(),
            Value::Object(o) => o
                .get(short)
                .or_else(|| o.values().next())?
                .as_str()?
                .to_string(),
            _ => return None,
        };
        let entry = dir.join(bin);
        entry.is_file().then_some(entry)
    })
}

/// `node <installed script>` for an `npx` call whose package is installed, else `None`.
pub fn direct_launch(
    command: &str,
    args: &[String],
    roots: &[PathBuf],
) -> Option<(String, Vec<String>)> {
    let stem = Path::new(command).file_stem()?.to_str()?.to_lowercase();
    if stem != "npx" {
        return None;
    }
    let at = args
        .iter()
        .take_while(|a| matches!(a.as_str(), "-y" | "--yes"))
        .count();
    args.get(at).filter(|a| !a.starts_with('-'))?;
    let (package, version) = split_spec(&args[at]);
    let entry = installed_entry(roots, package, version)?;
    let mut out = vec![entry.to_string_lossy().into_owned()];
    out.extend(args[at + 1..].iter().cloned());
    Some(("node".into(), out))
}

/// Replaces the `npx` call of a stdio server entry by a direct `node` call where possible.
pub fn direct_entry(server: &Value, roots: &[PathBuf]) -> Value {
    let (Some(command), Some(args)) = (server["command"].as_str(), server["args"].as_array())
    else {
        return server.clone();
    };
    let args: Vec<String> = args
        .iter()
        .filter_map(|a| a.as_str().map(String::from))
        .collect();
    match direct_launch(command, &args, roots) {
        Some((command, args)) => {
            let mut entry = server.clone();
            entry["command"] = json!(command);
            entry["args"] = json!(args);
            entry
        }
        None => server.clone(),
    }
}

fn is_stdio(server: &Value) -> bool {
    matches!(server["type"].as_str(), None | Some("stdio")) && server["command"].is_string()
}

#[derive(Clone)]
struct Def {
    command: String,
    args: Vec<String>,
    env: BTreeMap<String, String>,
}

fn def_of(server: &Value) -> Option<Def> {
    if !is_stdio(server) {
        return None;
    }
    Some(Def {
        command: server["command"].as_str()?.to_string(),
        args: server["args"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a.as_str().map(String::from))
            .collect(),
        env: server["env"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
            .collect(),
    })
}

/// A stdio server process that serves every session. Requests of the sessions get their own ids
/// on the way in and their own back on the way out.
struct Shared {
    stdin: tokio::sync::Mutex<tokio::process::ChildStdin>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Value>>>,
    next: AtomicU64,
    alive: AtomicBool,
    hello: OnceLock<Value>,
    process: Mutex<tokio::process::Child>,
}

fn start_process(def: &Def) -> std::io::Result<tokio::process::Child> {
    let run = |command: &str| {
        let mut cmd = tokio::process::Command::from(crate::proc::command(command));
        cmd.args(&def.args)
            .envs(&def.env)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        cmd.spawn()
    };
    match run(&def.command) {
        Err(e) if cfg!(windows) && e.kind() == std::io::ErrorKind::NotFound => {
            run(&format!("{}.cmd", def.command))
        }
        other => other,
    }
}

impl Shared {
    async fn start(def: &Def) -> Result<Arc<Shared>, String> {
        let mut process = start_process(def).map_err(|e| format!("{}: {e}", def.command))?;
        let stdin = process.stdin.take().ok_or("no stdin")?;
        let stdout = process.stdout.take().ok_or("no stdout")?;
        let shared = Arc::new(Shared {
            stdin: tokio::sync::Mutex::new(stdin),
            pending: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
            alive: AtomicBool::new(true),
            hello: OnceLock::new(),
            process: Mutex::new(process),
        });
        let reader = shared.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(message) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                match (message.get("id"), message["method"].is_string()) {
                    (Some(id), false) => {
                        let sender = id
                            .as_u64()
                            .and_then(|id| reader.pending.lock().ok()?.remove(&id));
                        if let Some(sender) = sender {
                            let _ = sender.send(message);
                        }
                    }
                    (Some(id), true) => {
                        let refusal = json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Not available through the shared server"}});
                        let _ = reader.send(&refusal).await;
                    }
                    _ => {}
                }
            }
            reader.alive.store(false, Ordering::SeqCst);
            if let Ok(mut pending) = reader.pending.lock() {
                pending.clear();
            }
        });
        let hello = shared
            .call(
                "initialize",
                json!({"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "shellrunner", "version": env!("CARGO_PKG_VERSION")}}),
            )
            .await;
        let started = match hello {
            Ok(hello) => {
                let _ = shared.hello.set(hello);
                shared
                    .send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
                    .await
            }
            Err(e) => Err(e),
        };
        if let Err(e) = started {
            shared.stop();
            return Err(e);
        }
        Ok(shared)
    }

    async fn send(&self, message: &Value) -> Result<(), String> {
        let mut line = message.to_string();
        line.push('\n');
        let mut stdin = self.stdin.lock().await;
        stdin
            .write_all(line.as_bytes())
            .await
            .and(stdin.flush().await)
            .map_err(|e| e.to_string())
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        if let Ok(mut pending) = self.pending.lock() {
            pending.insert(id, tx);
        }
        let sent = self
            .send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await;
        let answer = match sent {
            Ok(()) if method == "tools/call" => Ok(rx.await),
            Ok(()) => tokio::time::timeout(REQUEST_TIMEOUT, rx).await,
            Err(e) => {
                self.forget(id);
                return Err(e);
            }
        };
        match answer {
            Ok(Ok(message)) => Ok(message),
            Ok(Err(_)) => Err("The server ended".into()),
            Err(_) => {
                self.forget(id);
                Err("The server did not answer in time".into())
            }
        }
    }

    fn stop(&self) {
        self.alive.store(false, Ordering::SeqCst);
        if let Ok(mut process) = self.process.lock() {
            let _ = process.start_kill();
        }
    }

    fn forget(&self, id: u64) {
        if let Ok(mut pending) = self.pending.lock() {
            pending.remove(&id);
        }
    }
}

fn failure(id: &Value, text: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": text}})
}

/// What a session's message gets as an answer; none for notifications and answers.
async fn handle(shared: &Shared, mut message: Value) -> Option<Value> {
    let id = message.get("id")?.clone();
    let method = message["method"].as_str()?.to_string();
    match method.as_str() {
        "initialize" => {
            let mut hello = shared.hello.get()?.clone();
            hello["id"] = id;
            Some(hello)
        }
        "ping" => Some(json!({"jsonrpc": "2.0", "id": id, "result": {}})),
        _ => {
            let params = message["params"].take();
            Some(match shared.call(&method, params).await {
                Ok(mut answer) => {
                    answer["id"] = id;
                    answer
                }
                Err(e) => failure(&id, &e),
            })
        }
    }
}

type Slot = Arc<tokio::sync::Mutex<Option<Arc<Shared>>>>;

struct Hub {
    runtime: tokio::runtime::Handle,
    defs: Mutex<HashMap<String, Def>>,
    running: Mutex<HashMap<String, Slot>>,
    endpoint: OnceLock<Result<(u16, String), String>>,
}

static HUB: OnceLock<Arc<Hub>> = OnceLock::new();

/// Lets the shared servers use the host's runtime.
pub fn init(runtime: tokio::runtime::Handle) {
    let _ = HUB.set(Arc::new(Hub {
        runtime,
        defs: Mutex::new(HashMap::new()),
        running: Mutex::new(HashMap::new()),
        endpoint: OnceLock::new(),
    }));
}

fn token() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

impl Hub {
    /// The port and secret of the local listener, which starts on first use and tries the port of
    /// the last run first.
    fn endpoint(self: &Arc<Self>, file: &Path) -> Result<(u16, String), String> {
        self.endpoint
            .get_or_init(|| {
                let before: Value = std::fs::read_to_string(file)
                    .ok()
                    .and_then(|t| serde_json::from_str(&t).ok())
                    .unwrap_or(Value::Null);
                let secret = match before["token"].as_str().filter(|t| t.len() >= 32) {
                    Some(t) => t.to_string(),
                    None => token()?,
                };
                let preferred = before["port"].as_u64().unwrap_or(0) as u16;
                let listener = std::net::TcpListener::bind(("127.0.0.1", preferred))
                    .or_else(|_| std::net::TcpListener::bind(("127.0.0.1", 0)))
                    .map_err(|e| e.to_string())?;
                listener.set_nonblocking(true).map_err(|e| e.to_string())?;
                let port = listener.local_addr().map_err(|e| e.to_string())?.port();
                let _ = std::fs::create_dir_all(file.parent().unwrap_or(file));
                let _ = write_private(file, &json!({"port": port, "token": secret}).to_string());
                let hub = self.clone();
                let secret_for_serve = secret.clone();
                self.runtime.spawn(async move {
                    let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
                        return;
                    };
                    while let Ok((stream, _)) = listener.accept().await {
                        let (hub, secret) = (hub.clone(), secret_for_serve.clone());
                        tokio::spawn(async move {
                            let _ = serve(hub, stream, port, &secret).await;
                        });
                    }
                });
                Ok((port, secret))
            })
            .clone()
    }

    async fn shared(&self, name: &str) -> Result<Arc<Shared>, String> {
        let slot = self
            .running
            .lock()
            .map_err(|e| e.to_string())?
            .entry(name.to_string())
            .or_default()
            .clone();
        let mut slot = slot.lock().await;
        if let Some(found) = slot.as_ref().filter(|s| s.alive.load(Ordering::SeqCst)) {
            return Ok(found.clone());
        }
        let def = self
            .defs
            .lock()
            .ok()
            .and_then(|d| d.get(name).cloned())
            .ok_or_else(|| format!("No shared server {name:?}"))?;
        let started = Shared::start(&def).await?;
        *slot = Some(started.clone());
        Ok(started)
    }
}

fn reply(status: &str, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

async fn serve(
    hub: Arc<Hub>,
    mut stream: tokio::net::TcpStream,
    port: u16,
    secret: &str,
) -> std::io::Result<()> {
    let mut data = Vec::new();
    let mut chunk = [0u8; 8192];
    let split = loop {
        if let Some(i) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if data.len() > 65536 {
            return Ok(());
        }
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(());
        }
        data.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&data[..split]).into_owned();
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, path) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    let header = |name: &str| {
        lines.clone().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case(name)
                .then(|| v.trim().to_string())
        })
    };
    let host_ok = header("host")
        .is_some_and(|h| h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}"));
    let authorized = header("authorization").is_some_and(|a| a == format!("Bearer {secret}"));
    if !host_ok || header("origin").is_some() || !authorized {
        return stream.write_all(&reply("403 Forbidden", "{}")).await;
    }
    let Some(name) = path.strip_prefix("/mcp/") else {
        return stream.write_all(&reply("404 Not Found", "{}")).await;
    };
    match method {
        "DELETE" => return stream.write_all(&reply("200 OK", "{}")).await,
        "POST" => {}
        _ => {
            return stream
                .write_all(&reply("405 Method Not Allowed", "{}"))
                .await
        }
    }
    let length: usize = header("content-length")
        .and_then(|l| l.parse().ok())
        .unwrap_or(0);
    if length > MAX_BODY {
        return stream
            .write_all(&reply("413 Payload Too Large", "{}"))
            .await;
    }
    let mut body = data[split + 4..].to_vec();
    while body.len() < length {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(());
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(length);
    let Ok(message) = serde_json::from_slice::<Value>(&body) else {
        return stream.write_all(&reply("400 Bad Request", "{}")).await;
    };
    let shared = match hub.shared(name).await {
        Ok(s) => s,
        Err(e) => {
            let id = message.get("id").cloned().unwrap_or(Value::Null);
            return stream
                .write_all(&reply("200 OK", &failure(&id, &e).to_string()))
                .await;
        }
    };
    let answer = match message {
        Value::Array(batch) => {
            let mut answers = Vec::new();
            for m in batch {
                answers.extend(handle(&shared, m).await);
            }
            (!answers.is_empty()).then(|| Value::Array(answers))
        }
        single => handle(&shared, single).await,
    };
    match answer {
        Some(answer) => {
            stream
                .write_all(&reply("200 OK", &answer.to_string()))
                .await
        }
        None => {
            stream
                .write_all(
                    b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
        }
    }
}

fn fingerprint(def: &Def) -> String {
    use sha2::{Digest, Sha256};
    let text = json!([def.command, def.args, def.env]).to_string();
    Sha256::digest(text.as_bytes())
        .iter()
        .take(4)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The entry that points a session at the shared copy of a stdio server, or `None` when the
/// server cannot be shared (it is not a stdio server, or the host does not run).
pub fn shared_entry(name: &str, server: &Value) -> Option<Value> {
    let hub = HUB.get()?;
    let mut def = def_of(server)?;
    if let Some((command, args)) = direct_launch(&def.command, &def.args, &package_roots()) {
        (def.command, def.args) = (command, args);
    }
    let key = format!("{name}-{}", fingerprint(&def));
    let (port, secret) = hub
        .endpoint(&crate::paths::data_dir().join("mcp").join("hub.json"))
        .ok()?;
    hub.defs.lock().ok()?.insert(key.clone(), def);
    Some(json!({
        "type": "http",
        "url": format!("http://127.0.0.1:{port}/mcp/{key}"),
        "headers": {"Authorization": format!("Bearer {secret}")},
    }))
}

/// The names of the stdio servers in a config's `mcpServers`, which are the ones that can be shared.
pub fn stdio_names(servers: &Value) -> Vec<String> {
    servers
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, s)| name.as_str() != "shellrunner" && is_stdio(s))
        .map(|(name, _)| name.clone())
        .collect()
}

/// A server entry for a lean config: shared when asked for and possible, else started directly.
pub fn lean_entry(name: &str, server: &Value, shared: &[String]) -> Value {
    if shared.iter().any(|s| s == name) {
        if let Some(entry) = shared_entry(name, server) {
            return entry;
        }
    }
    if is_stdio(server) {
        return direct_entry(server, &package_roots());
    }
    server.clone()
}

/// The config file a terminal's Claude is started with, when the user asked for lean terminals.
pub fn terminal_config(account: &str, shared: &[String]) -> Result<PathBuf, String> {
    let have = crate::install::shareable_mcp(account);
    let names: Vec<String> = shared
        .iter()
        .filter(|n| have.contains(n))
        .cloned()
        .collect();
    let servers = crate::install::lean_mcp_servers(account, &names, &names)?;
    let dir = crate::paths::data_dir().join("mcp");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let safe: String = account
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let file = dir.join(format!("terminal{safe}.json"));
    write_private(&file, &servers.to_string()).map_err(|e| e.to_string())?;
    Ok(file)
}

/// The `mcpServers` object of a lean config.
pub fn lean_servers(
    all: &Value,
    names: &[String],
    shared: &[String],
    own: Value,
) -> Result<Value, String> {
    let mut servers = Map::new();
    for name in std::iter::once("shellrunner").chain(names.iter().map(String::as_str)) {
        if name == "shellrunner" {
            servers.insert(
                name.into(),
                all.get(name).cloned().unwrap_or_else(|| own.clone()),
            );
            continue;
        }
        let server = all.get(name).ok_or_else(|| {
            format!("The account has no MCP server {name:?}; start_agent can take only servers of the account's own config")
        })?;
        servers.insert(name.into(), lean_entry(name, server, shared));
    }
    Ok(json!({"mcpServers": servers}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(root: &Path, name: &str, version: &str, bin: Value) -> PathBuf {
        let dir = root.join(name);
        std::fs::create_dir_all(dir.join("out")).unwrap();
        std::fs::write(dir.join("out/run.js"), "").unwrap();
        std::fs::write(
            dir.join("package.json"),
            json!({"name": name, "version": version, "bin": bin}).to_string(),
        )
        .unwrap();
        dir.join("out/run.js")
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sr-mcp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn strings(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn npx_flags_other_than_yes_stay_on_npx() {
        let root = temp("flags");
        package(&root, "pkg-a", "1.0.0", json!("out/run.js"));
        assert!(direct_launch(
            "npx",
            &strings(&["-p", "pkg-a", "pkg-b"]),
            std::slice::from_ref(&root)
        )
        .is_none());
        assert!(direct_launch(
            "npx",
            &strings(&["--package=pkg-a", "pkg-b"]),
            std::slice::from_ref(&root)
        )
        .is_none());
        assert!(direct_launch("npx", &strings(&["--yes", "pkg-a"]), &[root]).is_some());
    }

    #[test]
    fn different_definitions_of_one_name_get_different_keys() {
        let def = |token: &str| Def {
            command: "node".into(),
            args: vec![],
            env: BTreeMap::from([("TOKEN".to_string(), token.to_string())]),
        };
        assert_eq!(fingerprint(&def("a")), fingerprint(&def("a")));
        assert_ne!(fingerprint(&def("a")), fingerprint(&def("b")));
    }

    #[test]
    fn npx_becomes_node_on_the_installed_script() {
        let root = temp("npx");
        let entry = package(&root, "chrome-devtools-mcp", "1.2.3", json!("out/run.js"));
        let launch = direct_launch(
            "npx",
            &strings(&["-y", "chrome-devtools-mcp@latest", "--headless"]),
            std::slice::from_ref(&root),
        );
        assert_eq!(
            launch,
            Some((
                "node".into(),
                vec![entry.to_string_lossy().into_owned(), "--headless".into()]
            ))
        );
    }

    #[test]
    fn scoped_package_and_bin_object_are_found() {
        let root = temp("scoped");
        let entry = package(
            &root,
            "@playwright/mcp",
            "0.5.0",
            json!({"playwright-mcp": "out/run.js"}),
        );
        let launch = direct_launch("npx.cmd", &strings(&["@playwright/mcp@latest"]), &[root]);
        assert_eq!(
            launch,
            Some(("node".into(), vec![entry.to_string_lossy().into_owned()]))
        );
    }

    #[test]
    fn a_missing_package_or_other_version_stays_on_npx() {
        let root = temp("missing");
        package(&root, "tool", "1.0.0", json!("out/run.js"));
        assert!(direct_launch("npx", &strings(&["other"]), std::slice::from_ref(&root)).is_none());
        assert!(direct_launch(
            "npx",
            &strings(&["tool@2.0.0"]),
            std::slice::from_ref(&root)
        )
        .is_none());
        assert!(direct_launch(
            "npx",
            &strings(&["tool@1.0.0"]),
            std::slice::from_ref(&root)
        )
        .is_some());
        assert!(direct_launch("node", &strings(&["tool"]), &[root]).is_none());
    }

    #[test]
    fn entries_keep_their_other_fields() {
        let root = temp("entry");
        package(&root, "tool", "1.0.0", json!("out/run.js"));
        let server =
            json!({"type": "stdio", "command": "npx", "args": ["-y", "tool"], "env": {"A": "1"}});
        let out = direct_entry(&server, &[root]);
        assert_eq!(out["command"], "node");
        assert_eq!(out["env"], json!({"A": "1"}));
        let http = json!({"type": "http", "url": "https://x"});
        assert_eq!(direct_entry(&http, &[]), http);
    }

    #[test]
    fn only_stdio_servers_can_be_shared() {
        let servers = json!({
            "shellrunner": {"type": "stdio", "command": "x"},
            "a": {"command": "node", "args": []},
            "b": {"type": "http", "url": "http://x"},
        });
        assert_eq!(stdio_names(&servers), vec!["a".to_string()]);
    }

    #[test]
    fn lean_servers_name_what_is_missing() {
        let all = json!({"a": {"command": "node", "args": ["x.js"]}});
        let out = lean_servers(&all, &strings(&["a"]), &[], json!({"command": "own"})).unwrap();
        assert_eq!(out["mcpServers"]["shellrunner"]["command"], "own");
        assert_eq!(out["mcpServers"]["a"]["command"], "node");
        assert!(lean_servers(&all, &strings(&["z"]), &[], json!({})).is_err());
    }

    async fn post(port: u16, token: &str, name: &str, body: &str) -> String {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        let request = format!(
            "POST /mcp/{name} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        s.write_all(request.as_bytes()).await.unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        out
    }

    #[test]
    fn many_sessions_share_one_server_process() {
        let dir = temp("hub");
        let script = dir.join("server.js");
        std::fs::write(
            &script,
            r#"let n = 0;
require("readline").createInterface({ input: process.stdin }).on("line", (l) => {
  const m = JSON.parse(l);
  if (m.method === "initialize") console.log(JSON.stringify({ jsonrpc: "2.0", id: m.id, result: { protocolVersion: "2025-03-26", serverInfo: { name: "fake" }, capabilities: {} } }));
  else if (m.id !== undefined) console.log(JSON.stringify({ jsonrpc: "2.0", id: m.id, result: { pid: process.pid, calls: ++n } }));
});"#,
        )
        .unwrap();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let hub = Arc::new(Hub {
            runtime: runtime.handle().clone(),
            defs: Mutex::new(HashMap::new()),
            running: Mutex::new(HashMap::new()),
            endpoint: OnceLock::new(),
        });
        hub.defs.lock().unwrap().insert(
            "fake".into(),
            Def {
                command: "node".into(),
                args: vec![script.to_string_lossy().into_owned()],
                env: BTreeMap::new(),
            },
        );
        let (port, secret) = {
            let _guard = runtime.enter();
            hub.endpoint(&dir.join("hub.json")).unwrap()
        };
        runtime.block_on(async {
            let first = post(
                port,
                &secret,
                "fake",
                r#"{"jsonrpc":"2.0","id":"a","method":"initialize","params":{}}"#,
            )
            .await;
            assert!(
                first.contains(r#""id":"a""#) && first.contains("fake"),
                "{first}"
            );
            let one = post(
                port,
                &secret,
                "fake",
                r#"{"jsonrpc":"2.0","id":7,"method":"tools/list"}"#,
            )
            .await;
            let two = post(
                port,
                &secret,
                "fake",
                r#"{"jsonrpc":"2.0","id":7,"method":"tools/list"}"#,
            )
            .await;
            assert!(
                one.contains(r#""id":7"#) && one.contains(r#""calls":1"#),
                "{one}"
            );
            assert!(two.contains(r#""calls":2"#), "{two}");
            let pid = |s: &str| {
                s.split(r#""pid":"#)
                    .nth(1)
                    .unwrap()
                    .split([',', '}'])
                    .next()
                    .unwrap()
                    .to_string()
            };
            assert_eq!(pid(&one), pid(&two));
            let note = post(
                port,
                &secret,
                "fake",
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            )
            .await;
            assert!(note.starts_with("HTTP/1.1 202"), "{note}");
            let wrong = post(port, "wrong", "fake", "{}").await;
            assert!(wrong.starts_with("HTTP/1.1 403"), "{wrong}");
            let unknown = post(
                port,
                &secret,
                "nope",
                r#"{"jsonrpc":"2.0","id":1,"method":"x"}"#,
            )
            .await;
            assert!(unknown.contains("No shared server"), "{unknown}");
        });
    }
}
