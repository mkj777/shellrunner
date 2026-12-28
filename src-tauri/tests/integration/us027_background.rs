#![cfg(windows)]

use crate::common;
use crate::common::*;
use serde_json::json;
use std::time::Duration;

async fn marked_workspace(h: &Host, c: &mut shellrunner_lib::proto::Client) -> (String, u64) {
    let (_, tab) = workspace(h, c).await;
    type_line(c, &tab, set_kept()).await;
    type_line(c, &tab, print_mark()).await;
    expect_text(c, &tab, "mark-2").await;
    let pid = shell_pid(c, &tab).await;
    (tab, pid)
}

#[tokio::test]
async fn the_status_names_both_background_processes() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (tab, pid) = marked_workspace(&h, &mut c).await;
    let status = c.request("background.status", json!({})).await.unwrap();
    for part in ["host", "keeper"] {
        assert!(status[part]["pid"].as_u64().unwrap() > 0, "{status:#}");
        assert!(status[part]["version"].is_string(), "{status:#}");
        assert!(status[part]["since"].as_f64().unwrap() > 0.0, "{status:#}");
    }
    assert_ne!(status["host"]["pid"], status["keeper"]["pid"]);
    assert_eq!(status["host"]["terminals"], 1);
    assert!(status["keeper"]["protocol"].as_u64().is_some());
    assert_eq!(status["keeper"]["terminals"][0]["tab"], json!(tab));
    assert_eq!(status["keeper"]["terminals"][0]["pid"], json!(pid));
}

#[tokio::test]
async fn a_killed_host_leaves_the_terminals_running() {
    let mut h = Host::start();
    let (tab, pid) = {
        let mut c = h.connect().await;
        marked_workspace(&h, &mut c).await
    };
    h.kill();
    let_pass(Duration::from_secs(2)).await;
    assert!(alive(pid), "the shell must not end with the host");

    h.run();
    let mut c = h.connect().await;
    until(&mut c, "the tab is back", |s| !s["tabs"][&tab].is_null()).await;
    let before = expect_text(&mut c, &tab, "mark-2").await;
    assert!(before.contains("mark-2"), "scrollback is replayed");
    assert_eq!(shell_pid(&mut c, &tab).await, pid, "the same shell");
    type_line(&mut c, &tab, show_kept()).await;
    expect_text(&mut c, &tab, "got=kept-value").await;
}

#[tokio::test]
async fn restarting_the_host_keeps_every_terminal() {
    let mut h = Host::start();
    let (tab, pid, old_host) = {
        let mut c = h.connect().await;
        let (tab, pid) = marked_workspace(&h, &mut c).await;
        let before = c.request("background.status", json!({})).await.unwrap();
        c.request("background.restart_host", json!({}))
            .await
            .unwrap();
        (tab, pid, before["host"]["pid"].as_u64().unwrap())
    };
    assert!(eventually(|| !alive(old_host)).await, "the old host ends");
    assert!(alive(pid), "the shell goes on");

    h.run();
    let mut c = h.connect().await;
    let status = c.request("background.status", json!({})).await.unwrap();
    assert_ne!(status["host"]["pid"].as_u64().unwrap(), old_host);
    assert_eq!(shell_pid(&mut c, &tab).await, pid);
    type_line(&mut c, &tab, show_kept()).await;
    expect_text(&mut c, &tab, "got=kept-value").await;
}

#[tokio::test]
async fn a_full_screen_program_is_redrawn_after_the_host_restarts() {
    let mut h = Host::start();
    let (_, tab) = {
        let mut c = h.connect().await;
        let (ws, tab) = workspace(&h, &mut c).await;
        let line = if cfg!(windows) {
            "$e=[char]27; Write-Host -NoNewline \"$e[?1049h$e[2J$e[3;5HFULL-SCREEN$('-UI')\"; Start-Sleep 60"
        } else {
            "printf '\\033[?1049h\\033[2J\\033[3;5HFULL-SCREEN-UI'; sleep 60"
        };
        type_line(&mut c, &tab, line).await;
        expect_text(&mut c, &tab, "FULL-SCREEN-UI").await;
        (ws, tab)
    };
    h.kill();
    h.run();
    let mut c = h.connect().await;
    c.request("term.attach", json!({"tab": tab})).await.unwrap();
    assert!(
        c.wait(common::PATIENCE, |c| {
            c.output
                .get(&tab)
                .is_some_and(|o| String::from_utf8_lossy(o).contains("FULL-SCREEN-UI"))
        })
        .await
    );
}

#[tokio::test]
async fn a_screen_redrawn_in_place_survives_a_host_restart_unchanged() {
    let mut h = Host::start();
    let size = |tab: &str, cols: u16| json!({"tab": tab, "cols": cols, "rows": 30});
    let (tab, before) = {
        let mut c = h.connect().await;
        let (_, tab) = workspace(&h, &mut c).await;
        c.request("term.resize", size(&tab, 100)).await.unwrap();
        let_pass(Duration::from_millis(1000)).await;
        type_line(
            &mut c,
            &tab,
            "$e=[char]27; 1..3 | % { Write-Host ('OLD' + '-FRAME ' + ('x' * 70)) }; Write-Host -NoNewline \"$e[3A$e[0J\"; Write-Host ('NEW' + '-FRAME')",
        )
        .await;
        expect_text(&mut c, &tab, "NEW-FRAME").await;
        c.request("term.resize", size(&tab, 40)).await.unwrap();
        let before = settled(&mut c, &tab).await;
        c.request("host.shutdown", json!({})).await.unwrap();
        (tab, before)
    };
    h.wait();
    h.run();
    let mut c = h.connect().await;
    let end = std::time::Instant::now() + PATIENCE;
    let mut after = text(&mut c, &tab).await;
    while after.trim_end() != before.trim_end() && std::time::Instant::now() < end {
        pause().await;
        after = text(&mut c, &tab).await;
    }
    assert_eq!(after.trim_end(), before.trim_end());
}

/// The text of a terminal once it stands still, as the console draws anew after a change of size.
async fn settled(c: &mut shellrunner_lib::proto::Client, tab: &str) -> String {
    let end = std::time::Instant::now() + PATIENCE;
    let mut last = text(c, tab).await;
    loop {
        let_pass(Duration::from_secs(1)).await;
        let now = text(c, tab).await;
        if now == last {
            return now;
        }
        assert!(
            std::time::Instant::now() < end,
            "never stands still:\n{now}"
        );
        last = now;
    }
}

#[tokio::test]
async fn host_shutdown_ends_only_the_host() {
    let mut h = Host::start();
    let (tab, pid) = {
        let mut c = h.connect().await;
        let marked = marked_workspace(&h, &mut c).await;
        c.request("host.shutdown", json!({})).await.unwrap();
        marked
    };
    h.wait();
    assert!(alive(pid), "{tab} keeps running");
    h.run();
    let mut c = h.connect().await;
    assert_eq!(shell_pid(&mut c, &tab).await, pid);
}

#[tokio::test]
async fn quitting_everything_ends_the_terminals_and_both_processes() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (_, pid) = marked_workspace(&h, &mut c).await;
    let status = c.request("background.status", json!({})).await.unwrap();
    let (host, keeper) = (
        status["host"]["pid"].as_u64().unwrap(),
        status["keeper"]["pid"].as_u64().unwrap(),
    );
    let _ = c.request("background.quit", json!({})).await;
    assert!(eventually(|| !alive(host)).await, "the host ends");
    assert!(eventually(|| !alive(keeper)).await, "the keeper ends");
    assert!(eventually(|| !alive(pid)).await, "the shell ends");
}

#[tokio::test]
async fn the_command_line_shows_restarts_and_quits() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (tab, pid) = marked_workspace(&h, &mut c).await;
    let shown = h.cli(&["status"]);
    let status: serde_json::Value = serde_json::from_str(shown.trim()).unwrap_or_default();
    assert_eq!(
        status["keeper"]["terminals"][0]["tab"],
        json!(tab),
        "{shown}"
    );

    h.cli(&["restart-host"]);
    let mut c = h.connect().await;
    assert_eq!(
        shell_pid(&mut c, &tab).await,
        pid,
        "a restart keeps the shell"
    );

    h.cli(&["quit"]);
    assert!(eventually(|| !alive(pid)).await);
}

#[tokio::test]
async fn an_idle_host_ends_itself_and_so_does_its_keeper() {
    let h = Host::dirs().env("SHELLRUNNER_IDLE_SECS", "2");
    let mut h = h;
    h.run();
    let (host, keeper) = {
        let mut c = h.connect().await;
        let status = c.request("background.status", json!({})).await.unwrap();
        (
            status["host"]["pid"].as_u64().unwrap(),
            status["keeper"]["pid"].as_u64().unwrap(),
        )
    };
    assert!(eventually(|| !alive(host)).await, "the host ends");
    assert!(eventually(|| !alive(keeper)).await, "the keeper ends");
}

#[tokio::test]
async fn a_host_with_a_terminal_does_not_end_itself() {
    let h = Host::dirs().env("SHELLRUNNER_IDLE_SECS", "2");
    let mut h = h;
    h.run();
    let host = {
        let mut c = h.connect().await;
        marked_workspace(&h, &mut c).await;
        c.request("background.status", json!({})).await.unwrap()["host"]["pid"]
            .as_u64()
            .unwrap()
    };
    let_pass(Duration::from_secs(6)).await;
    assert!(alive(host), "a terminal keeps the host");
}

#[tokio::test]
async fn the_host_counts_what_a_quit_would_end() {
    let h = Host::start();
    let mut c = h.connect().await;
    let none = c.request("host.info", json!({})).await.unwrap();
    assert_eq!(none["terminals"], 0, "{none:#}");
    assert_eq!(none["working"], 0, "{none:#}");
    workspace(&h, &mut c).await;
    let one = c.request("host.info", json!({})).await.unwrap();
    assert_eq!(one["terminals"], 1, "{one:#}");
    assert_eq!(one["working"], 0, "{one:#}");
    assert_eq!(one["agents"], json!([]), "{one:#}");
}

/// What "Restart window" does behind the window, after an update installed another version.
#[tokio::test]
async fn only_the_keeper_is_left_of_the_old_version() {
    let h = Host::dirs();
    h.claude_account(".claude");
    let old = h.other_version();
    h.cli_of(&old, &["restart-host"]);
    let helper = h.data().join("agent-dev/shellrunner-agent.exe");
    let is = |program: &std::path::Path| {
        std::fs::read(&helper).is_ok_and(|now| now == std::fs::read(program).unwrap())
    };
    let (tab, pid, before) = {
        let mut c = h.connect().await;
        c.request("setup.consent", json!({})).await.unwrap();
        assert!(eventually(|| is(&old)).await, "the old helper is there");
        let (tab, pid) = marked_workspace(&h, &mut c).await;
        let before = c.request("background.status", json!({})).await.unwrap();
        (tab, pid, before)
    };
    let own = json!(env!("CARGO_PKG_VERSION"));
    assert_ne!(before["host"]["version"], own);
    assert_ne!(before["keeper"]["version"], own);

    h.cli(&["restart-host"]);
    let mut c = h.connect().await;
    let after = c.request("background.status", json!({})).await.unwrap();
    assert_eq!(after["host"]["version"], own);
    assert_eq!(after["keeper"]["version"], before["keeper"]["version"]);
    assert_eq!(after["keeper"]["pid"], before["keeper"]["pid"]);
    assert_eq!(after["error"], json!(null));
    assert!(
        eventually(|| is(EXE.as_ref())).await,
        "new agents get the new helper"
    );
    assert_eq!(shell_pid(&mut c, &tab).await, pid, "the same shell");
    type_line(&mut c, &tab, show_kept()).await;
    expect_text(&mut c, &tab, "got=kept-value").await;
}
