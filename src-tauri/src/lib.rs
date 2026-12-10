mod accounts;
mod agent_cli;
mod agents;
mod browser;
mod bus;
mod codex;
mod install;
mod pty;
mod shells;
mod wsl;

/// Helper mode (`shellrunner agent hook|mcp|install`), run by Claude Code; returns the exit code
pub fn agent(args: &[String]) -> i32 {
    agent_cli::run(args)
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(pty::PtyState::default())
        .manage(agents::AgentState::default())
        .invoke_handler(tauri::generate_handler![
            pty::pty_spawn,
            pty::pty_write,
            pty::pty_resize,
            pty::pty_kill,
            pty::pty_kill_all,
            pty::tmux_sessions,
            pty::tmux_kill,
            shells::shell_env,
            accounts::list_accounts,
            accounts::fetch_usage,
            accounts::read_statusline_limits,
            accounts::create_account,
            accounts::fetch_codex_usage,
            agents::agents_start,
            agents::agents_takeover,
            agents::agents_names,
            agents::agents_pane,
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
