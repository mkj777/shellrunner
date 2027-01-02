mod agents;
#[cfg(test)]
mod antigravity_flow;
mod asleep;
mod brief;
mod calls;
mod chat_runs;
mod chats;
mod checks;
mod clis;
mod close;
#[cfg(test)]
mod codex_flow;
mod companions;
mod conflicts;
#[cfg(test)]
mod conflicts_flow;
mod context;
mod desktop;
mod feed;
mod github;
mod group;
mod guide;
mod handoff;
mod inbox;
#[cfg(test)]
mod order_flow;
mod others;
mod own_work;
mod peers;
mod providers;
#[cfg(test)]
mod providers_flow;
mod pull_requests;
mod queue;
mod reconnect;
pub(crate) use others::valid_model;
pub(crate) use peers::system_name;
pub(crate) use providers::UNKNOWN_THERE;
mod remote;
mod reports;
mod requests;
mod resets;
mod rework;
#[cfg(test)]
mod rework_flow;
mod rights;
mod server;
mod starts;
#[cfg(test)]
mod starts_flow;
mod switch;
mod sync;
mod takeover;
mod task_close;
mod task_helper;
mod task_issues;
mod task_say;
mod task_steer;
pub(crate) mod tasks;
mod title;
mod usage;
mod voice;
mod waiting;
mod work;
mod work_github;

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

use crate::accounts::Account;
use crate::bus::{self, Bus};
use crate::input::Input;
use crate::keeper::Pty;
use crate::model::{self, Kind, Layout, Tab};
use crate::proto::Frame;
use crate::screen::{Screen, Signal};
use crate::settings::Settings;
use crate::term::{PtyEvent, Spawn};
use title::Sign;
use usage::Asked;

const COLS: u16 = 80;
const ROWS: u16 = 24;
const TICK: Duration = Duration::from_millis(100);
/// Seconds within which close requests of one caller become one question.
const CLOSE_BATCH: f64 = 10.0;

pub enum Msg {
    Connect {
        client: u64,
        out: UnboundedSender<Frame>,
        remote: bool,
        /// The process at the other end of a local connection.
        pid: Option<u32>,
    },
    Disconnect(u64),
    Request {
        client: u64,
        message: Value,
    },
    Pty {
        tab: String,
        event: PtyEvent,
    },
    Run(Box<dyn FnOnce(&mut Core) + Send>),
}

struct Client {
    out: UnboundedSender<Frame>,
    remote: bool,
    pid: Option<u32>,
    greeted: bool,
    device: Option<String>,
    /// What a device that says who it is has to sign.
    nonce: Option<String>,
    attached: HashSet<String>,
    focus: Option<String>,
    chats: Vec<Watched>,
    /// The list of the work it last got, while it shows that.
    work: Option<String>,
    /// Whether a local connection is shellrunner's own window, once asked.
    app: Option<bool>,
    /// The screens it watches. Such a connection gets nothing else.
    feed: Option<feed::Feed>,
}

/// A conversation a client reads and what it last got of it.
struct Watched {
    tab: String,
    /// Whether it is shown beside the one the client reads otherwise.
    beside: bool,
    seen: String,
    /// Whether the client shows text while it is being written.
    live: bool,
}

/// Tells a client the size of a terminal it shows, in order with its output.
fn resized(tab: &str, cols: u16, rows: u16) -> Frame {
    Frame::Json(json!({"event": "resized", "data": {"tab": tab, "cols": cols, "rows": rows}}))
}

struct Term {
    pty: Option<Pty>,
    screen: Screen,
    /// The end of the output the screen has seen.
    tail: Vec<u8>,
    input: Input,
    ready: bool,
    /// What the title says, and since when.
    sign: Sign,
    sign_at: f64,
    /// Whether a Claude showed itself in the title since the last prompt of the shell.
    shown: bool,
    /// When the shell came back after such a Claude, until the next one shows itself.
    shell_at: Option<f64>,
    reports: reports::Reports,
    status: String,
    status_at: f64,
    waiting: bool,
    started: f64,
    /// Its agent was started on what it was handed and has given no sign yet.
    starting: bool,
    /// That start hangs: it waits for the user until the agent begins.
    hangs: bool,
    /// How often the shell showed its prompt.
    prompts: u32,
    exit_at: Option<f64>,
    agent_ends_at: Option<f64>,
    resume: bool,
    enters: Vec<f64>,
    /// Lines to type at the given time, each followed by Enter.
    typed: Vec<(f64, String)>,
    /// Slash commands to type once the running turn has ended.
    later: Vec<String>,
    sleep_asked: Option<f64>,
    handover: Option<agents::Handover>,
    /// The client that gave the terminal its size.
    driver: Option<u64>,
    resizes: u64,
    /// The size changed hands since the last redraw.
    taken_over: bool,
    #[cfg(test)]
    written: std::cell::RefCell<String>,
    still: title::Still,
    voice: voice::Talk,
}

impl Term {
    fn new() -> Term {
        Term {
            pty: None,
            screen: Screen::local(COLS, ROWS),
            tail: Vec::new(),
            input: Input::default(),
            ready: false,
            sign: Sign::None,
            sign_at: 0.0,
            shown: false,
            shell_at: None,
            still: Default::default(),
            voice: Default::default(),
            reports: Default::default(),
            status: String::new(),
            status_at: 0.0,
            waiting: false,
            started: bus::now(),
            starting: false,
            hangs: false,
            prompts: 0,
            exit_at: None,
            agent_ends_at: None,
            resume: false,
            enters: Vec::new(),
            typed: Vec::new(),
            later: Vec::new(),
            sleep_asked: None,
            handover: None,
            driver: None,
            resizes: 0,
            taken_over: false,
            #[cfg(test)]
            written: Default::default(),
        }
    }

    fn write(&self, data: &str) {
        #[cfg(test)]
        self.written.borrow_mut().push_str(data);
        if let Some(pty) = &self.pty {
            pty.write(data.as_bytes());
        }
    }

    /// Whether text of the user waits to be sent. Agents without hooks also keep prompts in a queue
    /// of their own and show them above their input.
    fn unsent(&self, no_hooks: bool) -> bool {
        if !no_hooks {
            return self.input.has_draft();
        }
        let queued = self.screen.screen_text().lines().any(|l| {
            let head = l.trim_start().trim_start_matches("• ");
            head.starts_with("Queued follow-up inputs")
                || head.starts_with("Messages to be submitted")
                || head.starts_with("▸ ") && head.contains("to send immediately")
                || head.contains("Press up to edit queued messages")
        });
        let typed = self.screen.input_empty().map(|empty| !empty);
        queued || typed.unwrap_or(self.input.has_draft())
    }

    fn switching(&self) -> bool {
        self.handover
            .as_ref()
            .is_some_and(|h| h.switching_to().is_some())
    }

    /// Whether its agent works. The title only counts where the program does not report itself.
    fn works(&self) -> bool {
        self.sign == Sign::Works && self.reports.app().is_none() || self.status == "working"
    }

    fn busy(&self) -> bool {
        self.works() || self.status == "asking"
    }
}

pub struct Core {
    tx: Sender<Msg>,
    runtime: tokio::runtime::Handle,
    layout: Layout,
    settings: Settings,
    terms: HashMap<String, Term>,
    clients: HashMap<u64, Client>,
    accounts: Vec<Account>,
    usage: usage::Limits,
    clis: clis::Clis,
    contexts: context::Contexts,
    guide: guide::Guide,
    exhausted: HashMap<String, f64>,
    remote: remote::Remote,
    devices: group::Devices,
    peers: HashMap<String, peers::Peer>,
    /// Computers to report as connected once they are.
    announced: HashSet<String>,
    sync: sync::Syncing,
    bus: Bus,
    home: String,
    state_dirty: bool,
    recent: Vec<crate::recent::Entry>,
    #[cfg(windows)]
    awake: Option<crate::sleep::Hold>,
    /// The folder noted last and when.
    noted: (String, f64),
    peers_dirty: bool,
    save_at: Option<Instant>,
    ticks: u64,
    set_up: Vec<(String, bool)>,
    stop: bool,
    /// When the host was asked to end, so that the answer gets out first.
    stop_at: Option<Instant>,
    /// Ends the terminals and the keeper too.
    quit_all: bool,
    since: f64,
    idle_since: Option<Instant>,
    tasks: tasks::Book,
    watch: pull_requests::Watch,
    /// The order in which conflicts are solved.
    line: conflicts::Line,
    queue: queue::Queue,
    /// The open pull requests of the user, with or without an agent here.
    all: waiting::All,
    /// The ready pull requests that are watched for red checks and conflicts, by link.
    checks: checks::Book,
    /// When messages were last handed to a Claude's inbox socket, by terminal.
    posted: HashMap<String, f64>,
    /// When agents wrote to each other, by sender and receiver.
    sent: HashMap<(String, String), Vec<f64>>,
    /// The terminals the keeper held when the host started.
    held: HashMap<String, bool>,
    keeper_error: Option<String>,
    /// The keeper hangs: its terminals may still run, so nothing counts as ended until it answers.
    stuck: bool,
    /// When to try next to reach the keeper after the connection broke.
    reconnect_at: f64,
    /// The screens the last host left.
    screens: HashMap<String, handoff::Saved>,
    /// Agents that are not running; they are resumed when somebody needs them.
    asleep: HashSet<String>,
    /// Agents that go on once their limit has reset.
    resets: resets::Resets,
    /// Messages for woken agents that wait until the agent is up: tab, event, give up at.
    held_events: Vec<(String, Value, f64)>,
    /// When another agent asked to close a tab and who asked, by tab; kept while the tab sleeps.
    close_asked: HashMap<String, (f64, String)>,
    /// The account another agent asked to move a tab to, by tab; kept while the tab sleeps.
    switch_asked: HashMap<String, String>,
    /// Tool calls Claude Code holds until the user answers.
    calls: Vec<calls::Call>,
    companions: crate::companions::Companions,
    /// Messages from chats whose agents cannot take them yet, by terminal.
    outbox: HashMap<String, std::collections::VecDeque<chats::Outgoing>>,
    mode_wishes: HashMap<String, chat_runs::ModeWish>,
    /// The accounts whose programs said that they have no voice conversations, and when.
    voiceless: HashMap<String, f64>,
    work: work::Work,
    /// The chats whose text is followed while it is being written, and when it last changed.
    writing: HashMap<String, Option<std::time::SystemTime>>,
    /// Chats that are started anew with what the user chose, once they rest.
    restarts: HashSet<String>,
}

fn state_file(name: &str) -> PathBuf {
    crate::paths::state_dir().join(name)
}

impl Core {
    fn new(tx: Sender<Msg>, runtime: tokio::runtime::Handle) -> Core {
        let mut layout: Layout = bus::read_json(&state_file("layout.json")).unwrap_or_default();
        layout.repair();
        for tab in layout.tabs.values_mut() {
            if tab.agent.is_none() && tab.started_by.is_none() {
                tab.account = bus::default_account(None).into();
            }
        }
        // Tabs from before work was noted: an agent's transcript says when it last ran.
        for tab in layout.tabs.values_mut().filter(|t| t.used.is_none()) {
            let transcript = tab.agent.as_ref().and_then(|a| a.transcript.as_deref());
            tab.used = transcript
                .and_then(|path| std::fs::metadata(path).ok()?.modified().ok())
                .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|since| since.as_secs_f64());
        }
        let bus = Bus::new(crate::paths::bus_dir());
        let resets = resets::Resets::load(&bus);
        Core {
            tx,
            runtime,
            layout,
            settings: Settings::load(),
            recent: bus::read_json(&state_file("recent.json")).unwrap_or_default(),
            #[cfg(windows)]
            awake: None,
            noted: Default::default(),
            terms: HashMap::new(),
            clients: HashMap::new(),
            accounts: crate::accounts::list(),
            usage: usage::Limits::load(),
            clis: Default::default(),
            contexts: Default::default(),
            guide: guide::Guide::load(),
            exhausted: resets.full(bus::now()),
            resets,
            remote: Default::default(),
            bus,
            home: dirs::home_dir()
                .map(|h| h.to_string_lossy().into_owned())
                .unwrap_or_default(),
            state_dirty: false,
            peers_dirty: false,
            save_at: None,
            ticks: 0,
            set_up: Vec::new(),
            devices: group::Devices::load(),
            peers: HashMap::new(),
            announced: HashSet::new(),
            sync: Default::default(),
            stop: false,
            stop_at: None,
            quit_all: false,
            since: bus::now(),
            idle_since: None,
            tasks: tasks::Book::load(),
            watch: Default::default(),
            line: Default::default(),
            queue: Default::default(),
            all: Default::default(),
            checks: checks::load(),
            posted: HashMap::new(),
            sent: HashMap::new(),
            held: HashMap::new(),
            keeper_error: None,
            stuck: false,
            reconnect_at: 0.0,
            screens: handoff::take(),
            asleep: HashSet::new(),
            held_events: Vec::new(),
            close_asked: HashMap::new(),
            switch_asked: HashMap::new(),
            calls: Vec::new(),
            companions: companions::load(),
            outbox: HashMap::new(),
            mode_wishes: HashMap::new(),
            voiceless: HashMap::new(),
            restarts: HashSet::new(),
            writing: HashMap::new(),
            work: work::Work::default(),
        }
    }

    fn start(&mut self) {
        self.recall_starters();
        self.forget_chef();
        self.bus.clean(Duration::from_secs(3 * 86_400));
        self.bus.clear_passes();
        match crate::keeper::connect(&self.runtime).and_then(|_| crate::keeper::held()) {
            Ok(held) => self.held = held,
            Err(e) => self.keeper_failed(e),
        }
        self.open_missing();
        if !self.stuck {
            let limit = self.cpu_limit();
            self.limit_terminals(limit);
        }
        if self.settings.consented {
            self.set_up = crate::install::signature();
            std::thread::spawn({
                let allow = self.settings.allow_tools;
                move || {
                    for line in crate::install::install(allow) {
                        crate::log::note(&line);
                    }
                }
            });
        }
        self.keep_desktop();
        self.apply_autostart();
        self.apply_awake();
        if self.settings.remote {
            self.start_remote();
        }
        self.link_members();
    }

    fn apply_awake(&mut self) {
        #[cfg(windows)]
        {
            self.awake = self.settings.awake.then(crate::sleep::hold);
        }
    }

    fn cpu_limit(&self) -> crate::cpu::Limit {
        self.settings.cpu_limit(crate::cpu::threads())
    }

    /// Sets the CPU limit on what already runs in the terminals; `before` is the one it had.
    fn limit_terminals(&self, before: crate::cpu::Limit) {
        let shells: Vec<u32> = self
            .terms
            .values()
            .filter_map(|t| t.pty.as_ref()?.pid)
            .collect();
        crate::cpu::change(crate::keeper::pid(), &shells, before, self.cpu_limit());
    }

    /// Sets the CPU limit again on a terminal whose shell now surely runs.
    fn limit_started(&self, tab: &str) {
        let term = self.terms.get(tab);
        if let Some(shell) = term.and_then(|t| t.pty.as_ref()?.pid) {
            let limit = self.cpu_limit();
            crate::cpu::change(None, &[shell], limit, limit);
        }
    }

    fn apply_autostart(&self) {
        let program = crate::spawn::host_path();
        if let Err(e) = crate::autostart::set(&program, self.settings.autostart) {
            crate::log::note(&format!("autostart: {e}"));
        }
    }

    /// Spawns the shell of a terminal tab.
    fn open_term(&mut self, id: &str, resume: bool) {
        let Some(tab) = self.layout.tabs.get(id) else {
            return;
        };
        let account = tab
            .agent
            .as_ref()
            .filter(|a| a.kind == "claude")
            .map(|a| a.config_dir.clone())
            .unwrap_or_else(|| self.config_dir(&tab.account));
        let cwd = crate::term::start_folder(&tab.cwd);
        let held = self.held.remove(id);
        if held == Some(true) && self.adopt_term(id) {
            return;
        }
        if crate::keeper::is_silent() {
            return self.keeper_failed(crate::keeper::SILENT.into());
        }
        if held.is_some() {
            if let Ok(link) = crate::keeper::link() {
                let _ = link.request("kill", json!({"tab": id}));
            }
        }
        let mut term = Term::new();
        term.resume = resume;
        if let Some(mut stale) = self.bus.pane(id) {
            stale.status = "ended".into();
            stale.at = bus::now();
            let _ = self.bus.save_pane(&stale);
            term.status = stale.status;
            term.status_at = stale.at;
        }
        let mut env: Vec<(String, String)> = if self.settings.lean_mcp {
            let account = self.layout.tabs.get(id).map(|t| t.account.clone());
            account
                .filter(|a| !a.is_empty() && bus::kind_of(a) == "claude")
                .and_then(|a| crate::mcp::terminal_config(&a, &self.settings.shared_mcp).ok())
                .map(|file| {
                    (
                        "SHELLRUNNER_MCP_CONFIG".to_string(),
                        file.to_string_lossy().into_owned(),
                    )
                })
                .into_iter()
                .collect()
        } else {
            Vec::new()
        };
        env.push((
            "SHELLRUNNER_HELPER".into(),
            crate::install::helper_path().to_string_lossy().into_owned(),
        ));
        if self.settings.consented {
            let dirs = crate::install::plugin_dirs();
            env.extend(dirs.map(|dirs| ("CLAUDE_CODE_PLUGIN_DIRS".into(), dirs)));
        }
        let spawned = Pty::spawn(
            &Spawn {
                cwd: &cwd,
                cols: COLS,
                rows: ROWS,
                config_dir: account.as_deref().map(std::path::Path::new),
                pane: id,
                bus: &self.bus.dir,
                env: &env,
            },
            self.listener(id),
        );
        match spawned {
            Ok(pty) => {
                if let Some(shell) = pty.pid {
                    crate::cpu::begin(crate::keeper::pid(), shell, self.cpu_limit());
                }
                term.pty = Some(pty);
            }
            Err(e) if e == crate::keeper::SILENT => return self.keeper_failed(e),
            Err(e) => {
                term.screen
                    .feed(format!("\r\n\x1b[31m{e}\x1b[0m\r\n").as_bytes());
            }
        }
        self.terms.insert(id.to_string(), term);
        self.state_dirty = true;
    }

    /// Hands what a terminal does to the core.
    fn listener(&self, id: &str) -> impl Fn(PtyEvent) + Send + Sync + 'static {
        let (events, tab) = (self.tx.clone(), id.to_string());
        move |event| {
            let _ = events.send(Msg::Pty {
                tab: tab.clone(),
                event,
            });
        }
    }

    /// Takes over a terminal that kept running while the host was away.
    fn adopt_term(&mut self, id: &str) -> bool {
        let Ok((pty, held)) = Pty::adopt(id, self.listener(id)) else {
            return false;
        };
        if !held.alive {
            return false;
        }
        let mut term = Term::new();
        term.ready = true;
        let saved = self.screens.remove(id);
        if let Some(saved) = &saved {
            term.reports = saved.reports.clone();
            term.shell_at = saved.shell_at;
        }
        let restored = saved.and_then(|s| s.restore(&held.replay));
        // Nobody has answered what a program asked after the last host ended, or right at the end.
        let unanswered = restored.is_some() || handoff::ends_with_question(&held.replay);
        let signals = match restored {
            Some((screen, signals)) => {
                term.screen = screen;
                term.screen.resize(held.cols, held.rows);
                signals
            }
            None => {
                term.screen = Screen::local(held.cols, held.rows);
                term.screen.feed(&held.replay)
            }
        };
        handoff::remember(&mut term.tail, &held.replay);
        let replies = term.screen.take_replies();
        if unanswered && !replies.is_empty() {
            pty.write(&replies);
        }
        term.pty = Some(pty);
        let full_screen = term.screen.alternate();
        self.terms.insert(id.to_string(), term);
        self.replayed(id, signals);
        if full_screen {
            self.nudge(id, held.cols, held.rows);
        }
        self.state_dirty = true;
        true
    }

    /// Takes from replayed output only what still holds: folder, title and progress.
    fn replayed(&mut self, id: &str, signals: Vec<Signal>) {
        for signal in signals {
            if matches!(
                signal,
                Signal::Cwd(_) | Signal::Title(_) | Signal::Report(_)
            ) {
                self.signal(id, signal);
            }
        }
    }

    /// Makes a full-screen program draw itself again by resizing its terminal one row and back.
    fn nudge(&mut self, id: &str, cols: u16, rows: u16) {
        let Some(term) = self.terms.get_mut(id) else {
            return;
        };
        let Some(pty) = term.pty.as_ref() else {
            return;
        };
        pty.resize(cols, rows.saturating_sub(1).max(2));
        let (tx, tab) = (self.tx.clone(), id.to_string());
        self.runtime.spawn(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                if let Some(pty) = core.terms.get(&tab).and_then(|t| t.pty.as_ref()) {
                    pty.resize(cols, rows);
                }
            })));
        });
    }

    /// Remembers a folder as worked in; the home folder is where every terminal starts anyway.
    fn note_folder(&self, cwd: String) {
        if cwd.is_empty() || crate::model::folder_name(&cwd, &self.home) == "~" {
            return;
        }
        let (tx, home, now) = (self.tx.clone(), self.home.clone(), bus::now());
        std::thread::spawn(move || {
            let Some(entry) = crate::recent::look(&cwd, &home, now) else {
                return;
            };
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                crate::recent::record(&mut core.recent, entry);
                let _ = bus::write_json(&state_file("recent.json"), &core.recent);
            })));
        });
    }

    /// Before anything was noted, the folders of the open terminals are what was worked in; a list
    /// of an earlier version is tidied, off the host's loop as it reads every folder.
    fn seed_recent(&self) {
        if self.recent.is_empty() {
            for tab in self.layout.tabs.values() {
                self.note_folder(tab.cwd.clone());
            }
            return;
        }
        let (tx, home, old) = (self.tx.clone(), self.home.clone(), self.recent.clone());
        let started = bus::now();
        std::thread::spawn(move || {
            let mut list = crate::recent::tidy(&old, &home);
            let _ = tx.send(Msg::Run(Box::new(move |core| {
                let newer = core.recent.iter().filter(|e| e.last_used >= started);
                for entry in newer.rev().cloned() {
                    crate::recent::record(&mut list, entry);
                }
                core.recent = list;
                let _ = bus::write_json(&state_file("recent.json"), &core.recent);
            })));
        });
    }

    /// The `CLAUDE_CONFIG_DIR` of an account; none for the default one.
    fn config_dir(&self, account: &str) -> Option<String> {
        if account.is_empty() || bus::kind_of(account) != "claude" {
            return None;
        }
        let dir = crate::paths::home()?.join(account);
        let default = dirs::home_dir().map(|h| h.join(".claude"));
        (Some(&dir) != default.as_ref()).then(|| dir.to_string_lossy().into_owned())
    }

    fn default_account(&self) -> String {
        self.accounts
            .iter()
            .find(|a| a.kind == "claude")
            .map(|a| a.id.clone())
            .unwrap_or_default()
    }

    fn refresh_accounts(&mut self) {
        let found = crate::accounts::list();
        let changed = found.len() != self.accounts.len()
            || found.iter().zip(&self.accounts).any(|(a, b)| {
                a.id != b.id || a.subscription != b.subscription || a.owner != b.owner
            });
        let logged_in = found.iter().any(|a| {
            a.owner.is_some()
                && !self
                    .accounts
                    .iter()
                    .any(|b| b.id == a.id && b.owner == a.owner)
        });
        if changed {
            let new: Vec<String> = found
                .iter()
                .filter(|a| !self.accounts.iter().any(|b| b.id == a.id))
                .map(|a| a.id.clone())
                .collect();
            self.accounts = found;
            self.state_dirty = true;
            for id in new {
                self.fetch(&id, Asked::ByUser);
            }
        }
        self.forget_other_logins();
        if logged_in {
            self.sync_limits(self.online_links());
        }
    }

    /// Sets up accounts that appeared since the start and retries folders that were in use.
    fn keep_accounts_set_up(&mut self) {
        if !self.settings.consented {
            return;
        }
        let signature = crate::install::signature();
        let changed = signature != self.set_up;
        if !changed && !(self.ticks.is_multiple_of(90) && crate::install::unshared()) {
            return;
        }
        self.set_up = signature;
        let allow = self.settings.allow_tools;
        std::thread::spawn(move || {
            let log = if changed {
                crate::install::keep_up(allow)
            } else {
                crate::install::share_again()
            };
            for line in log {
                crate::log::note(&line);
            }
        });
    }

    fn sync_live(&self) {
        let panes: Vec<String> = self.terms.keys().cloned().collect();
        let pids: HashMap<String, u32> = self
            .terms
            .iter()
            .filter_map(|(id, t)| Some((id.clone(), t.pty.as_ref()?.pid?)))
            .collect();
        let _ = self.bus.set_pids(&pids);
        let _ = self.bus.set_live(&panes);
        let mut asleep: Vec<String> = self.asleep.iter().cloned().collect();
        asleep.sort();
        let _ = self.bus.set_asleep(&asleep);
        self.sync_names();
    }

    fn sync_names(&self) {
        let mut names = HashMap::new();
        for w in &self.layout.workspaces {
            let workspace = self.layout.workspace_name(w, &self.home);
            for tab in self.layout.tabs_of(&w.id) {
                let Some(t) = self.layout.tabs.get(&tab) else {
                    continue;
                };
                names.insert(
                    tab.clone(),
                    bus::PaneName {
                        workspace: workspace.clone(),
                        tab: self.layout.label(&tab, &self.home),
                        cwd: t.cwd.clone(),
                    },
                );
            }
        }
        if names != self.bus.names() {
            let _ = self.bus.set_names(&names);
        }
    }

    fn changed(&mut self) {
        self.layout.gather();
        self.state_dirty = true;
        self.save_at
            .get_or_insert_with(|| Instant::now() + Duration::from_millis(300));
    }

    fn save(&mut self) {
        self.save_at = None;
        let _ = bus::write_json(&state_file("layout.json"), &self.layout);
        self.sync_names();
    }

    fn save_settings(&mut self) {
        let _ = bus::write_json(&state_file("settings.json"), &self.settings);
        self.state_dirty = true;
    }

    /// Takes a tab out of the layout and ends its shell.
    fn drop_tab(&mut self, id: &str) {
        self.close_asked.remove(id);
        self.switch_asked.remove(id);
        self.keep_conversation(id);
        self.drop_calls(id);
        self.task_agent_gone(id);
        providers::forget(id);
        self.layout.remove_tab(id, &self.home);
        self.forget_term(id);
        self.changed();
    }

    fn forget_term(&mut self, id: &str) {
        if self.asleep.remove(id) {
            self.sync_live();
        }
        if let Some(mut term) = self.terms.remove(id) {
            if let Some(pty) = term.pty.as_mut() {
                pty.kill();
            }
            self.sync_live();
        }
        for c in self.clients.values_mut() {
            c.attached.remove(id);
        }
    }

    fn send(&self, client: u64, message: Value) {
        if let Some(c) = self.clients.get(&client) {
            let _ = c.out.send(Frame::Json(message));
        }
    }

    /// The state; windows of this computer also see devices and other computers.
    fn state_for(&self, remote: bool) -> Value {
        let mut state = self.snapshot();
        if remote {
            state["group"] = self.devices.group.roster();
        } else {
            state["members"] = self.members();
            state["clis"] = json!(self.clis.found);
            self.add_peers(&mut state);
            state["sync"] = self.sync_state();
        }
        state
    }

    fn send_state(&self, to_devices: bool) {
        for remote in [false, true].into_iter().take(1 + usize::from(to_devices)) {
            let to: Vec<&Client> = self
                .clients
                .values()
                .filter(|c| c.greeted && c.remote == remote && c.feed.is_none())
                .collect();
            if to.is_empty() {
                continue;
            }
            let state = json!({"event": "state", "data": self.state_for(remote)});
            let frame = Frame::Json(state);
            for c in to {
                let _ = c.out.send(frame.clone());
            }
        }
    }

    /// An event for every connected window and phone.
    fn event(&self, name: &str, data: Value) {
        let frame = Frame::Json(json!({"event": name, "data": data}));
        let to = |c: &&Client| c.greeted && c.feed.is_none();
        for c in self.clients.values().filter(to) {
            let _ = c.out.send(frame.clone());
        }
    }

    fn notify(&self, tab: Option<&str>, title: &str, body: &str) {
        self.event(
            "notify",
            json!({"tab": tab, "title": title, "body": body, "always": true}),
        );
    }

    fn watched(&self, tab: &str) -> bool {
        self.clients
            .values()
            .any(|c| c.focus.as_deref() == Some(tab))
    }

    /// What the user calls the session in `tab`: its workspace, or its companion in the chat view.
    fn workspace_name_of(&self, tab: &str) -> Option<String> {
        if let Some(c) = self
            .companions
            .of_tab(tab)
            .filter(|_| self.settings.chat_view)
        {
            return Some(c.name.clone());
        }
        let (ws, _) = self.layout.place_of(tab)?;
        let w = self.layout.workspace(&ws)?;
        Some(self.layout.workspace_name(w, &self.home))
    }

    /// Marks a terminal as waiting for the user, unless it is being looked at.
    fn mark(&mut self, tab: &str, title: Option<&str>, body: &str) {
        if self.watched(tab) {
            return;
        }
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        if term.waiting {
            return;
        }
        term.waiting = true;
        self.state_dirty = true;
        let name = title
            .map(str::to_owned)
            .or_else(|| self.workspace_name_of(tab))
            .unwrap_or_else(|| "shellrunner".into());
        self.event("notify", json!({"tab": tab, "title": name, "body": body}));
    }

    fn worked(&mut self, tab: &str, now: f64) {
        if self.layout.tabs.get_mut(tab).is_some_and(|t| t.touch(now)) {
            self.state_dirty = true;
            self.save();
        }
    }

    fn seen(&mut self, tab: &str) {
        if let Some(term) = self.terms.get_mut(tab) {
            if term.waiting {
                term.waiting = false;
                self.state_dirty = true;
            }
        }
    }

    /// Gives a terminal the size of the computer that uses it. A `claim` is
    /// someone working in it; without one only the last such client may resize.
    fn resize(&mut self, client: u64, tab: &str, cols: u16, rows: u16, claim: bool) -> bool {
        let Some(term) = self.terms.get_mut(tab) else {
            return false;
        };
        if !claim && term.driver.is_some_and(|d| d != client) {
            return true;
        }
        let new_driver = claim && term.driver != Some(client);
        if claim {
            term.driver = Some(client);
        }
        if term.screen.size() == (cols, rows) {
            return true;
        }
        term.screen.resize(cols, rows);
        if let Some(pty) = &term.pty {
            pty.resize(cols, rows);
        }
        term.taken_over |= new_driver;
        term.resizes += 1;
        let nth = term.resizes;
        self.state_dirty = true;
        let event = resized(tab, cols, rows);
        for c in self.clients.values() {
            if c.attached.contains(tab) {
                let _ = c.out.send(event.clone());
            }
        }
        let (tx, tab) = (self.tx.clone(), tab.to_string());
        self.runtime.spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            let _ = tx.send(Msg::Run(Box::new(move |core| core.redraw(&tab, nth))));
        });
        true
    }

    /// Draws the terminal anew once its size rests: for those who only watch,
    /// and after a takeover also for the one who took it over.
    fn redraw(&mut self, tab: &str, nth: u64) {
        let Some(term) = self.terms.get_mut(tab).filter(|t| t.resizes == nth) else {
            return;
        };
        let everyone = std::mem::take(&mut term.taken_over);
        let frame = Frame::Output {
            tab: tab.to_string(),
            data: term.screen.snapshot(),
        };
        for (id, c) in &self.clients {
            if c.attached.contains(tab) && (everyone || term.driver != Some(*id)) {
                let _ = c.out.send(frame.clone());
            }
        }
    }

    fn stop_driving(&mut self, client: u64, tab: Option<&str>) {
        for (id, term) in self.terms.iter_mut() {
            if term.driver == Some(client) && tab.is_none_or(|t| t == id) {
                term.driver = None;
            }
        }
    }

    fn output(&mut self, tab: &str, data: &[u8]) {
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        let signals = term.screen.feed(data);
        term.voice.look = true;
        handoff::remember(&mut term.tail, data);
        let replies = term.screen.take_replies();
        if let Some(pty) = term.pty.as_ref().filter(|_| !replies.is_empty()) {
            pty.write(&replies);
        }
        let frame = Frame::Output {
            tab: tab.to_string(),
            data: data.to_vec(),
        };
        for c in self.clients.values() {
            if c.attached.contains(tab) {
                let _ = c.out.send(frame.clone());
            }
        }
        for signal in signals {
            self.signal(tab, signal);
        }
    }

    fn signal(&mut self, tab: &str, signal: Signal) {
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        match signal {
            Signal::Cwd(cwd) => {
                let first = !std::mem::replace(&mut term.ready, true);
                term.prompts += 1;
                if let Some(handover) = term.handover.as_mut() {
                    handover.shell_returned();
                }
                let now = bus::now();
                if std::mem::take(&mut term.shown) {
                    term.shell_at = Some(now);
                }
                if term.sign != Sign::None {
                    term.sign = Sign::None;
                    self.state_dirty = true;
                }
                if self.noted.0 != cwd || now - self.noted.1 > 60.0 {
                    self.noted = (cwd.clone(), now);
                    self.note_folder(cwd.clone());
                }

                if self.layout.tabs.get(tab).is_some_and(|t| t.cwd != cwd) {
                    if let Some(t) = self.layout.tabs.get_mut(tab) {
                        t.cwd = cwd;
                    }
                    self.changed();
                }
                if first {
                    if cfg!(unix) {
                        self.limit_started(tab);
                    }
                    self.resume(tab);
                }
            }
            Signal::Title(raw) => {
                let was = std::mem::replace(&mut term.sign, Sign::of(&raw));
                let flipped = was != term.sign;
                if flipped {
                    term.sign_at = bus::now();
                }
                if term.sign != Sign::None {
                    term.shown = true;
                    term.shell_at = None;
                }
                let done = was == Sign::Works
                    && flipped
                    && term.status.is_empty()
                    && term.reports.app().is_none();
                let title = model::clean_title(&raw);
                if self.layout.tabs.get(tab).is_some_and(|t| t.title != title) {
                    if let Some(t) = self.layout.tabs.get_mut(tab) {
                        t.title = title;
                    }
                    self.changed();
                }
                if flipped {
                    self.state_dirty = true;
                }
                if done {
                    self.mark(tab, None, "Claude is done");
                }
            }
            Signal::Report(report) => {
                term.reports.take(&report, bus::now());
                self.state_dirty = true;
            }
            Signal::Bell => self.mark(tab, None, "A terminal needs an answer"),
            Signal::Notify { title, body } => self.mark(
                tab,
                title.as_deref(),
                body.as_deref().unwrap_or("A terminal needs an answer"),
            ),
        }
    }

    fn exited(&mut self, tab: &str, code: Option<u32>) {
        const LOGOFF: [u32; 2] = [0xC000_013A, 0x4001_0004];
        if code.is_some_and(|c| LOGOFF.contains(&c)) {
            return;
        }
        if let Some(term) = self.terms.get_mut(tab) {
            term.exit_at = Some(bus::now() + 0.5);
        }
    }

    fn type_queued(&mut self, tab: &str, now: f64) {
        let pane = self.bus.pane(tab);
        let goes_on = self.told_to_go_on(tab);
        let Some(term) = self.terms.get_mut(tab) else {
            return;
        };
        let no_hooks = bus::no_hooks(pane.as_ref().and_then(|p| p.kind.as_deref()));
        // What waits for such an agent goes along to the one that takes over.
        let kept = no_hooks && term.handover.is_some();
        if let Some(next) = term.input.waiting().filter(|q| q.wake || !kept) {
            let ended = pane.as_ref().is_none_or(|p| {
                p.status == "ended"
                    || !next.wake && !no_hooks && p.kind.as_deref() != Some("opencode")
            });
            if ended || (next.wake && !self.bus.has_messages(tab)) {
                term.input.discard();
            } else {
                let asks = no_hooks && pane.as_ref().is_some_and(|p| p.status == "asking");
                let free = !next.wake && !asks
                    || pane.as_ref().is_some_and(|p| {
                        let rests = p.status == "idle" || p.status == "limit" && goes_on;
                        rests && term.handover.is_none()
                    });
                let free = free && !term.starting;
                let boxed = crate::input::needs_box(
                    next.wake,
                    pane.as_ref().and_then(|p| p.kind.as_deref()),
                );
                let empty = match term.screen.input_empty() {
                    None if boxed => Some(false),
                    shown => shown,
                };
                if free && term.input.ready(now, empty).is_some() {
                    if let Some(line) = term.input.take(now, boxed, no_hooks) {
                        term.write(&line);
                    }
                }
            }
        }
        if term
            .input
            .enter_due(now, term.screen.input_empty().is_some())
        {
            term.write("\r");
        }
        let shown = term.screen.input_empty();
        if term.input.enter_again(now, shown) {
            term.write("\r");
        }
        let mut gap = 0.0;
        let ready: Vec<String> = term
            .typed
            .iter()
            .filter(|(at, _)| *at <= now)
            .map(|(_, text)| text.clone())
            .collect();
        term.typed.retain(|(at, _)| *at > now);
        for text in ready {
            term.write(&text);
            gap += 0.5;
            term.enters.push(now + gap);
        }
        let due = term.enters.iter().filter(|at| **at <= now).count();
        term.enters.retain(|at| *at > now);
        for _ in 0..due {
            term.write("\r");
        }
    }

    /// Whether anything still needs this host: a window, a phone, a terminal, a group,
    /// remote control or start at login.
    fn needed(&self) -> Option<&'static str> {
        if !self.clients.is_empty() {
            Some("a window or device is connected")
        } else if !self.terms.is_empty() {
            Some("terminals are running")
        } else if !self.asleep.is_empty() {
            Some("agents are asleep and can be messaged")
        } else if self.settings.remote {
            Some("remote control is on")
        } else if !self.devices.group.me.is_empty() {
            Some("this computer is in a group")
        } else if self.settings.autostart && !crate::paths::is_isolated() {
            Some("start at login is on")
        } else if self.settings.start_issues > 0 {
            Some("issues start by themselves")
        } else {
            None
        }
    }

    fn tick(&mut self) {
        self.ticks += 1;
        let now = bus::now();
        if self.needed().is_some() {
            self.idle_since = None;
        } else {
            let since = *self.idle_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_secs(crate::paths::idle_secs()) {
                self.stop = true;
            }
        }
        if self.stop_at.is_some_and(|at| Instant::now() >= at) {
            self.stop = true;
        }
        self.watch_keeper(now);
        if self.stuck {
            return self.tick_stuck();
        }
        let tabs: Vec<String> = self.terms.keys().cloned().collect();
        for tab in &tabs {
            self.type_queued(tab, now);
            self.step_handover(tab, now);
            if self
                .terms
                .get(tab)
                .is_some_and(|t| t.exit_at.is_some_and(|at| now >= at))
            {
                self.drop_tab(tab);
            }
        }
        self.bus_events();
        self.deliver_held();
        if self.ticks.is_multiple_of(10) {
            self.watch_calls();
            self.look_for_clis(now);
            self.watch_guide(now);
        }
        if self.ticks.is_multiple_of(5) {
            self.close_finished_tasks();
            self.watch_stays();
            self.tidy_worktrees(now);
        }
        if self.ticks.is_multiple_of(10) {
            self.watch_resets(now);
            self.watch_pull_requests(now);
            self.watch_queue(now);
            self.watch_rework(now);
            self.watch_waiting(now);
            self.watch_work(now);
        }
        if self.ticks % context::EVERY == 3 {
            self.watch_contexts();
        }
        if self.ticks.is_multiple_of(50) {
            self.deliver_helper_results();
            self.watch_helpers();
        }
        if self.ticks.is_multiple_of(600) {
            self.sleep_idle(now);
        }
        if self.ticks.is_multiple_of(4) {
            self.watch_agents(now);
            self.check_posted(bus::now());
            let working: Vec<String> = self
                .terms
                .iter()
                .filter(|(_, t)| t.works())
                .map(|(tab, _)| tab.clone())
                .collect();
            for tab in working {
                self.worked(&tab, now);
            }
        }
        if self.ticks.is_multiple_of(3) {
            self.push_live();
        }
        if self.ticks.is_multiple_of(5) {
            self.keep_companions();
            self.follow_modes();
            self.follow_voices();
            self.restart_chats();
            self.send_outbox();
            self.push_chats();
        }
        if self.ticks.is_multiple_of(20) {
            self.bus.scan_agents();
            self.find_sessions();
        }
        if self.ticks.is_multiple_of(30) {
            self.refresh_accounts();
            self.keep_accounts_set_up();
        }
        if self.ticks.is_multiple_of(sync::EVERY) {
            self.sync_now(None);
        }
        if self.ticks % 150 == 2 {
            self.keep_desktop();
        }
        if self.ticks % usage::every() == 1 {
            self.refresh_limits();
        }
        self.notice_resets(now);
        if self.ticks.is_multiple_of(300) {
            self.retry_remote();
            self.state_dirty = true;
        }
        self.tell_changes();
    }

    /// Saves and sends what changed.
    fn tell_changes(&mut self) {
        if self.save_at.is_some_and(|at| Instant::now() >= at) {
            self.save();
        }
        self.state_dirty |= crate::repo::changed();
        let dirty = self.state_dirty || self.peers_dirty;
        if dirty && self.clients.values().any(|c| c.greeted) {
            self.peers_dirty = false;
            let to_devices = std::mem::take(&mut self.state_dirty);
            self.send_state(to_devices);
        }
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Connect {
                client,
                out,
                remote,
                pid,
            } => {
                self.clients.insert(
                    client,
                    Client {
                        out,
                        remote,
                        pid,
                        greeted: false,
                        device: None,
                        nonce: None,
                        attached: HashSet::new(),
                        focus: None,
                        chats: Vec::new(),
                        work: None,
                        app: None,
                        feed: None,
                    },
                );
            }
            Msg::Disconnect(client) => {
                self.leave_peers(client);
                self.stop_driving(client, None);
                if let Some(c) = self.clients.remove(&client) {
                    if let Some(id) = c.device {
                        self.seen_member(&id);
                    }
                }
            }
            Msg::Request { client, message } => self.request(client, message),
            Msg::Pty { tab, event } => match event {
                PtyEvent::Data(data) => self.output(&tab, &data),
                PtyEvent::Exit(code) => self.exited(&tab, code),
            },
            Msg::Run(f) => f(self),
        }
    }

    fn run(mut self, rx: Receiver<Msg>) {
        let began = Instant::now();
        self.start();
        crate::log::note(&format!(
            "is ready after {} ms, {} terminals, {} agents asleep",
            began.elapsed().as_millis(),
            self.terms.len(),
            self.asleep.len()
        ));
        let mut next = Instant::now() + TICK;
        while !self.stop {
            match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(msg) => self.handle(msg),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if Instant::now() >= next {
                let began = Instant::now();
                self.tick();
                crate::log::slow("a round of the host", began);
                next = Instant::now() + TICK;
            }
        }
        self.save();
        crate::log::note(if self.quit_all {
            "ends and ends the terminals too"
        } else {
            "ends, the terminals stay"
        });
        if self.quit_all {
            crate::keeper::quit();
        } else {
            self.leave_screens();
        }
    }
}

/// Runs the session host until it is told to stop.
pub fn run() -> i32 {
    crate::cpu::unhinder();
    crate::log::open("host");
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            crate::log::note(&format!("{e}"));
            return 1;
        }
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let listener = {
        let _guard = runtime.enter();
        // The host before this one may still be on its way out.
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            match server::bind(&crate::paths::endpoint()) {
                Err(_) if Instant::now() < until => std::thread::sleep(TICK),
                bound => break bound,
            }
        }
    };
    let listener = match listener {
        Ok(l) => l,
        Err(e) => {
            crate::log::note(&e.to_string());
            return 1;
        }
    };
    runtime.spawn(server::serve(listener, tx.clone()));
    let handle = runtime.handle().clone();
    crate::mcp::init(handle.clone());
    crate::ending::with_owner({
        let tx = tx.clone();
        move || {
            let _ = tx.send(Msg::Run(Box::new(|core| {
                core.quit_all = true;
                core.stop = true;
            })));
        }
    });
    let core = Core::new(tx, handle);
    core.seed_recent();
    core.run(rx);
    0
}
