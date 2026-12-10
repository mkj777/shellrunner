// No console window in release builds
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Claude Code runs a copy of shellrunner as hook and MCP server (see agent_cli.rs)
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("agent") {
        std::process::exit(shellrunner_lib::agent(&args[1..]));
    }
    shellrunner_lib::run()
}
