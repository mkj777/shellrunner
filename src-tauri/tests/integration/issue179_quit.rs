use crate::common::*;
use serde_json::json;
use shellrunner_lib::proto::Client;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
#[cfg(windows)]
use std::time::Duration;

/// Starts two programs that run on in the background and writes down the id of each in a file of its
/// own: Windows PowerShell cannot add to a file while the test reads it. The parent of the second
/// one is gone at once.
fn leave_behind([file, other]: &[PathBuf; 2]) -> String {
    let (file, other) = (file.display(), other.display());
    if cfg!(windows) {
        format!(
            "(Start-Process ping '-n 300 127.0.0.1' -NoNewWindow -PassThru).Id | Set-Content '{file}'; \
             powershell -NoProfile -Command \"(Start-Process ping '-n 301 127.0.0.1' -NoNewWindow -PassThru).Id | Set-Content '{other}'\" > $null"
        )
    } else {
        format!(
            "sleep 300 & echo $! > '{file}'; (nohup sleep 301 > /dev/null 2>&1 & echo $! > '{other}')"
        )
    }
}

struct Running {
    host: u64,
    keeper: u64,
    /// The shells and what was left in the background.
    inside: Vec<u64>,
}

impl Running {
    async fn all_ends(&self) {
        let everything = || {
            [self.host, self.keeper]
                .into_iter()
                .chain(self.inside.clone())
        };
        let gone = eventually(|| !everything().any(alive)).await;
        let left: Vec<u64> = everything().filter(|pid| alive(*pid)).collect();
        assert!(
            gone,
            "{left:?} still run of {:?}",
            everything().collect::<Vec<_>>()
        );
    }
}

/// A terminal in which an agent works, and one that left something in the background.
async fn busy(h: &Host, c: &mut Client) -> Running {
    let (_, tab) = workspace(h, c).await;
    let files = ["left-behind", "left-behind-too"].map(|name| h.work().join(name));
    type_line(c, &tab, &leave_behind(&files)).await;
    let ids = || -> Vec<u64> {
        let read = |f: &PathBuf| std::fs::read_to_string(f).ok()?.trim().parse().ok();
        files.iter().filter_map(read).collect()
    };
    assert!(eventually(|| ids().len() == 2).await, "{:?}", ids());
    let mut inside = ids();
    inside.push(shell_pid(c, &tab).await);
    #[cfg(windows)]
    {
        let (_, agent) = workspace(h, c).await;
        type_line(c, &agent, "claude").await;
        expect_box_after(c, &agent, "FAKE CLAUDE READY").await;
        inside.push(shell_pid(c, &agent).await);
    }
    let status = c.request("background.status", json!({})).await.unwrap();
    let pid = |of: &str| status[of]["pid"].as_u64().unwrap();
    let running = Running {
        host: pid("host"),
        keeper: pid("keeper"),
        inside,
    };
    assert!(running.inside.iter().all(|pid| alive(*pid)));
    running
}

fn host() -> Host {
    let h = Host::dirs();
    #[cfg(windows)]
    {
        h.claude_account(".claude");
        h.fake_claude();
    }
    h
}

#[tokio::test]
async fn quitting_ends_agents_and_what_was_left_in_the_background() {
    let mut h = host();
    h.run();
    let mut c = h.connect().await;
    let running = busy(&h, &mut c).await;
    let tabs = state(&mut c).await["tabs"].as_object().unwrap().len();
    let _ = c.request("background.quit", json!({})).await;
    drop(c);
    h.wait();
    running.all_ends().await;

    h.run();
    let mut c = h.connect().await;
    let after = state(&mut c).await;
    assert_eq!(after["tabs"].as_object().unwrap().len(), tabs, "{after:#}");
}

/// Whoever starts shellrunner right after a quit meets the host that is still ending.
#[cfg(windows)]
#[tokio::test]
async fn a_start_right_after_a_quit_gets_a_host_of_its_own() {
    let mut h = host();
    h.run();
    let mut c = h.connect().await;
    let running = busy(&h, &mut c).await;
    let _ = c.request("background.quit", json!({})).await;
    h.run();
    drop(c);
    running.all_ends().await;
    let mut c = h.connect().await;
    let status = c.request("background.status", json!({})).await.unwrap();
    assert_ne!(status["host"]["pid"], json!(running.host));
    assert_ne!(status["keeper"]["pid"], json!(running.keeper));
    assert!(status["keeper"]["pid"].is_u64(), "{status:#}");
}

#[tokio::test]
async fn quitting_ends_everything_although_the_host_hangs() {
    let mut h = host();
    h.run_copy();
    let mut c = h.connect().await;
    let running = busy(&h, &mut c).await;
    drop(c);
    let _halted = Halted::new(running.host);
    let quit = h.command_line("quit").status();
    assert!(quit.unwrap().success());
    h.wait();
    running.all_ends().await;
}

#[tokio::test]
async fn quitting_ends_everything_although_the_keeper_hangs() {
    let mut h = host();
    h.run();
    let mut c = h.connect().await;
    let running = busy(&h, &mut c).await;
    let _halted = Halted::new(running.keeper);
    let _ = c.request("background.quit", json!({})).await;
    drop(c);
    h.wait();
    running.all_ends().await;
}

struct Owner(Child);

impl Drop for Owner {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A test or `tauri dev` that is ended does not get to quit.
#[tokio::test]
async fn nothing_stays_once_the_process_it_was_started_for_is_gone() {
    let sleeper = if cfg!(windows) {
        ["ping", "-n", "300", "127.0.0.1"].as_slice()
    } else {
        ["sleep", "300"].as_slice()
    };
    let mut owner = Command::new(sleeper[0]);
    owner.args(&sleeper[1..]).stdout(Stdio::null());
    let owner = Owner(owner.spawn().unwrap());
    let mut h = host().env("SHELLRUNNER_OWNER", &owner.0.id().to_string());
    h.run();
    let mut c = h.connect().await;
    let running = busy(&h, &mut c).await;
    drop(c);
    drop(owner);
    h.wait();
    running.all_ends().await;
}

/// Opens a real window, so it runs only in the CI.
#[cfg(windows)]
#[tokio::test]
async fn a_program_with_a_window_that_was_opened_from_a_terminal_stays() {
    if std::env::var_os("CI").is_none() {
        return;
    }
    let mut h = host();
    h.run();
    let mut c = h.connect().await;
    let running = busy(&h, &mut c).await;
    let (_, tab) = workspace(&h, &mut c).await;
    let file = h.work().join("window");
    let line = format!(
        "$p = Start-Process charmap -PassThru; [void]$p.WaitForInputIdle(); $p.Id | Set-Content '{}'",
        file.display()
    );
    type_line(&mut c, &tab, &line).await;
    let id = || -> Option<u64> { std::fs::read_to_string(&file).ok()?.trim().parse().ok() };
    assert!(eventually(|| id().is_some()).await);
    let window = id().unwrap();
    let_pass(Duration::from_secs(1)).await;
    let _ = c.request("background.quit", json!({})).await;
    drop(c);
    h.wait();
    running.all_ends().await;
    let stays = alive(window);
    let _ = Command::new("taskkill")
        .args(["/f", "/pid", &window.to_string()])
        .output();
    assert!(stays, "a program with a window of its own is the user's");
}
