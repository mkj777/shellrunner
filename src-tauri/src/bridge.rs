use serde_json::Value;
use std::sync::Mutex;
use std::time::Duration;
use tauri::async_runtime::JoinHandle;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::State;
use tokio::sync::mpsc::UnboundedSender;

use crate::proto::{open_endpoint, read_frame, write_frame, Frame, Stream};

#[derive(Default)]
pub struct Link(Mutex<Option<(UnboundedSender<Frame>, JoinHandle<()>)>>);

pub async fn open() -> Result<Box<dyn Stream>, String> {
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

/// Ends the session host although it does not answer, and with `everything` the terminals too.
#[tauri::command]
pub async fn end_by_force(webview: tauri::Webview, everything: bool) -> Result<(), String> {
    if webview.label() != "main" {
        return Err("Not allowed".into());
    }
    crate::ending::by_force(everything).await;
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

pub fn for_window(frame: Frame) -> InvokeResponseBody {
    match frame {
        Frame::Json(v) => InvokeResponseBody::Json(v.to_string()),
        output => InvokeResponseBody::Raw(output.encode().split_off(1)),
    }
}

/// Connects the window to the session host and forwards what it sends.
#[tauri::command]
pub async fn host_connect(
    link: State<'_, Link>,
    webview: tauri::Webview,
    frames: Channel<InvokeResponseBody>,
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
            // One channel for both, so a change of size stays where it was between the output.
            if frames.send(for_window(frame)).is_err() {
                return;
            }
        }
        let gone = serde_json::json!({"event": "disconnected"});
        let _ = frames.send(for_window(Frame::Json(gone)));
    });
    let old = link
        .0
        .lock()
        .map_err(|_| "The link to the session host is broken")?
        .replace((tx, reader));
    if let Some((_, old)) = old {
        old.abort();
    }
    Ok(())
}

/// Not async: Tauri runs async commands as separate tasks that may overtake one another, and the
/// host needs every request in the order the window sent it.
#[tauri::command]
pub fn host_send(
    link: State<'_, Link>,
    webview: tauri::Webview,
    message: Value,
) -> Result<(), String> {
    if webview.label() != "main" {
        return Err("Not allowed".into());
    }
    link.0
        .lock()
        .map_err(|_| "The link to the session host is broken")?
        .as_ref()
        .ok_or("Not connected")?
        .0
        .send(Frame::Json(message))
        .map_err(|_| "The session host closed the connection".into())
}
