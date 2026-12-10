#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("agent") => std::process::exit(shellrunner_lib::agent(&args[1..])),
        Some("host") => std::process::exit(shellrunner_lib::host()),
        Some("endpoint") => println!("{}", shellrunner_lib::endpoint()),
        _ => shellrunner_lib::run(),
    }
}
