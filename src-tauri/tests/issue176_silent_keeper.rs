mod common;

use common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::Client;
use std::time::{Duration, Instant};

/// Stops a process where it is, so that it still has its pipe or socket but answers nobody.
#[cfg(windows)]
fn halt(pid: u64, on: bool) {
    let call = if on {
        "NtSuspendProcess"
    } else {
        "NtResumeProcess"
    };
    let script = format!(
        "Add-Type -Namespace N -Name T -MemberDefinition '[DllImport(\"ntdll.dll\")] public static extern int {call}(IntPtr h);'; \
         exit [N.T]::{call}((Get-Process -Id {pid}).Handle)"
    );
    let done = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .status()
        .unwrap();
    assert!(done.success());
}

#[cfg(unix)]
fn halt(pid: u64, on: bool) {
    let signal = if on { "-STOP" } else { "-CONT" };
    let done = std::process::Command::new("kill")
        .args([signal, &pid.to_string()])
        .status()
        .unwrap();
    assert!(done.success());
}

/// Lets a keeper that was halted go on when the test ends, so that its host can end it. Halt it only
/// after its host ended: Unix ends a halted process whose parent goes.
struct Halted(u64);

impl Halted {
    fn new(pid: u64) -> Halted {
        halt(pid, true);
        Halted(pid)
    }
}

impl Drop for Halted {
    fn drop(&mut self) {
        if alive(self.0) {
            halt(self.0, false);
        }
    }
}

async fn keeper_pid(c: &mut Client) -> u64 {
    let status = c.request("background.status", json!({})).await.unwrap();
    status["keeper"]["pid"].as_u64().unwrap()
}

async fn marked(h: &Host, c: &mut Client) -> (String, u64) {
    let (_, tab) = workspace(h, c).await;
    type_line(c, &tab, print_mark()).await;
    expect_text(c, &tab, "mark-2").await;
    let pid = shell_pid(c, &tab).await;
    (tab, pid)
}

#[tokio::test]
async fn a_new_host_says_that_the_keeper_hangs_and_takes_the_terminals_back_later() {
    let mut h = Host::start();
    let mut c = h.connect().await;
    let (tab, pid) = marked(&h, &mut c).await;
    let keeper = keeper_pid(&mut c).await;
    drop(c);
    h.kill();
    let keeper = Halted::new(keeper);

    h.run();
    let began = Instant::now();
    let mut c = h.connect().await;
    let shown = state(&mut c).await;
    assert!(
        began.elapsed() < Duration::from_secs(12),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(shown["stuck"], true, "{shown:#}");
    assert!(!shown["tabs"][&tab].is_null(), "the layout is there");
    let info = c.request("host.info", json!({})).await.unwrap();
    assert_eq!(info["stuck"], true, "a quit has to ask");
    assert!(alive(keeper.0) && alive(pid), "nothing is ended");

    drop(keeper);
    until(&mut c, "the keeper is back", |s| s["stuck"] == false).await;
    assert_eq!(shell_pid(&mut c, &tab).await, pid, "the same shell");
    expect_text(&mut c, &tab, "mark-2").await;
    type_line(&mut c, &tab, "echo again-$(1+1)").await;
    let log = std::fs::read_to_string(h.data().join("logs-dev/host.log")).unwrap();
    assert!(
        log.contains("does not answer") && log.contains("answers again"),
        "{log}"
    );
    assert!(!log.contains("mark-2"), "no output in the log");
}

#[tokio::test]
async fn a_keeper_that_starts_to_hang_is_noticed_and_loses_nothing() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (tab, pid) = marked(&h, &mut c).await;
    let keeper = Halted::new(keeper_pid(&mut c).await);
    until(&mut c, "the window hears of it", |s| s["stuck"] == true).await;
    let asked = Instant::now();
    state(&mut c).await;
    assert!(asked.elapsed() < Duration::from_secs(1), "the host goes on");
    drop(keeper);
    until(&mut c, "the keeper is back", |s| s["stuck"] == false).await;
    assert_eq!(shell_pid(&mut c, &tab).await, pid, "the same shell");
}

#[tokio::test]
async fn restarting_everything_ends_a_keeper_that_hangs() {
    let mut h = Host::start();
    let mut c = h.connect().await;
    let (tab, _) = marked(&h, &mut c).await;
    let keeper = keeper_pid(&mut c).await;
    drop(c);
    h.kill();
    let keeper = Halted::new(keeper);
    h.run();
    let mut c = h.connect().await;
    until(&mut c, "it hangs", |s| s["stuck"] == true).await;
    let _ = c.request("background.quit", json!({})).await;
    assert!(eventually(15, || !alive(keeper.0)).await, "the keeper ends");
    drop(c);
    h.kill();

    h.run();
    let mut c = h.connect().await;
    let s = state(&mut c).await;
    assert_eq!(s["stuck"], false);
    assert!(!s["tabs"][&tab].is_null(), "the layout is kept");
    type_line(&mut c, &tab, print_mark()).await;
    expect_text(&mut c, &tab, "mark-2").await;
}

async fn spawn(h: &Host, keeper: &mut Client, tab: &str) {
    let env: serde_json::Map<String, Value> = std::env::vars()
        .chain([("SHELLRUNNER_NO_PROFILE".into(), "1".into())])
        .map(|(k, v)| (k, json!(v)))
        .collect();
    let new = json!({"tab": tab, "cwd": h.work(), "cols": 80, "rows": 24,
        "bus": h.data().join("bus-dev"), "env": env});
    keeper.request("spawn", new).await.unwrap();
}

/// A Windows console waits at its start for the answer where the cursor is, and until then it leaves
/// every new size in a pipe that is full at some point.
#[tokio::test]
async fn a_terminal_that_takes_no_sizes_does_not_hold_up_the_others() {
    let h = Host::dirs();
    let _running = h.keeper();
    let endpoint = h.keeper_endpoint();
    let mut connected = None;
    for _ in 0..200 {
        connected = Client::connect(&endpoint).await.ok();
        if connected.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let mut k = connected.expect("the keeper answers");
    k.request("hello", json!({"host": true})).await.unwrap();
    spawn(&h, &mut k, "a").await;
    spawn(&h, &mut k, "b").await;
    for n in 0..1500 {
        let size = json!({"tab": "b", "cols": 80 + n % 40, "rows": 24});
        let answer = tokio::time::timeout(Duration::from_secs(5), k.request("resize", size));
        assert!(answer.await.is_ok(), "the keeper hangs after {n} sizes");
    }
    for (method, params) in [
        ("attach", json!({"tab": "a"})),
        ("kill", json!({"tab": "b"})),
        ("list", json!({})),
        ("quit", json!({})),
    ] {
        let answer = tokio::time::timeout(Duration::from_secs(5), k.request(method, params));
        answer
            .await
            .unwrap_or_else(|_| panic!("no answer to {method}"))
            .unwrap();
    }
}

/// The host ended between the question and its answer.
#[tokio::test]
async fn a_new_host_answers_what_a_terminal_asked_when_nobody_was_there() {
    let mut h = Host::start();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    let layout = h.data().join("state-dev/layout.json");
    let saved = || std::fs::read_to_string(&layout).is_ok_and(|l| l.contains(&tab));
    assert!(eventually(10, saved).await, "the layout is saved");
    drop(c);
    h.kill();
    let mut k = Client::connect(&h.keeper_endpoint()).await.unwrap();
    k.request("kill", json!({"tab": tab})).await.unwrap();
    spawn(&h, &mut k, &tab).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    drop(k);
    h.run();
    let mut c = h.connect().await;
    type_line(&mut c, &tab, print_mark()).await;
    expect_text(&mut c, &tab, "mark-2").await;
}
