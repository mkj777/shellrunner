#![cfg(windows)]

use crate::common;
use crate::common::*;
use serde_json::json;
use std::time::Duration;

#[tokio::test]
async fn a_new_terminal_runs_powershell_in_the_folder() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    type_line(
        &mut c,
        &tab,
        "\"edition=$($PSVersionTable.PSEdition) in $PWD\"",
    )
    .await;
    let out = expect_text(&mut c, &tab, "edition=").await;
    assert!(out.contains("work"), "{out}");
}

#[tokio::test]
async fn the_current_folder_is_tracked() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    std::fs::create_dir_all(h.work().join("deeper")).unwrap();
    type_line(&mut c, &tab, "cd deeper").await;
    until(&mut c, "folder followed", |s| {
        s["tabs"][&tab]["cwd"]
            .as_str()
            .is_some_and(|d| d.ends_with("deeper"))
    })
    .await;
}

#[tokio::test]
async fn resizing_reaches_the_shell() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    c.request("term.resize", json!({"tab": tab, "cols": 111, "rows": 33}))
        .await
        .unwrap();
    type_line(
        &mut c,
        &tab,
        "\"size=$([Console]::WindowWidth)x$([Console]::WindowHeight)\"",
    )
    .await;
    expect_text(&mut c, &tab, "size=111x33").await;
}

#[tokio::test]
async fn terminals_outlive_the_window_with_their_scrollback() {
    let h = Host::start();
    let tab = {
        let mut c = h.connect().await;
        let (_, tab) = workspace(&h, &mut c).await;
        type_line(
            &mut c,
            &tab,
            "1..80 | % { \"line-$_\" }; $global:kept = 'still-here'",
        )
        .await;
        expect_text(&mut c, &tab, "line-80").await;
        tab
    };
    tokio::time::sleep(Duration::from_millis(300)).await;

    let mut c = h.connect().await;
    c.request("term.attach", json!({"tab": tab})).await.unwrap();
    assert!(
        c.wait(common::PATIENCE, |c| {
            c.output
                .get(&tab)
                .is_some_and(|o| String::from_utf8_lossy(o).contains("line-80"))
        })
        .await
    );
    let replay = String::from_utf8_lossy(&c.output[&tab]).into_owned();
    // Below a typed line that wrapped, the console may fill the row with spaces instead of ending it.
    let first = ["line-1\r\n", "line-1 "];
    assert!(
        first.iter().any(|line| replay.contains(line)),
        "scrollback is replayed"
    );

    type_line(&mut c, &tab, "$kept").await;
    expect_text(&mut c, &tab, "still-here").await;
}

#[tokio::test]
#[ignore = "extended"]
async fn a_full_screen_program_is_redrawn_on_attach() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (_, tab) = workspace(&h, &mut c).await;
    type_line(&mut c, &tab, "'before-the-tui'").await;
    expect_text(&mut c, &tab, "before-the-tui").await;
    type_line(
        &mut c,
        &tab,
        "$e=[char]27; Write-Host -NoNewline \"$e[?1049h$e[2J$e[3;5HFULL-SCREEN$('-UI')\"; Start-Sleep 60",
    )
    .await;
    expect_text(&mut c, &tab, "FULL-SCREEN-UI").await;

    let mut other = h.connect().await;
    other
        .request("term.attach", json!({"tab": tab}))
        .await
        .unwrap();
    other
        .wait(common::PATIENCE, |c| c.output.contains_key(&tab))
        .await;
    let mut screen = vt100::Parser::new(
        std::num::NonZeroU16::new(24).unwrap(),
        std::num::NonZeroU16::new(80).unwrap(),
        1000,
    );
    screen.process(&other.output[&tab]);
    assert!(screen.screen().alternate_screen());
    assert!(screen.screen().contents().contains("FULL-SCREEN-UI"));
    assert!(!screen.screen().contents().contains("before-the-tui"));
    screen.process(b"\x1b[?1049l");
    assert!(
        screen.screen().contents().contains("before-the-tui"),
        "the shell is back after the program ends: {}",
        screen.screen().contents()
    );
}

#[tokio::test]
async fn there_is_only_one_host_per_data_folder() {
    let h = Host::start();
    let _c = h.connect().await;
    let second = std::process::Command::new(EXE)
        .arg("host")
        .env("SHELLRUNNER_DATA", h.data())
        .env("SHELLRUNNER_HOME", h.home())
        .output()
        .unwrap();
    assert!(!second.status.success());
}

#[tokio::test]
async fn a_window_that_is_too_old_is_told() {
    let h = Host::start();
    let mut c = h.connect().await;
    let err = c
        .request("hello", json!({"protocol": 0, "client": "window"}))
        .await
        .unwrap_err();
    assert!(err.contains("update"), "{err}");
}

#[tokio::test]
async fn a_shell_that_ends_closes_its_tab() {
    let h = Host::start();
    let mut c = h.connect().await;
    let (ws_id, tab) = workspace(&h, &mut c).await;
    let second = c
        .request("tab.new", json!({"workspace": ws_id, "kind": "term"}))
        .await
        .unwrap()["tab"]
        .as_str()
        .unwrap()
        .to_string();
    expect_text(&mut c, &second, "> ").await;
    type_line(&mut c, &second, "exit").await;
    until(&mut c, "the tab is gone", |s| s["tabs"][&second].is_null()).await;
    assert!(!state(&mut c).await["tabs"][&tab].is_null());
}
