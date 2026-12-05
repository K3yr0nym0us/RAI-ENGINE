//! Binario del editor Rust/egui.

// Release builds are GUI apps: the launcher spawns the editor without a console.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    rai_editor::editor::host::run();
}
