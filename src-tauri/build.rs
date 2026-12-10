#![allow(dead_code)]
include!("command_list.rs");

fn main() {
    // One permission per application command; the capability file then
    // grants exactly these and nothing else (ADR-13).
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(ALL_COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
