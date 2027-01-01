//! Net Lantern's desktop app; see the library for what it does and the
//! arguments it takes.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    netlantern_desktop::run(tauri::generate_context!(), vec![]);
}
