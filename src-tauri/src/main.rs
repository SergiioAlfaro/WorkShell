// Prevents an additional console window on Windows in release builds
// (harmless on Linux, kept for a future port).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    workshell_lib::hardening::apply();
    workshell_lib::run();
}
