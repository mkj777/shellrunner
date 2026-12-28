#![cfg(windows)]

use crate::common::*;
use serde_json::{json, Value};

/// Writes what the OpenCode plugin of a terminal writes.
fn report(h: &Host, tab: &str, pid: u64, session: Option<&str>, status: &str) {
    let dir = h.data().join("bus-dev").join("panes");
    std::fs::create_dir_all(&dir).unwrap();
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    let state = json!({"pane": tab, "kind": "opencode", "pid": pid, "session_id": session,
        "cwd": h.work(), "status": status, "at": at});
    std::fs::write(dir.join(format!("{tab}.json")), state.to_string()).unwrap();
}

#[tokio::test]
async fn a_working_opencode_is_shown_guarded_and_marked_when_done() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (id, tab) = workspace(&h, &mut c).await;
    let (_, _other) = workspace(&h, &mut c).await;
    let pid = shell_pid(&mut c, &tab).await;

    report(
        &h,
        &tab,
        pid,
        Some("ses_d9107e516ffeQxXw4oYR7zoHHq"),
        "working",
    );
    until(&mut c, "working", |s| {
        s["tabs"][&tab]["agent"] == "opencode" && s["tabs"][&tab]["busy"] == true
    })
    .await;
    let err = c
        .request("tab.close", json!({"tab": tab}))
        .await
        .unwrap_err();
    assert!(err.starts_with("agent_running"), "{err}");

    report(
        &h,
        &tab,
        pid,
        Some("ses_d9107e516ffeQxXw4oYR7zoHHq"),
        "asking",
    );
    until(&mut c, "asked", |s| ws(s, &id)["waiting"] == 1).await;

    c.request("focus", json!({"tab": tab})).await.unwrap();
    until(&mut c, "seen", |s| ws(s, &id)["waiting"] == 0).await;
    c.request("focus", json!({"tab": null})).await.unwrap();

    report(
        &h,
        &tab,
        pid,
        Some("ses_d9107e516ffeQxXw4oYR7zoHHq"),
        "idle",
    );
    until(&mut c, "done and marked", |s| {
        s["tabs"][&tab]["busy"] == false && ws(s, &id)["waiting"] == 1
    })
    .await;
    c.request("tab.close", json!({"tab": tab})).await.unwrap();
}

#[tokio::test]
async fn an_opencode_that_is_gone_is_forgotten() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    let pid = shell_pid(&mut c, &tab).await;
    report(
        &h,
        &tab,
        pid,
        Some("ses_d9107e516ffeQxXw4oYR7zoHHq"),
        "working",
    );
    until(&mut c, "working", |s| s["tabs"][&tab]["busy"] == true).await;
    report(
        &h,
        &tab,
        4_000_000_000,
        Some("ses_d9107e516ffeQxXw4oYR7zoHHq"),
        "working",
    );
    until(&mut c, "forgotten", |s| {
        s["tabs"][&tab]["agent"] == Value::Null && s["tabs"][&tab]["busy"] == false
    })
    .await;
}

#[tokio::test]
async fn opencode_resumes_its_session_after_a_restart() {
    let mut h = Host::dirs();
    let log = h.home().join("opencode.log");
    std::fs::write(
        h.bin().join("opencode.cmd"),
        format!("@echo %*>>\"{}\"\r\n", log.display()),
    )
    .unwrap();
    h.run();
    let tab = {
        let mut c = h.connect().await;
        let (_, tab) = workspace(&h, &mut c).await;
        let pid = shell_pid(&mut c, &tab).await;
        report(
            &h,
            &tab,
            pid,
            Some("ses_d9107e516ffeQxXw4oYR7zoHHq"),
            "idle",
        );
        until(&mut c, "agent saved", |s| {
            s["tabs"][&tab]["agent"] == "opencode"
        })
        .await;
        h.saved("its session", |l| {
            l["tabs"][&tab]["agent"]["session"].is_string()
        })
        .await;
        tab
    };
    h.reboot();
    h.run();
    let mut c = h.connect().await;
    c.request("term.attach", json!({"tab": tab})).await.unwrap();
    let called = eventually(|| {
        std::fs::read_to_string(&log)
            .is_ok_and(|l| l.contains("--session ses_d9107e516ffeQxXw4oYR7zoHHq"))
    })
    .await;
    assert!(called, "not resumed\n{}", h.log());
}

#[tokio::test]
async fn the_setup_adds_the_plugin_to_opencode_and_removes_it() {
    let h = Host::dirs();
    let config = h.home().join(".config").join("opencode");
    std::fs::create_dir_all(&config).unwrap();
    let plugin = config.join("plugins").join("shellrunner").join("tui.ts");
    let mut h = h;
    h.run();
    let mut c = h.connect().await;
    c.request("setup.consent", json!({"allowTools": false}))
        .await
        .unwrap();
    assert!(
        eventually(|| plugin.is_file()).await,
        "no plugin\n{}",
        h.log()
    );
    c.request("setup.remove", json!({})).await.unwrap();
    assert!(eventually(|| !plugin.exists()).await, "plugin left");
}
