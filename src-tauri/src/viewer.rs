//! The windows that show the screens of other computers, one for each computer. Such a window has no
//! rights of its own (no entry in `capabilities`): it gets pictures and says that it has shown them.

use serde_json::json;
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::async_runtime::JoinHandle;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{Manager, State, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::mpsc::UnboundedSender;

use crate::bridge::{for_window, open};
use crate::proto::{read_frame, write_frame, Frame};

const LABEL: &str = "screens-";

type Feed = (UnboundedSender<Frame>, JoinHandle<()>);

/// The connection to the session host that each of these windows has for itself.
#[derive(Default)]
pub struct Feeds(Mutex<HashMap<String, Feed>>);

impl Feeds {
    fn put(&self, label: &str, feed: Option<Feed>) {
        let mut feeds = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let old = match feed {
            Some(feed) => feeds.insert(label.into(), feed),
            None => feeds.remove(label),
        };
        if let Some((_, reader)) = old {
            reader.abort();
        }
    }
}

/// The computer whose screens a window shows.
pub fn peer(label: &str) -> Option<&str> {
    let id = label.strip_prefix(LABEL)?;
    let plain = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric());
    plain.then_some(id)
}

/// Opens the window for the screens of a computer, or brings it to the front.
#[tauri::command]
pub async fn screens_open(
    app: tauri::AppHandle,
    webview: tauri::Webview,
    id: String,
    name: String,
) -> Result<(), String> {
    let label = format!("{LABEL}{id}");
    if webview.label() != "main" || peer(&label).is_none() {
        return Err("Not allowed".into());
    }
    if let Some(window) = app.get_webview_window(&label) {
        let _ = window.unminimize();
        return window.set_focus().map_err(|e| e.to_string());
    }
    let page = WebviewUrl::App("screens.html".into());
    let window = WebviewWindowBuilder::new(&app, &label, page)
        .title(format!("Screens of {name}"))
        .inner_size(1200.0, 760.0)
        .min_inner_size(480.0, 320.0)
        .center()
        .theme(Some(tauri::Theme::Dark))
        .build()
        .map_err(|e| e.to_string())?;
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::Destroyed = event {
            app.state::<Feeds>().put(&label, None);
        }
    });
    Ok(())
}

/// Starts the feed of the computer this window belongs to; one that runs already ends.
#[tauri::command]
pub async fn screens_connect(
    feeds: State<'_, Feeds>,
    webview: tauri::Webview,
    frames: Channel<InvokeResponseBody>,
) -> Result<(), String> {
    let id = peer(webview.label()).ok_or("Not allowed")?;
    let (mut read, mut write) = tokio::io::split(open().await?);
    let (tx, mut queued) = tokio::sync::mpsc::unbounded_channel::<Frame>();
    let watch = json!({"id": 1, "method": "screens.watch", "params": {"peer": id}});
    let _ = tx.send(Frame::Json(watch));
    tauri::async_runtime::spawn(async move {
        while let Some(frame) = queued.recv().await {
            if write_frame(&mut write, &frame).await.is_err() {
                break;
            }
        }
    });
    let reader = tauri::async_runtime::spawn(async move {
        while let Ok(frame) = read_frame(&mut read).await {
            if frames.send(for_window(frame)).is_err() {
                return;
            }
        }
        let gone = json!({"event": "disconnected"});
        let _ = frames.send(for_window(Frame::Json(gone)));
    });
    feeds.put(webview.label(), Some((tx, reader)));
    Ok(())
}

/// Tells the other computer that the last picture of a screen is shown.
#[tauri::command]
pub fn screens_next(feeds: State<'_, Feeds>, webview: tauri::Webview, screen: u32, epoch: u32) {
    let feeds = feeds.0.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((tx, _)) = feeds.get(webview.label()) {
        let params = json!({"screen": screen, "epoch": epoch});
        let _ = tx.send(Frame::Json(
            json!({"method": "screens.next", "params": params}),
        ));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_window_for_screens_names_a_computer() {
        assert_eq!(super::peer("screens-0a1b"), Some("0a1b"));
        for other in ["main", "screens-", "browser-1", "screens-../x"] {
            assert_eq!(super::peer(other), None, "{other}");
        }
    }
}
