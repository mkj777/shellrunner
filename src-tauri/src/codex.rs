use crate::limits::{refused, Failure, Window};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime};

use crate::bus::{self, now, Bus, Message};
use crate::settings::Settings;

pub fn homes() -> Vec<(String, PathBuf)> {
    let Some(home) = crate::paths::home() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&home) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let ok =
                name == ".codex" || name.strip_prefix(".codex-").is_some_and(|s| !s.is_empty());
            (ok && e.path().join("auth.json").is_file()).then(|| (name, e.path()))
        })
        .collect();
    out.sort_by(|a, b| {
        (a.0 != ".codex")
            .cmp(&(b.0 != ".codex"))
            .then(a.0.cmp(&b.0))
    });
    out
}

pub fn folder_for(name: &str) -> Option<String> {
    crate::accounts::slug(name).map(|s| format!(".codex-{s}"))
}

pub fn codex_exe() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["codex.exe", "codex.cmd"]
    } else {
        &["codex"]
    };
    crate::shells::first_on_path(names).or_else(|| {
        dirs::data_local_dir()
            .filter(|_| cfg!(windows) && !crate::paths::is_isolated())
            .map(|d| d.join(r"Programs\OpenAI\Codex\bin\codex.exe"))
            .filter(|p| p.is_file())
    })
}

fn resolve_home(
    settings: &Settings,
    account: Option<&str>,
) -> Result<(String, Option<PathBuf>), String> {
    let default = bus::default_account(Some("codex"));
    let Some(want) = account.map(str::trim).filter(|a| !a.is_empty()) else {
        return Ok((default.into(), None));
    };
    let all = homes();
    let name = want.to_lowercase();
    all.iter()
        .find(|(id, _)| settings.name_of(id).to_lowercase() == name)
        .or_else(|| {
            all.iter().find(|(id, _)| {
                id.eq_ignore_ascii_case(want)
                    || bus::account_name(Some(id)).eq_ignore_ascii_case(want)
            })
        })
        .map(|(id, p)| (id.clone(), (id != default).then(|| p.clone())))
        .ok_or_else(|| {
            let names: Vec<String> = all.iter().map(|(id, _)| settings.name_of(id)).collect();
            format!("No Codex account {want:?}. Accounts: {}", names.join(", "))
        })
}

fn jobs_dir() -> PathBuf {
    crate::paths::data_dir().join("codex-jobs")
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Job {
    id: String,
    folder: String,
    codex_home: Option<String>,
    started: f64,
    done: bool,
    code: Option<i32>,
    pid: Option<u32>,
}

fn job_alive(job: &Job) -> bool {
    let Some(pid) = job.pid else { return true };
    let procs = crate::processes::Processes::now();
    if procs.is_empty() {
        return true;
    }
    let wrapper = if cfg!(windows) { "cmd.exe" } else { "node" };
    procs.get(pid).is_some_and(|p| {
        let name = p.name.to_ascii_lowercase();
        name.starts_with("codex") || name == wrapper
    })
}

pub fn start_job(
    task: &str,
    folder: &Path,
    account: Option<&str>,
    model: Option<&str>,
    notify: Option<(PathBuf, String)>,
) -> Result<(String, String), String> {
    let exe = codex_exe().ok_or("The Codex CLI is not installed.")?;
    let folder = &std::path::absolute(folder).map_err(|e| e.to_string())?;
    if !folder.is_dir() {
        return Err(format!("Folder not found: {}", folder.display()));
    }
    let settings = Settings::load();
    let (account_id, codex_home) = resolve_home(&settings, account)?;
    let account_name = settings.name_of(&account_id);
    let id = format!("cx-{}", &bus::unique()[8..20]);
    let dir = jobs_dir().join(&id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let log = std::fs::File::create(dir.join("log.txt")).map_err(|e| e.to_string())?;
    let log2 = log.try_clone().map_err(|e| e.to_string())?;

    let mut cmd = crate::proc::command(&exe);
    cmd.args([
        "exec",
        "--skip-git-repo-check",
        "-s",
        "workspace-write",
        "-C",
    ])
    .arg(folder)
    .arg("-o")
    .arg(dir.join("out.md"));
    if let Some(m) = model.filter(|m| !m.trim().is_empty()) {
        cmd.args(["-m", m]);
    }
    cmd.arg("-")
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(log)
        .stderr(log2);
    match &codex_home {
        Some(h) => cmd.env("CODEX_HOME", h),
        None => cmd.env_remove("CODEX_HOME"),
    };
    cmd.env_remove("SHELLRUNNER_PANE")
        .env_remove("SHELLRUNNER_BUS");
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start Codex: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        let _ = stdin.write_all(task.as_bytes());
    }
    let job = Job {
        id: id.clone(),
        folder: folder.to_string_lossy().into_owned(),
        codex_home: codex_home
            .as_ref()
            .map(|h| h.to_string_lossy().into_owned()),
        started: now(),
        done: false,
        code: None,
        pid: Some(child.id()),
    };
    bus::write_json(&dir.join("job.json"), &job).map_err(|e| e.to_string())?;

    let job_id = id.clone();
    std::thread::spawn(move || {
        let code = child.wait().ok().and_then(|s| s.code());
        let path = dir.join("job.json");
        let mut job: Job = bus::read_json(&path).unwrap_or_default();
        job.done = true;
        job.code = code;
        let _ = bus::write_json(&path, &job);
        if let Some((bus_dir, pane)) = notify {
            let bus = Bus::new(bus_dir);
            let state = if code == Some(0) { "is done" } else { "failed" };
            let _ = bus.send(
                &pane,
                &Message {
                    from: "codex".into(),
                    from_account: Settings::load().name_of(&account_id),
                    from_folder: job.folder.clone(),
                    text: format!("Codex job {job_id} {state}. Get the result with codex_result."),
                    at: now(),
                    workspace: None,
                    computer: None,
                },
            );
        }
    });
    Ok((id, account_name))
}

fn new_images(job: &Job) -> Vec<PathBuf> {
    let base = job
        .codex_home
        .as_ref()
        .map(PathBuf::from)
        .or_else(|| crate::paths::home().map(|h| h.join(".codex")));
    let Some(base) = base else { return Vec::new() };
    let since = SystemTime::UNIX_EPOCH + Duration::from_secs_f64((job.started - 2.0).max(0.0));
    let mut out = Vec::new();
    let mut stack = vec![base.join("generated_images")];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if e
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|m| m >= since)
            {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

fn tail(text: &str, max: usize) -> &str {
    let start = text.len().saturating_sub(max);
    let start = (start..text.len())
        .find(|&i| text.is_char_boundary(i))
        .unwrap_or(text.len());
    &text[start..]
}

pub fn job_result(id: &str, wait: u64) -> Result<String, String> {
    if !id.starts_with("cx-") || !bus::valid_id(id) {
        return Err(format!("No Codex job {id:?}."));
    }
    let dir = jobs_dir().join(id);
    let deadline = now() + wait as f64;
    let job: Job = loop {
        let job: Job =
            bus::read_json(&dir.join("job.json")).ok_or(format!("No Codex job {id:?}."))?;
        if job.done || dir.join("out.md").is_file() || !job_alive(&job) || now() >= deadline {
            break job;
        }
        std::thread::sleep(Duration::from_secs(1));
    };
    let out = std::fs::read_to_string(dir.join("out.md")).unwrap_or_default();
    let log = std::fs::read_to_string(dir.join("log.txt")).unwrap_or_default();
    let mut text = String::new();
    let finished = job.done || dir.join("out.md").is_file() || !job_alive(&job);
    if !finished {
        let mins = ((now() - job.started) / 60.0).floor();
        text.push_str(&format!(
            "Codex job {id} is still running ({mins} min so far).\n"
        ));
        let t = tail(&log, 1500).trim();
        if !t.is_empty() {
            text.push_str(&format!("\nLatest output:\n{t}\n"));
        }
        return Ok(text);
    }
    text.push_str(&match (job.done, job.code) {
        (false, _) if !dir.join("out.md").is_file() => {
            format!("Codex job {id} ended without a final message.\n")
        }
        (false, _) | (true, Some(0)) => format!("Codex job {id} is done.\n"),
        (true, Some(c)) => format!("Codex job {id} failed (exit code {c}).\n"),
        (true, None) => format!("Codex job {id} was stopped.\n"),
    });
    if !out.trim().is_empty() {
        text.push_str(&format!(
            "\nFinal message:\n{}\n",
            tail(&out, 20_000).trim()
        ));
    } else {
        text.push_str(&format!("\nOutput:\n{}\n", tail(&log, 3000).trim()));
    }
    let images = new_images(&job);
    if !images.is_empty() {
        text.push_str("\nGenerated images:\n");
        for p in images {
            text.push_str(&format!("- {}\n", p.display()));
        }
    }
    Ok(text)
}

const USAGE_URL: &str = "https://chatgpt.com/backend-api/wham/usage";

pub fn iso(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn parse_window(w: &Value, now_secs: i64) -> Option<(i64, f64, Option<String>)> {
    let used = w["used_percent"].as_f64()?;
    let window = w["limit_window_seconds"].as_i64().unwrap_or(0);
    let reset = w["reset_at"]
        .as_i64()
        .or_else(|| w["reset_after_seconds"].as_i64().map(|s| now_secs + s))
        .map(iso);
    Some((window, used, reset))
}

/// Used percent and reset time of one window.
type Used = Option<(f64, Option<String>)>;

/// The windows and plan of a Codex account.
pub struct Limits {
    /// 5-hour, weekly and monthly window.
    pub windows: [Used; 3],
    pub plan: Option<String>,
    /// Whose login they were fetched with.
    pub owner: Option<String>,
}

pub fn parse_usage(v: &Value, now_secs: i64) -> Limits {
    let rl = &v["rate_limit"];
    let mut out: [Used; 3] = [None, None, None];
    for (i, key) in ["primary_window", "secondary_window"].iter().enumerate() {
        if let Some((window, used, reset)) = parse_window(&rl[*key], now_secs) {
            let slot = match window {
                0 => i,
                w if w <= 6 * 3600 => 0,
                w if w <= 8 * 86_400 => 1,
                _ => 2,
            };
            out[slot] = Some((used, reset));
        }
    }
    Limits {
        windows: out,
        plan: v["plan_type"].as_str().map(str::to_owned),
        owner: None,
    }
}

/// Whose login an `auth.json` is. A workspace has one account id for all its users, so the user in
/// the id token counts too.
fn owner_of(auth: &Value) -> Option<String> {
    use base64::Engine;
    let tokens = &auth["tokens"];
    let claims = tokens["id_token"].as_str()?.split('.').nth(1)?;
    let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(claims)
        .ok()?;
    let claims: Value = serde_json::from_slice(&claims).ok()?;
    let user = claims["https://api.openai.com/auth"]["chatgpt_user_id"].as_str()?;
    crate::accounts::owner("codex", user, tokens["account_id"].as_str()?)
}

pub fn owner(codex_home: &Path) -> Option<String> {
    let text = std::fs::read_to_string(codex_home.join("auth.json")).ok()?;
    owner_of(&serde_json::from_str(&text).ok()?)
}

fn usage_url() -> String {
    std::env::var("SHELLRUNNER_CODEX_USAGE_URL")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .unwrap_or_else(|| USAGE_URL.into())
}

/// Whether Codex could renew the login of this folder.
pub fn can_renew(codex_home: &Path) -> bool {
    let text = std::fs::read_to_string(codex_home.join("auth.json")).unwrap_or_default();
    let auth: Value = serde_json::from_str(&text).unwrap_or_default();
    let token = auth["tokens"]["refresh_token"].as_str();
    token.is_some_and(|t| !t.is_empty())
}

pub async fn fetch_usage(codex_home: &Path) -> Result<Limits, Failure> {
    let text =
        std::fs::read_to_string(codex_home.join("auth.json")).map_err(|_| "Not logged in")?;
    let auth: Value = serde_json::from_str(&text).map_err(|_| "Login unreadable")?;
    let token = auth["tokens"]["access_token"]
        .as_str()
        .ok_or("No ChatGPT login (API key only)")?;
    let mut req = reqwest::Client::new()
        .get(usage_url())
        .bearer_auth(token)
        .header("User-Agent", "shellrunner")
        .timeout(Duration::from_secs(15));
    if let Some(acc) = auth["tokens"]["account_id"].as_str() {
        req = req.header("ChatGPT-Account-Id", acc);
    }
    let resp = req.send().await.map_err(|_| Failure::Unreachable)?;
    if let Some(failure) = refused(&resp) {
        return Err(failure);
    }
    let v: Value = resp.json().await.map_err(|_| "the answer is unreadable")?;
    let now_secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Ok(Limits {
        owner: owner_of(&auth),
        ..parse_usage(&v, now_secs)
    })
}

/// The latest turn a session file tells of.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Turn {
    /// When it started, in whole seconds.
    pub started: f64,
    pub cwd: Option<String>,
    pub ended: bool,
    /// Whether it ended because the account has nothing left to use.
    pub limit: bool,
    /// Until when, if the session says so.
    pub until: Option<f64>,
    /// It ended with an error that may mean so; the limits themselves decide.
    pub maybe_limit: bool,
}

const FULL: [&str; 5] = [
    "usage_limit_exceeded",
    "api_key_spend_limit_exceeded",
    "project_spend_limit_exceeded",
    "organization_spend_limit_exceeded",
    "gateway_spend_limit_exceeded",
];

fn turn_in(lines: &str) -> Option<Turn> {
    let mut turn: Option<Turn> = None;
    let marks = [
        "\"task_started\"",
        "\"task_complete\"",
        "\"turn_aborted\"",
        "\"turn_context\"",
    ];
    for line in lines.lines() {
        if !marks.iter().any(|m| line.contains(m)) {
            continue;
        }
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let payload = &record["payload"];
        match (record["type"].as_str(), payload["type"].as_str()) {
            (Some("event_msg"), Some("task_started")) => {
                turn = Some(Turn {
                    started: payload["started_at"].as_f64().unwrap_or(0.0),
                    ..Turn::default()
                });
            }
            (Some("event_msg"), Some("task_complete")) => {
                if let Some(turn) = turn.as_mut() {
                    turn.ended = true;
                    turn.limit = payload["error"]["codex_error_info"]
                        .as_str()
                        .is_some_and(|e| FULL.contains(&e));
                }
            }
            (Some("event_msg"), Some("turn_aborted")) => {
                if let Some(turn) = turn.as_mut() {
                    turn.ended = true;
                }
            }
            (Some("turn_context"), _) => {
                if let Some(turn) = turn.as_mut() {
                    turn.cwd = payload["cwd"].as_str().map(str::to_owned);
                }
            }
            _ => {}
        }
    }
    turn
}

/// The latest turn of a session file.
pub fn last_turn(path: &Path) -> Option<Turn> {
    from_end(path, turn_in)
}

pub fn transcript_limits(path: &Path) -> Option<([Option<Window>; 3], Option<String>, f64)> {
    read_end(path, 256 * 1024, limits_in)
}

fn limits_in(lines: &str) -> Option<([Option<Window>; 3], Option<String>, f64)> {
    let mut newest = None;
    for line in lines
        .lines()
        .rev()
        .filter(|line| line.contains("\"rate_limits\""))
    {
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let payload = &record["payload"];
        let limits = &payload["rate_limits"];
        if record["type"] != "event_msg"
            || payload["type"] != "token_count"
            || !(limits["limit_id"].is_null() || limits["limit_id"] == "codex")
        {
            continue;
        }
        let Some(at) = record["timestamp"]
            .as_str()
            .and_then(crate::limits::unix_time)
        else {
            continue;
        };
        let mut windows = [None, None, None];
        for window in [&limits["primary"], &limits["secondary"]] {
            let slot = match window["window_minutes"].as_u64() {
                Some(300) => 0,
                Some(10080) => 1,
                Some(43200) => 2,
                _ => continue,
            };
            let Some(used) = window["used_percent"]
                .as_f64()
                .filter(|p| (0.0..=100.0).contains(p))
            else {
                continue;
            };
            windows[slot] = Some(Window {
                utilization: Some(used),
                resets_at: window["resets_at"].as_i64().filter(|t| *t > 0).map(iso),
            });
        }
        if windows.iter().any(Option::is_some)
            && newest.as_ref().is_none_or(|(_, _, last)| at > *last)
        {
            newest = Some((windows, limits["plan_type"].as_str().map(str::to_owned), at));
        }
    }
    newest
}

fn read_end<T>(path: &Path, most: u64, find: impl Fn(&str) -> Option<T>) -> Option<T> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut want = 256 * 1024;
    loop {
        file.seek(SeekFrom::Start(len.saturating_sub(want))).ok()?;
        let mut buf = Vec::new();
        file.by_ref().take(want).read_to_end(&mut buf).ok()?;
        let result = find(&String::from_utf8_lossy(&buf));
        if result.is_some() || want >= len.min(most) {
            return result;
        }
        want *= 4;
    }
}

/// What `find` makes of a session file, given more of its end until it finds something.
pub fn from_end(path: &Path, find: impl Fn(&str) -> Option<Turn>) -> Option<Turn> {
    read_end(path, 64 * 1024 * 1024, find)
}

/// A session a turn was found in.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub id: String,
    pub path: PathBuf,
    pub home: PathBuf,
    pub started: f64,
}

pub fn same_folder(a: &str, b: &str) -> bool {
    let norm = |p: &str| p.replace('\\', "/").trim_end_matches('/').to_lowercase();
    norm(a) == norm(b)
}

fn meta_of(path: &Path) -> Value {
    use std::io::BufRead;
    let mut first = String::new();
    if let Ok(file) = std::fs::File::open(path) {
        let _ = std::io::BufReader::new(file).read_line(&mut first);
    }
    let mut meta: Value = serde_json::from_str(&first).unwrap_or_default();
    meta["payload"].take()
}

/// Seconds a session file may be open without its time in the folder changing: Windows sets the
/// time when Codex opens a session and not again for what it adds.
const OPEN_FOR: f64 = 14.0 * 86_400.0;

/// Whether the last record of a session file is from `at` or later, as far as its end tells.
fn written_since(path: &Path, at: f64) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    const MARK: &str = "\"timestamp\":\"";
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut end = Vec::new();
    let _ = file.seek(SeekFrom::Start(len.saturating_sub(64 * 1024)));
    let _ = file.read_to_end(&mut end);
    let end = String::from_utf8_lossy(&end);
    let last = end
        .rfind(MARK)
        .and_then(|i| end[i + MARK.len()..].get(..19));
    last.is_none_or(|last| *last >= iso(at as i64)[..19])
}

/// The sessions of a terminal's Codex whose latest turn started in `cwd` at about `at`.
pub fn sessions_of_turn(homes: &[PathBuf], cwd: &str, at: f64) -> Vec<Found> {
    let opened = SystemTime::UNIX_EPOCH + Duration::from_secs_f64((at - OPEN_FOR).max(0.0));
    let mut out = Vec::new();
    for home in homes {
        let mut stack = vec![home.join("sessions")];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = e.path();
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    stack.push(path);
                    continue;
                }
                let modified = e.metadata().and_then(|m| m.modified());
                if !path.extension().is_some_and(|x| x == "jsonl")
                    || modified.is_ok_and(|m| m < opened)
                    || !written_since(&path, at - 2.0)
                {
                    continue;
                }
                let meta = meta_of(&path);
                let Some(id) = meta["id"]
                    .as_str()
                    .filter(|i| bus::valid_session_id(i) && of_a_terminal(&meta))
                else {
                    continue;
                };
                let Some(turn) = last_turn(&path) else {
                    continue;
                };
                let folder = turn.cwd.as_deref().or(meta["cwd"].as_str());
                let fits = turn.started >= at.floor() - 1.0 && turn.started <= at + TURN_WITHIN;
                if fits && folder.is_some_and(|f| same_folder(f, cwd)) {
                    out.push(Found {
                        id: id.to_string(),
                        path,
                        home: home.clone(),
                        started: turn.started,
                    });
                }
            }
        }
    }
    out
}

/// Seconds after the terminal reported a turn within which its session file notes the start.
pub const TURN_WITHIN: f64 = 30.0;

/// The one session the turn can belong to: the one known so far, else the only one no other
/// terminal has, else the only one of those that started right then. `None` if that stays open.
pub fn session_of<'a>(
    found: &'a [Found],
    known: Option<&str>,
    taken: &[String],
    at: f64,
) -> Option<&'a Found> {
    if let Some(same) = found.iter().find(|f| Some(f.id.as_str()) == known) {
        return Some(same);
    }
    let free: Vec<&Found> = found.iter().filter(|f| !taken.contains(&f.id)).collect();
    if let [only] = free[..] {
        return Some(only);
    }
    let mut close = free.into_iter().filter(|f| f.started <= at + 2.0);
    close.next().filter(|_| close.next().is_none())
}

/// Id of the newest Codex session that ran in `cwd` since `since` and no terminal has yet.
pub fn session_for(home: &Path, cwd: &str, since: f64, taken: &[String]) -> Option<String> {
    let since = SystemTime::UNIX_EPOCH + Duration::from_secs_f64(since.max(0.0));
    let mut stack = vec![home.join("sessions")];
    let mut best: Option<(SystemTime, String)> = None;
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let Ok(modified) = e.metadata().and_then(|m| m.modified()) else {
                continue;
            };
            if modified < since || best.as_ref().is_some_and(|b| b.0 >= modified) {
                continue;
            }
            let payload = meta_of(&path);
            if !of_a_terminal(&payload) {
                continue;
            }
            if !payload["cwd"].as_str().is_some_and(|c| same_folder(c, cwd)) {
                continue;
            }
            if let Some(id) = payload["id"]
                .as_str()
                .filter(|i| !taken.iter().any(|t| t == i))
            {
                best = Some((modified, id.to_string()));
            }
        }
    }
    best.map(|b| b.1)
}

/// A conversation held in a terminal. Codex notes `cli` for one, or `vscode` when it runs over its
/// shared background server; `originator` still tells the terminal from an editor or the app.
fn of_a_terminal(payload: &Value) -> bool {
    let source = &payload["source"];
    !is_review_thread(payload)
        && match source.as_str() {
            Some("cli") => true,
            Some("vscode") => payload["originator"] == "codex-tui",
            Some(_) => false,
            None => source.is_null(),
        }
}

/// A Guardian or other subagent thread.
fn is_review_thread(payload: &Value) -> bool {
    payload["parent_thread_id"].is_string()
        || payload["source"]["subagent"].is_object()
        || payload["thread_source"] == "guardian_review"
}

/// The id to resume: the parent session for a Guardian or subagent thread.
pub fn resumable(home: &Path, id: &str) -> String {
    let Some(file) = session_file(home, id) else {
        return id.to_string();
    };
    let payload = meta_of(&file);
    let parent = payload["parent_thread_id"]
        .as_str()
        .or_else(|| payload["source"]["subagent"]["thread_spawn"]["parent_thread_id"].as_str());
    match parent {
        Some(parent) if is_review_thread(&payload) => parent.to_string(),
        _ => id.to_string(),
    }
}

/// The session file of a Codex session id.
pub fn session_file(home: &Path, id: &str) -> Option<PathBuf> {
    let mut stack = vec![home.join("sessions")];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            if path.is_dir() {
                stack.push(path);
            } else if e.file_name().to_string_lossy().contains(id) {
                return Some(path);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn iso_times() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(1_765_065_600), "2025-12-07T00:00:00Z");
        assert_eq!(iso(951_782_400 + 3661), "2000-02-29T01:01:01Z");
    }

    #[test]
    fn usage_windows_by_length() {
        let v = json!({"rate_limit": {
            "primary_window": {"used_percent": 12.0, "limit_window_seconds": 18000, "reset_at": 1_765_065_600},
            "secondary_window": {"used_percent": 40, "limit_window_seconds": 604800, "reset_after_seconds": 60}
        }});
        let [five, week, month] = parse_usage(&v, 1000).windows;
        assert_eq!(month, None);
        assert_eq!(five, Some((12.0, Some("2025-12-07T00:00:00Z".into()))));
        assert_eq!(week, Some((40.0, Some(iso(1060)))));
        assert_eq!(parse_usage(&json!({}), 0).windows, [None, None, None]);
    }

    #[test]
    fn transcript_limits_use_the_newest_main_quota_with_a_known_window() {
        let event = |time: &str, limits: Value| {
            json!({"timestamp": time, "type": "event_msg", "payload": {"type": "token_count", "rate_limits": limits}}).to_string()
        };
        let latest = "2026-12-31T12:00:02Z";
        let lines = [
            event(
                latest,
                json!({"limit_id": "codex", "plan_type": "plus", "secondary": {"window_minutes": 10080, "used_percent": 42.0, "resets_at": 1_798_900_000}}),
            ),
            event(
                "2026-12-31T12:00:01Z",
                json!({"limit_id": "codex", "primary": {"window_minutes": 300, "used_percent": 15}}),
            ),
            event(
                "2026-12-31T12:00:03Z",
                json!({"limit_id": "premium", "primary": {"window_minutes": 300, "used_percent": 99}}),
            ),
            event(
                "2026-12-31T12:00:04Z",
                json!({"limit_id": "codex", "primary": {"window_minutes": 300}, "secondary": null}),
            ),
            "{".into(),
        ];
        let ([five, week, month], plan, at) = limits_in(&lines.join("\n")).unwrap();
        assert_eq!(crate::limits::unix_time(latest), Some(at));
        assert_eq!(plan.as_deref(), Some("plus"));
        assert!(five.is_none() && month.is_none());
        assert_eq!(week.unwrap().utilization, Some(42.0));
        assert!(limits_in(&lines[2..].join("\n")).is_none());
    }

    #[test]
    fn users_of_one_workspace_are_told_apart() {
        use base64::Engine;
        let of = |user: &str, account: &str| {
            let claims = json!({"https://api.openai.com/auth": {"chatgpt_user_id": user}});
            let claims =
                base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims.to_string());
            owner_of(
                &json!({"tokens": {"id_token": format!("h.{claims}.s"), "account_id": account}}),
            )
        };
        assert!(of("u1", "w1").is_some());
        assert_eq!(of("u1", "w1"), of("u1", "w1"));
        assert_ne!(of("u1", "w1"), of("u2", "w1"));
        assert_ne!(of("u1", "w1"), of("u1", "w2"));
        assert_eq!(owner_of(&json!({"tokens": {"account_id": "w1"}})), None);
        assert_eq!(owner_of(&json!({"OPENAI_API_KEY": "k"})), None);
    }

    #[test]
    fn a_free_plan_has_one_monthly_window() {
        let v = json!({"plan_type": "free", "rate_limit": {
            "primary_window": {"used_percent": 1, "limit_window_seconds": 2_592_000, "reset_after_seconds": 60},
            "secondary_window": null
        }});
        let limits = parse_usage(&v, 0);
        assert_eq!(limits.plan.as_deref(), Some("free"));
        assert_eq!(limits.windows, [None, None, Some((1.0, Some(iso(60))))]);
    }

    #[test]
    fn the_session_of_a_folder_is_found() {
        let home = std::env::temp_dir().join(format!("shellrunner-codex-{}", bus::unique()));
        let day = home.join("sessions/2026/01/02");
        std::fs::create_dir_all(&day).unwrap();
        std::fs::write(
            day.join("rollout-x-abc.jsonl"),
            r#"{"type":"session_meta","payload":{"id":"abc","cwd":"C:\\dev\\api"}}"#,
        )
        .unwrap();
        assert_eq!(
            session_for(&home, "c:/dev/api/", 0.0, &[]).as_deref(),
            Some("abc")
        );
        assert_eq!(session_for(&home, "c:/dev/web", 0.0, &[]), None);
        let taken = ["abc".to_string()];
        assert_eq!(session_for(&home, "c:/dev/api", 0.0, &taken), None);
        assert!(session_file(&home, "abc").is_some());
        let _ = std::fs::remove_dir_all(home);
    }

    const A: &str = "01a29dc2-8b3b-7572-a6e9-12fc17e9951b";
    const B: &str = "01a29dc2-8b3b-7572-a6e9-12fc17e9951c";

    fn write_session(home: &Path, id: &str, meta: Value, turns: &[Value]) -> PathBuf {
        let day = home.join("sessions/2026/01/02");
        std::fs::create_dir_all(&day).unwrap();
        let mut payload = json!({"id": id, "cwd": "C:\\dev\\api", "source": "cli"});
        for (key, value) in meta.as_object().unwrap() {
            payload[key] = value.clone();
        }
        let first = json!({"type": "session_meta", "payload": payload});
        let lines: Vec<String> = std::iter::once(&first)
            .chain(turns)
            .map(Value::to_string)
            .collect();
        let path = day.join(format!("rollout-x-{id}.jsonl"));
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        path
    }

    fn event(kind: &str, rest: Value) -> Value {
        let mut payload = rest;
        payload["type"] = json!(kind);
        json!({"type": "event_msg", "payload": payload})
    }

    fn started(at: f64) -> Value {
        event("task_started", json!({"started_at": at as i64}))
    }

    #[test]
    fn the_latest_turn_says_whether_the_limit_is_full() {
        let home = std::env::temp_dir().join(format!("shellrunner-turn-{}", bus::unique()));
        let failed = |info: Value| {
            event(
                "task_complete",
                json!({"error": {"codex_error_info": info}}),
            )
        };
        let of = |turns: &[Value]| last_turn(&write_session(&home, A, json!({}), turns));
        assert_eq!(of(&[]), None);
        let running = of(&[started(100.0)]).unwrap();
        assert!(!running.ended && !running.limit && running.started == 100.0);
        let full = of(&[started(100.0), failed(json!("usage_limit_exceeded"))]).unwrap();
        assert!(full.ended && full.limit);
        let other = of(&[started(100.0), failed(json!("server_overloaded"))]).unwrap();
        assert!(other.ended && !other.limit);
        let nested = json!({"http_connection_failed": {"http_status_code": 429}});
        assert!(!of(&[started(100.0), failed(nested)]).unwrap().limit);
        let again = of(&[
            started(100.0),
            failed(json!("usage_limit_exceeded")),
            started(200.0),
            event("turn_aborted", json!({"reason": "interrupted"})),
        ]);
        assert_eq!(again.map(|t| (t.started, t.limit)), Some((200.0, false)));
        let long = json!({"type": "response_item", "payload": {"text": "x".repeat(700_000)}});
        assert!(of(&[started(100.0), long]).is_some());
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_terminal_that_runs_over_the_shared_server_has_its_session() {
        let home = std::env::temp_dir().join(format!("shellrunner-served-{}", bus::unique()));
        let homes = [home.clone()];
        let at = now();
        let meta = |originator: &str| json!({"source": "vscode", "originator": originator});
        write_session(&home, B, meta("codex_vscode"), &[started(at)]);
        assert!(sessions_of_turn(&homes, "c:/dev/api", at).is_empty());
        assert_eq!(session_for(&home, "c:/dev/api", 0.0, &[]), None);
        write_session(&home, A, meta("codex-tui"), &[started(at)]);
        let found = sessions_of_turn(&homes, "c:/dev/api", at);
        assert_eq!(found.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), [A]);
        assert_eq!(
            session_for(&home, "c:/dev/api", 0.0, &[]).as_deref(),
            Some(A)
        );
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_turn_belongs_to_the_session_that_started_it() {
        let root = std::env::temp_dir().join(format!("shellrunner-turns-{}", bus::unique()));
        let (home, work) = (root.join(".codex"), root.join(".codex-work"));
        let homes = [home.clone(), work.clone()];
        let at = now();
        let ids = |cwd: &str, at: f64| -> Vec<String> {
            let found = sessions_of_turn(&homes, cwd, at);
            found.into_iter().map(|f| f.id).collect()
        };
        write_session(&work, A, json!({}), &[started(at)]);
        assert_eq!(ids("c:/dev/api/", at), [A]);
        assert!(ids("c:/dev/web", at).is_empty());
        assert!(ids("c:/dev/api", at - 60.0).is_empty());
        assert_eq!(sessions_of_turn(&homes, "c:/dev/api", at)[0].home, work);
        for meta in [
            json!({"source": "exec"}),
            json!({"source": {"subagent": {"other": "guardian"}}}),
            json!({"parent_thread_id": A}),
        ] {
            write_session(&home, B, meta, &[started(at)]);
            assert_eq!(ids("c:/dev/api", at), [A]);
        }
        let moved = json!({"type": "turn_context", "payload": {"cwd": "C:\\dev\\web"}});
        write_session(&home, B, json!({}), &[started(at), moved]);
        assert_eq!(ids("c:/dev/web", at), [B]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_later_turn_is_found_though_the_file_keeps_its_old_time() {
        let home = std::env::temp_dir().join(format!("shellrunner-old-{}", bus::unique()));
        let at = now();
        let turn = |at: f64| {
            let mut turn = started(at);
            turn["timestamp"] = json!(iso(at as i64));
            turn
        };
        let path = write_session(&home, A, json!({}), &[turn(at - 500.0), turn(at)]);
        let old = SystemTime::now() - Duration::from_secs(500);
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(old).unwrap();
        let homes = [home.clone()];
        assert_eq!(sessions_of_turn(&homes, "c:/dev/api", at).len(), 1);
        assert_eq!(sessions_of_turn(&homes, "c:/dev/api", at + 60.0).len(), 0);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn two_sessions_of_one_folder_are_told_apart_or_left_open() {
        let found = |id: &str, started: f64| Found {
            id: id.into(),
            path: PathBuf::new(),
            home: PathBuf::new(),
            started,
        };
        let both = [found(A, 100.0), found(B, 101.0)];
        let id = |known: Option<&str>, taken: &[String]| {
            session_of(&both, known, taken, 100.2).map(|f| f.id.clone())
        };
        assert_eq!(id(None, &[]), None);
        assert_eq!(id(Some(B), &[]).as_deref(), Some(B));
        assert_eq!(id(None, &[A.to_string()]).as_deref(), Some(B));
        let later = [found(A, 100.0), found(B, 110.0)];
        let first = session_of(&later, None, &[], 100.2);
        assert_eq!(first.map(|f| f.id.as_str()), Some(A));
        assert_eq!(session_of(&[], Some(A), &[], 100.2), None);
    }

    #[test]
    fn a_guardian_thread_is_never_the_session_to_resume() {
        let home = std::env::temp_dir().join(format!("shellrunner-guardian-{}", bus::unique()));
        let day = home.join("sessions/2026/01/02");
        std::fs::create_dir_all(&day).unwrap();
        std::fs::write(
            day.join("rollout-x-parent1.jsonl"),
            r#"{"type":"session_meta","payload":{"id":"parent1","cwd":"C:\\dev\\api"}}"#,
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(
            day.join("rollout-x-guard1.jsonl"),
            r#"{"type":"session_meta","payload":{"id":"guard1","parent_thread_id":"parent1","cwd":"C:\\dev\\api","source":{"subagent":{"other":"guardian"}},"thread_source":"guardian_review"}}"#,
        )
        .unwrap();
        assert_eq!(
            session_for(&home, "c:/dev/api", 0.0, &[]).as_deref(),
            Some("parent1")
        );
        assert_eq!(resumable(&home, "guard1"), "parent1");
        assert_eq!(resumable(&home, "parent1"), "parent1");
        std::fs::write(
            day.join("rollout-x-sub1.jsonl"),
            r#"{"type":"session_meta","payload":{"id":"sub1","cwd":"C:\\dev\\api","source":{"subagent":{"thread_spawn":{"parent_thread_id":"parent1"}}}}}"#,
        )
        .unwrap();
        assert_eq!(resumable(&home, "sub1"), "parent1");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn folders() {
        assert_eq!(folder_for("Art Work").as_deref(), Some(".codex-art-work"));
        assert_eq!(folder_for("!"), None);
    }
}
