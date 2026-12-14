// The desktop app's entry point; the window, the engine start and the commands live in the library.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    desktop::run();
}
