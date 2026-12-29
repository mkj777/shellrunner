#![cfg(windows)]

use crate::common::*;
use serde_json::{json, Value};
use shellrunner_lib::proto::{open_endpoint, read_frame, write_frame, Client, Frame};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::windows::named_pipe::ServerOptions;
use tokio::sync::broadcast;
use windows_sys::Win32::Foundation::{
    CloseHandle, DuplicateHandle, DUPLICATE_CLOSE_SOURCE, DUPLICATE_SAME_ACCESS,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess, PROCESS_ALL_ACCESS};

const CHILDREN: usize = 20;

async fn keeper_client(h: &Host) -> Client {
    let endpoint = h.keeper_endpoint();
    let end = std::time::Instant::now() + PATIENCE;
    loop {
        if let Ok(c) = Client::connect(&endpoint).await {
            return c;
        }
        assert!(
            std::time::Instant::now() < end,
            "the keeper is not reachable"
        );
        pause().await;
    }
}

/// Puts the processes into a job that ends them once `owner` is gone, as Claude Code does with its
/// children.
fn end_with(owner: u32, children: &[u32]) {
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
        );
        for pid in children {
            let child = OpenProcess(PROCESS_ALL_ACCESS, 0, *pid);
            assert_ne!(AssignProcessToJobObject(job, child), 0);
            CloseHandle(child);
        }
        let owner = OpenProcess(PROCESS_ALL_ACCESS, 0, owner);
        let given = DuplicateHandle(
            GetCurrentProcess(),
            job,
            owner,
            std::ptr::null_mut(),
            0,
            0,
            DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE,
        );
        assert_ne!(given, 0);
        CloseHandle(owner);
    }
}

/// The terminals run in a keeper that a host without the shared job left behind, as after the
/// update from 0.6.1. Two workspaces have two subagents each.
#[tokio::test]
async fn a_workspace_closes_with_its_subagents_or_alone_and_all_other_terminals_run_on() {
    let mut h = Host::start();
    let mut made = Vec::new();
    {
        let mut c = h.connect().await;
        for _ in 0..6 {
            made.push(workspace(&h, &mut c).await);
        }
        c.request("host.shutdown", json!({})).await.unwrap();
    }
    let layout = h.data().join("state-dev/layout.json");
    h.wait();
    h.reboot();
    let mut saved: Value =
        serde_json::from_str(&std::fs::read_to_string(&layout).unwrap()).unwrap();
    assert_eq!(saved["workspaces"].as_array().unwrap().len(), 6);
    for (subagent, session) in [(1, 0), (2, 0), (4, 3), (5, 3)] {
        saved["workspaces"][subagent]["starter"] = json!(made[session].1);
    }
    std::fs::write(&layout, saved.to_string()).unwrap();

    let _keeper = h.keeper();
    let pids = h.work().join("children");
    let shells: Vec<u32> = {
        let mut k = keeper_client(&h).await;
        k.request("hello", json!({"host": true})).await.unwrap();
        let mut shells = Vec::new();
        for (_, tab) in &made {
            let shell = json!({"tab": tab, "cwd": h.work(), "cols": 80, "rows": 24,
                "bus": h.data().join("bus-dev"), "env": {}});
            let answer = k.request("spawn", shell).await.unwrap();
            shells.push(answer["pid"].as_u64().unwrap() as u32);
        }
        shells
    };
    // The host takes the terminals over only once the children run, so they are typed before it.
    let start = format!(
        "1..{CHILDREN} | % {{ (Start-Process ping '-n 300 127.0.0.1' -NoNewWindow -PassThru).Id }} | Set-Content '{}'\r",
        pids.display()
    );
    {
        let mut pipe = open_endpoint(&h.keeper_endpoint()).await.unwrap();
        // The console asks where the cursor is before it goes on, which a host answers.
        let there = made.iter().map(|(_, tab)| (tab, "\x1b[1;1R".to_string()));
        for (tab, data) in there.chain([(&made[0].1, start)]) {
            let typed = Frame::Output {
                tab: tab.clone(),
                data: data.into_bytes(),
            };
            write_frame(&mut pipe, &typed).await.unwrap();
        }
        let noted = || std::fs::read_to_string(&pids).unwrap_or_default();
        assert!(eventually(|| noted().lines().count() == CHILDREN).await);
    }
    let children = || -> Vec<u32> {
        let text = std::fs::read_to_string(&pids).unwrap_or_default();
        text.lines().filter_map(|l| l.trim().parse().ok()).collect()
    };
    let children = children();
    end_with(shells[0], &children);

    h.run();
    let mut c = h.connect().await;
    for ((_, tab), shell) in made.iter().zip(&shells) {
        assert_eq!(shell_pid(&mut c, tab).await, u64::from(*shell));
    }
    c.request("workspace.close", json!({"workspace": made[0].0}))
        .await
        .unwrap();
    assert!(
        eventually(|| !alive(children[0].into())).await,
        "what the closed terminal started ends"
    );
    let_pass(Duration::from_secs(2)).await;
    let s = state(&mut c).await;
    let left: Vec<bool> = made
        .iter()
        .map(|(_, tab)| !s["tabs"][tab].is_null())
        .collect();
    assert_eq!(left, [false, false, false, true, true, true]);
    for ((_, tab), shell) in made.iter().zip(&shells).skip(3) {
        assert_eq!(shell_pid(&mut c, tab).await, u64::from(*shell));
        type_line(&mut c, tab, print_mark()).await;
        expect_text(&mut c, tab, "mark-2").await;
    }

    c.request("workspace.close_alone", json!({"workspace": made[3].0}))
        .await
        .unwrap();
    let s = state(&mut c).await;
    assert!(s["tabs"][&made[3].1].is_null());
    for ((ws, tab), shell) in made.iter().zip(&shells).skip(4) {
        assert_eq!(shell_pid(&mut c, tab).await, u64::from(*shell));
        let all = s["workspaces"].as_array().unwrap();
        let own = all.iter().find(|w| w["id"] == ws.as_str()).unwrap();
        assert!(own["parent"].is_null());
        assert_eq!(own["opened"], true, "it stands among the tasks");
    }
}

#[derive(Clone, Copy, Debug)]
enum Fault {
    /// The connection is gone.
    Cut,
    /// The host gets something it cannot read, while what it writes still arrives.
    Garbled,
}

/// Stands between a host and the keeper of another folder, so that a test can break the connection.
struct Between {
    fault: broadcast::Sender<Fault>,
    /// How long the next connection waits, in milliseconds.
    delay: Arc<AtomicU64>,
}

impl Between {
    fn new(h: &Host, keeper: &Host) -> Between {
        let (from, to) = (h.keeper_endpoint(), keeper.keeper_endpoint());
        let (fault, _) = broadcast::channel(4);
        let delay = Arc::new(AtomicU64::new(0));
        let (faults, wait) = (fault.clone(), delay.clone());
        let mut server = ServerOptions::new().create(&from).unwrap();
        tokio::spawn(async move {
            loop {
                server.connect().await.unwrap();
                let next = ServerOptions::new().create(&from).unwrap();
                let host = std::mem::replace(&mut server, next);
                let (to, faults, wait) = (to.clone(), faults.subscribe(), wait.clone());
                tokio::spawn(async move {
                    let wait = wait.load(Ordering::SeqCst);
                    let_pass(Duration::from_millis(wait)).await;
                    Between::carry(host, &to, faults).await;
                });
            }
        });
        Between { fault, delay }
    }

    async fn carry(
        host: tokio::net::windows::named_pipe::NamedPipeServer,
        to: &str,
        mut faults: broadcast::Receiver<Fault>,
    ) {
        let Ok(keeper) = open_endpoint(to).await else {
            return;
        };
        let (mut from_host, mut to_host) = tokio::io::split(host);
        let (mut from_keeper, mut to_keeper) = tokio::io::split(keeper);
        let (tx, mut frames) = tokio::sync::mpsc::unbounded_channel();
        let up = tokio::spawn(async move {
            let _ = tokio::io::copy(&mut from_host, &mut to_keeper).await;
        });
        let down = tokio::spawn(async move {
            while let Ok(frame) = read_frame(&mut from_keeper).await {
                let _ = tx.send(frame);
            }
        });
        loop {
            tokio::select! {
                frame = frames.recv() => match frame {
                    Some(frame) if write_frame(&mut to_host, &frame).await.is_ok() => {}
                    _ => break,
                },
                Ok(fault) = faults.recv() => match fault {
                    Fault::Cut => break,
                    Fault::Garbled => {
                        let _ = to_host.write_all(&[1, 0, 0, 0, 9]).await;
                        let _ = to_host.flush().await;
                    }
                },
            }
        }
        up.abort();
        down.abort();
    }
}

async fn comes_back_after(fault: Fault) {
    let k = Host::dirs();
    let _keeper = k.keeper();
    keeper_client(&k).await;
    let mut h = Host::dirs();
    let between = Between::new(&h, &k);
    h.run();
    let mut c = h.connect().await;
    let mut tabs = Vec::new();
    for _ in 0..2 {
        let (_, tab) = workspace(&h, &mut c).await;
        type_line(&mut c, &tab, set_kept()).await;
        let pid = shell_pid(&mut c, &tab).await;
        tabs.push((tab, pid));
    }
    let shown = &tabs[0].0;
    c.request("term.attach", json!({"tab": shown}))
        .await
        .unwrap();
    let line = "echo \"while-$(1)-away\"; Start-Sleep 1; echo \"while-$(1+1)-away\"";
    type_line(&mut c, shown, line).await;
    expect_text(&mut c, shown, "while-1-away").await;

    between.delay.store(2000, Ordering::SeqCst);
    between.fault.send(fault).unwrap();
    // What it printed while the keeper was away shows once the host is connected again.
    expect_text(&mut c, shown, "while-2-away").await;
    let s = state(&mut c).await;
    for (tab, pid) in &tabs {
        assert!(!s["tabs"][tab].is_null(), "the workspace stays");
        assert_eq!(shell_pid(&mut c, tab).await, *pid, "the same shell");
        type_line(&mut c, tab, show_kept()).await;
        expect_text(&mut c, tab, "got=kept-value").await;
    }
    let missed = expect_text(&mut c, shown, "while-2-away").await;
    assert_eq!(missed.matches("while-2-away").count(), 1, "{missed}");
    let sent = String::from_utf8_lossy(&c.output[shown]).into_owned();
    assert!(sent.contains("while-2-away"), "the window gets it too");

    type_line(&mut c, &tabs[1].0, "exit").await;
    until(&mut c, "a shell that ends closes its tab", |s| {
        s["tabs"][&tabs[1].0].is_null()
    })
    .await;
}

#[tokio::test]
async fn terminals_come_back_when_the_keeper_was_out_of_reach() {
    comes_back_after(Fault::Cut).await;
}

#[tokio::test]
async fn terminals_come_back_when_the_keeper_sent_something_unreadable() {
    comes_back_after(Fault::Garbled).await;
}

#[tokio::test]
async fn workspaces_stay_when_the_keeper_ends() {
    let mut h = Host::dirs();
    h.claude_account(".claude");
    h.fake_claude();
    let keeper = h.keeper();
    keeper_client(&h).await;
    h.run();
    let mut c = h.connect().await;
    let (_, shell) = workspace(&h, &mut c).await;
    let (_, agent) = workspace(&h, &mut c).await;
    type_line(&mut c, &agent, "claude").await;
    expect_box_after(&mut c, &agent, "FAKE CLAUDE READY").await;
    until(&mut c, "the agent is known", |s| {
        s["tabs"][&agent]["agent"] == "claude"
    })
    .await;
    let before = shell_pid(&mut c, &shell).await;
    drop(keeper);

    until(&mut c, "the shell started again", |s| {
        !s["tabs"][&shell].is_null()
    })
    .await;
    expect_text(&mut c, &shell, "> ").await;
    let end = std::time::Instant::now() + PATIENCE;
    loop {
        let status = c.request("background.status", json!({})).await.unwrap();
        let held = status["keeper"]["terminals"].as_array();
        let new = |t: &Value| t["tab"] == shell.as_str() && t["pid"] != before;
        if held.is_some_and(|all| all.iter().any(new)) {
            break;
        }
        assert!(
            std::time::Instant::now() < end,
            "the same shell: {status:#}"
        );
        pause().await;
    }
    type_line(&mut c, &shell, print_mark()).await;
    expect_text(&mut c, &shell, "mark-2").await;

    c.request("focus", json!({"tab": agent})).await.unwrap();
    expect_text(&mut c, &agent, "FAKE CLAUDE READY").await;
    assert!(h
        .claude_calls()
        .iter()
        .any(|call| call["args"].to_string().contains("--resume")));
}
