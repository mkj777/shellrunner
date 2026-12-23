//! `status`, `restart-host` and `quit`: the background processes from the command line.

use crate::proto::{Client, VERSION};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// How long a host may take to answer before it counts as hanging.
const ANSWER: Duration = Duration::from_secs(5);

#[cfg(windows)]
fn console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

#[cfg(not(windows))]
fn console() {}

async fn host() -> Option<Client> {
    let mut client = Client::connect(&crate::paths::endpoint()).await.ok()?;
    client
        .request("hello", json!({"protocol": VERSION, "client": "cli"}))
        .await
        .ok()?;
    Some(client)
}

/// Whether no host is there; one that hangs lets nobody in but still is.
async fn is_gone() -> bool {
    let reached = Client::connect(&crate::paths::endpoint()).await;
    reached.is_err_and(|e| !crate::ipc::is_busy(&e))
}

async fn gone(since: Instant) -> bool {
    while since.elapsed() < Duration::from_secs(20) {
        if is_gone().await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

async fn status() -> Value {
    if let Some(mut host) = host().await {
        if let Ok(v) = host.request("background.status", json!({})).await {
            return v;
        }
    }
    let handle = tokio::runtime::Handle::current();
    json!({"host": null, "keeper": crate::keeper::status_if_running(&handle).await})
}

async fn run_async(command: &str) -> Result<Value, String> {
    match command {
        "status" => Ok(status().await),
        "restart-host" => {
            if let Some(mut host) = host().await {
                let _ = host.request("background.restart_host", json!({})).await;
                if !gone(Instant::now()).await {
                    return Err("The session host did not end".into());
                }
            }
            crate::spawn::start_host()?;
            let until = Instant::now() + Duration::from_secs(20);
            while Instant::now() < until {
                if host().await.is_some() {
                    return Ok(json!({"restarted": true}));
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err("The new session host does not answer".into())
        }
        _ => {
            let told = async {
                match host().await {
                    Some(mut host) => host.request("background.quit", json!({})).await.is_ok(),
                    None => false,
                }
            };
            let told = tokio::time::timeout(ANSWER, told).await.unwrap_or(false);
            let ended = match told {
                true => gone(Instant::now()).await,
                false => is_gone().await,
            };
            if !ended {
                crate::ending::by_force(true).await;
            }
            crate::keeper::quit_if_running(&tokio::runtime::Handle::current()).await;
            Ok(json!({"quit": true}))
        }
    }
}

pub fn run(command: &str) -> i32 {
    console();
    let Ok(runtime) = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    else {
        return 1;
    };
    match runtime.block_on(run_async(command)) {
        Ok(v) => {
            println!("{v}");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
