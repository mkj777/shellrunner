mod accounts;
mod agent_cli;
mod autostart;
mod bridge;
mod browser;
mod bus;
mod chat;
mod cli;
mod codex;
mod codex_config;
#[cfg(windows)]
mod firewall;
mod host;
pub mod identity;
mod input;
mod install;
mod inventory;
mod ipc;
mod keeper;
mod levels;
mod limits;
mod mcp;
mod model;
mod paths;
pub mod peers;
mod proc;
pub mod proto;
mod recent;
mod repo;
mod screen;
mod settings;
mod shells;
mod sleep;
mod spawn;
pub mod sync;
mod term;
#[cfg(windows)]
mod tray;
#[cfg(target_os = "macos")]
mod window;

pub fn agent(args: &[String]) -> i32 {
    agent_cli::run(args)
}

/// Runs the session host.
pub fn host() -> i32 {
    host::run()
}

/// The commands for the background processes: `status`, `restart-host` and `quit`.
pub fn background(command: &str) -> i32 {
    cli::run(command)
}

/// Runs the terminal keeper.
pub fn keeper() -> i32 {
    keeper::run()
}

pub fn endpoint() -> String {
    paths::endpoint()
}

pub fn run() {
    #[cfg(target_os = "macos")]
    install::relink();
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(bridge::Link::default())
        .invoke_handler(tauri::generate_handler![
            bridge::host_connect,
            bridge::host_send,
            bridge::host_version,
            bridge::exit_app,
            bridge::restart_app,
            browser::browser_open,
            browser::browser_bounds,
            browser::browser_visible,
            browser::browser_navigate,
            browser::browser_action,
            browser::browser_focus,
            browser::browser_close,
            browser::browser_close_all,
            sleep::sleep_disabled,
            sleep::set_sleep_disabled,
        ]);
    let hidden = std::env::args().any(|a| a == "--hidden");
    let builder = builder.setup(move |app| {
        autostart::note_app();
        #[cfg(windows)]
        tray::create(app.handle())?;
        if !hidden {
            if let Some(window) = tauri::Manager::get_webview_window(app, "main") {
                let _ = window.show();
            }
        }
        Ok(())
    });
    // A second start shows the window that waits in the tray, unless it is the start at login.
    // Development builds run side by side.
    #[cfg(all(windows, not(debug_assertions)))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _| {
        if !args.iter().any(|a| a == "--hidden") {
            tray::show(app)
        }
    }));
    #[cfg(target_os = "macos")]
    let builder = builder
        .menu(window::menu)
        .on_menu_event(|app, event| window::on_menu(app, event.id().as_ref()))
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = tauri::Manager::app_handle(window).hide();
                let _ = tauri::Emitter::emit_to(window, "main", "window-hidden", ());
            }
        });
    builder
        .build(tauri::generate_context!())
        .expect("shellrunner failed to start")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } = event
            {
                api.prevent_exit();
                let _ = tauri::Emitter::emit_to(app, "main", "quit", ());
            }
        });
}
