#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;
use shellrunner_lib::proto::Client;
use std::process::Command;

fn nice(pid: u64) -> i32 {
    let out = Command::new("ps")
        .args(["-o", "nice=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("process {pid} is gone"))
}

/// Starts a program that starts another one in a new terminal; returns shell and that process.
async fn terminal(h: &Host, c: &mut Client, name: &str) -> (u64, u64) {
    let made = c
        .request("workspace.create", json!({"cwd": h.work()}))
        .await
        .unwrap();
    let tab = made["tab"].as_str().unwrap().to_string();
    let line =
        format!("/bin/sh -c 'sleep 120 & echo $! > {name}.tmp; mv {name}.tmp {name}.pid; wait'");
    type_line(c, &tab, &line).await;
    let file = h.work().join(format!("{name}.pid"));
    assert!(
        eventually(60, || file.exists()).await,
        "{name} did not start"
    );
    let child = std::fs::read_to_string(file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    (shell_pid(c, &tab).await, child)
}

async fn lowered(own: i32, pids: &[u64]) {
    let all = || pids.iter().all(|pid| nice(*pid) == own.max(10));
    assert!(
        eventually(20, all).await,
        "the test has {own}, shell and child have {:?}",
        pids.iter().map(|pid| nice(*pid)).collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn terminals_run_with_a_lower_priority_and_the_host_does_not() {
    let own = nice(u64::from(std::process::id()));
    let h = Host::start();
    let mut c = h.connect().await;
    let (shell, child) = terminal(&h, &mut c, "limited").await;
    lowered(own, &[shell, child]).await;
    let status = c.request("background.status", json!({})).await.unwrap();
    for part in ["host", "keeper"] {
        assert_eq!(nice(status[part]["pid"].as_u64().unwrap()), own, "{part}");
    }

    c.request("settings.set", json!({"cpuLimit": false}))
        .await
        .unwrap();
    let (shell, child) = terminal(&h, &mut c, "free").await;
    assert_eq!((nice(shell), nice(child)), (own, own));

    c.request("settings.set", json!({"cpuLimit": true}))
        .await
        .unwrap();
    lowered(own, &[shell, child]).await;
}

#[tokio::test]
async fn diagnosis() {
    let mut said = vec![format!("own {}", nice(u64::from(std::process::id())))];
    for round in 0..4 {
        let h = Host::start();
        let mut c = h.connect().await;
        for _ in 0..3 {
            let made = c
                .request("workspace.create", json!({"cwd": h.work()}))
                .await
                .unwrap();
            let shell = shell_pid(&mut c, made["tab"].as_str().unwrap()).await;
            let first = nice(shell);
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            said.push(format!(
                "{round}: shell {shell} first {first} later {}",
                nice(shell)
            ));
        }
        said.push(h.log());
    }
    panic!("DIAG\n{}\nENDDIAG", said.join("\n"));
}
