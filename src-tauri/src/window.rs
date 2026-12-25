//! macOS only: Cmd+W closes a tab or the window with the screens of another computer, the red button hides the app, Cmd+Q asks the window to quit.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem as Item, Submenu};
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// The default menu with "Close Tab" in place of "Close Window".
pub fn menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let name = &app.package_info().name;
    let close_tab = MenuItem::with_id(app, "close-tab", "Close Tab", true, Some("CmdOrCtrl+W"))?;
    let quit = MenuItem::with_id(app, "quit", "Quit shellrunner", true, Some("CmdOrCtrl+Q"))?;
    Menu::with_items(
        app,
        &[
            &Submenu::with_items(
                app,
                name,
                true,
                &[
                    &Item::about(app, None, None)?,
                    &Item::separator(app)?,
                    &Item::services(app, None)?,
                    &Item::separator(app)?,
                    &Item::hide(app, None)?,
                    &Item::hide_others(app, None)?,
                    &Item::show_all(app, None)?,
                    &Item::separator(app)?,
                    &quit,
                ],
            )?,
            &Submenu::with_items(app, "File", true, &[&close_tab])?,
            &Submenu::with_items(
                app,
                "Edit",
                true,
                &[
                    &Item::undo(app, None)?,
                    &Item::redo(app, None)?,
                    &Item::separator(app)?,
                    &Item::cut(app, None)?,
                    &Item::copy(app, None)?,
                    &Item::paste(app, None)?,
                    &Item::select_all(app, None)?,
                ],
            )?,
            &Submenu::with_items(app, "View", true, &[&Item::fullscreen(app, None)?])?,
            &Submenu::with_items(
                app,
                "Window",
                true,
                &[&Item::minimize(app, None)?, &Item::maximize(app, None)?],
            )?,
        ],
    )
}

pub fn on_menu<R: Runtime>(app: &AppHandle<R>, id: &str) {
    if id == "close-tab" {
        let feeds = app.webview_windows().into_values();
        let focused = |w: &tauri::WebviewWindow<R>| w.is_focused().unwrap_or(false);
        if let Some(feed) = feeds
            .filter(|w| crate::viewer::peer(w.label()).is_some())
            .find(focused)
        {
            let _ = feed.close();
            return;
        }
        let _ = app.emit_to("main", "close-tab", ());
    } else if id == "quit" {
        let _ = app.emit_to("main", "quit", ());
    }
}
