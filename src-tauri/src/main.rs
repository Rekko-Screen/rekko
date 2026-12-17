// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Speech recognition runs in a copy of Rekko started for that alone.
    if let Some(code) = rekko_lib::child_process() {
        std::process::exit(code);
    }
    rekko_lib::run()
}
