mod accounts;
mod agent_cli;
mod autostart;
mod bridge;
mod browser;
mod bus;
mod chat;
mod codex;
mod codex_config;
mod host;
mod input;
mod install;
mod inventory;
mod limits;
mod model;
mod paths;
pub mod peers;
pub mod proto;
mod screen;
mod settings;
mod shells;
mod spawn;
pub mod sync;
mod term;

pub fn agent(args: &[String]) -> i32 {
    agent_cli::run(args)
}

/// Runs the session host.
pub fn host() -> i32 {
    host::run()
}

pub fn endpoint() -> String {
    paths::endpoint()
}

/// The WebView2 arguments that open the debug port of a dev build, for the app tests.
fn debug_browser_args() -> Option<String> {
    let port = std::env::var("SHELLRUNNER_DEBUG_PORT").ok()?;
    cfg!(debug_assertions).then(|| {
        format!("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --remote-debugging-port={port}")
    })
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(bridge::Link::default())
        .setup(|app| {
            let config = &app.config().app.windows[0];
            let window = tauri::WebviewWindowBuilder::from_config(app, config)?;
            match debug_browser_args() {
                Some(args) => window.additional_browser_args(&args).build()?,
                None => window.build()?,
            };
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bridge::host_connect,
            bridge::host_send,
            bridge::host_version,
            browser::browser_open,
            browser::browser_bounds,
            browser::browser_visible,
            browser::browser_navigate,
            browser::browser_action,
            browser::browser_focus,
            browser::browser_close,
            browser::browser_close_all,
        ])
        .run(tauri::generate_context!())
        .expect("shellrunner failed to start");
}
