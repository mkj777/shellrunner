use serde_json::Value;
use std::time::Duration;
use tauri::async_runtime::JoinHandle;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::State;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::Mutex;

use crate::proto::{open_endpoint, read_frame, write_frame, Frame, Stream};

#[derive(Default)]
pub struct Link(Mutex<Option<(UnboundedSender<Frame>, JoinHandle<()>)>>);

async fn open() -> Result<Box<dyn Stream>, String> {
    let endpoint = crate::paths::endpoint();
    if let Ok(stream) = open_endpoint(&endpoint).await {
        return Ok(stream);
    }
    crate::spawn::start_host()?;
    let mut last = String::new();
    for _ in 0..200 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        match open_endpoint(&endpoint).await {
            Ok(stream) => return Ok(stream),
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!("The session host does not answer: {last}"))
}

/// Ends the window's program after the background processes were told to quit.
#[tauri::command]
pub fn exit_app(app: tauri::AppHandle, webview: tauri::Webview) -> Result<(), String> {
    if webview.label() != "main" {
        return Err("Not allowed".into());
    }
    app.exit(0);
    Ok(())
}

/// Starts the window's program again.
#[tauri::command]
pub fn restart_app(app: tauri::AppHandle, webview: tauri::Webview) -> Result<(), String> {
    if webview.label() != "main" {
        return Err("Not allowed".into());
    }
    app.restart()
}

/// The version a freshly started session host would have.
#[tauri::command]
pub fn host_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Connects the window to the session host and forwards what it sends.
#[tauri::command]
pub async fn host_connect(
    link: State<'_, Link>,
    webview: tauri::Webview,
    messages: Channel<Value>,
    output: Channel<InvokeResponseBody>,
) -> Result<(), String> {
    if webview.label() != "main" {
        return Err("Not allowed".into());
    }
    let (mut read, mut write) = tokio::io::split(open().await?);
    let (tx, mut queued) = tokio::sync::mpsc::unbounded_channel::<Frame>();
    tauri::async_runtime::spawn(async move {
        while let Some(frame) = queued.recv().await {
            if write_frame(&mut write, &frame).await.is_err() {
                break;
            }
        }
    });
    let reader = tauri::async_runtime::spawn(async move {
        while let Ok(frame) = read_frame(&mut read).await {
            let sent = match frame {
                Frame::Json(v) => messages.send(v),
                other => output.send(InvokeResponseBody::Raw(other.encode().split_off(1))),
            };
            if sent.is_err() {
                return;
            }
        }
        let _ = messages.send(serde_json::json!({"event": "disconnected"}));
    });
    if let Some((_, old)) = link.0.lock().await.replace((tx, reader)) {
        old.abort();
    }
    Ok(())
}

#[tauri::command]
pub async fn host_send(
    link: State<'_, Link>,
    webview: tauri::Webview,
    message: Value,
) -> Result<(), String> {
    if webview.label() != "main" {
        return Err("Not allowed".into());
    }
    link.0
        .lock()
        .await
        .as_ref()
        .ok_or("Not connected")?
        .0
        .send(Frame::Json(message))
        .map_err(|_| "The session host closed the connection".into())
}
