//! WorkShell desktop application (Tauri 2). Called SSH Manager up to 0.10.0.

mod commands;
pub mod hardening;
mod logging;
pub mod model;
mod services;
pub mod state;

#[allow(dead_code)]
mod command_list {
    include!("../command_list.rs");
}

use std::sync::Arc;
use std::time::Duration;

use sshm_core::paths::AppPaths;
use state::{AppState, KdfPolicy};

/// Target duration of one key derivation on the user's machine.
const KDF_TARGET: Duration = Duration::from_millis(1000);

/// Registers commands and state on a builder (shared with tests).
pub fn configure<R: tauri::Runtime>(
    builder: tauri::Builder<R>,
    state: Arc<AppState>,
) -> tauri::Builder<R> {
    builder
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::vault_status,
            commands::vault_initialize,
            commands::vault_unlock,
            commands::vault_lock,
            commands::vault_reset,
            commands::prefs_get,
            commands::prefs_set,
            commands::user_activity,
            commands::vault_change_password,
            commands::settings_get,
            commands::settings_update,
            commands::activity_recent,
            commands::dashboard_summary,
            commands::connections_list,
            commands::connection_get,
            commands::connection_save,
            commands::connection_delete,
            commands::connection_duplicate,
            commands::connection_set_favorite,
            commands::connection_set_group,
            commands::connection_history,
            commands::connection_test,
            commands::groups_list,
            commands::group_save,
            commands::group_delete,
            commands::ssh_config_preview,
            commands::ssh_config_import,
            commands::known_hosts_list,
            commands::known_host_remove,
            commands::ssh_agent_status,
            commands::session_open,
            commands::session_close,
            commands::sessions_list,
            commands::prompt_answer_host_key,
            commands::prompt_answer_credential,
            commands::terminal_open,
            commands::terminal_attach,
            commands::terminal_input,
            commands::terminal_resize,
            commands::terminal_ack,
            commands::terminal_close,
            commands::terminals_list,
            commands::terminal_rename,
            commands::clipboard_read_text,
            commands::clipboard_write_text,
            commands::open_external_url,
            commands::local_home,
            commands::local_list,
            commands::local_mkdir,
            commands::local_rename,
            commands::local_delete,
            commands::remote_open,
            commands::remote_close,
            commands::remote_list,
            commands::remote_mkdir,
            commands::remote_rename,
            commands::remote_delete,
            commands::transfer_start,
            commands::transfer_resolve_conflict,
            commands::transfer_cancel,
            commands::transfer_cancel_all,
            commands::transfer_retry,
            commands::transfer_results,
            commands::transfer_dismiss,
            commands::transfers_list,
            commands::monitor_start,
            commands::monitor_stop,
            commands::activity_query,
            commands::activity_get,
            commands::activity_servers,
            commands::activity_clear,
            commands::activity_export,
            commands::command_history,
            commands::command_history_clear,
            commands::data_info,
            commands::data_backup,
            commands::connections_export,
            commands::knock_test,
            commands::knock_test_cancel,
            commands::bulk_command_check,
            commands::bulk_command_start,
            commands::bulk_cancel,
            commands::bulk_runs_list,
            commands::bulk_run_dismiss,
            commands::bulk_upload_start,
            commands::bulk_download_start,
            commands::bulk_retry_transfers,
        ])
}

pub fn run() {
    // Folders of SSH Manager (≤ 0.10.0) are taken over first (ADR-50).
    let (paths, migration) = match AppPaths::from_env_migrating() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("cannot determine data directories: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = paths.ensure() {
        eprintln!("cannot create data directories: {e}");
        std::process::exit(1);
    }
    let _log_guard = logging::init(&paths.logs_dir());
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting WorkShell");
    for d in &migration.moved {
        tracing::info!(to = %d.display(), "SSH Manager folder migrated");
    }
    if migration.db_renamed {
        tracing::info!("database file renamed to workshell.db");
    }
    for d in &migration.legacy_left {
        tracing::warn!(path = %d.display(), "SSH Manager data left untouched");
    }
    for e in &migration.errors {
        tracing::warn!(detail = %e, "migration from SSH Manager not done");
    }

    let state = match AppState::new(paths, KdfPolicy::Calibrated(KDF_TARGET)) {
        Ok(s) => Arc::new(s.with_migration(migration)),
        Err(e) => {
            tracing::error!(code = ?e.code, "cannot initialise application state");
            std::process::exit(1);
        }
    };

    let watcher_state = state.clone();
    let retention_state = state.clone();
    configure(
        tauri::Builder::default()
            .plugin(tauri_plugin_dialog::init())
            .plugin(tauri_plugin_notification::init())
            .plugin(tauri_plugin_clipboard_manager::init())
            .plugin(tauri_plugin_opener::init()),
        state,
    )
    .setup(move |app| {
        let handle = app.handle().clone();
        let emitter = app.handle().clone();
        watcher_state.set_sink(Arc::new(move |event, payload| {
            use tauri::Emitter;
            if let Err(e) = emitter.emit(event, payload) {
                tracing::warn!(error = %e, event, "could not emit event");
            }
        }));
        tune_webview(app);
        tauri::async_runtime::spawn(services::history::retention_watcher(retention_state));
        tauri::async_runtime::spawn(state::inactivity_watcher(watcher_state, move |reason| {
            commands::emit_locked(&handle, reason);
        }));
        Ok(())
    })
    .run(tauri::generate_context!())
    .unwrap_or_else(|e| {
        tracing::error!(error = %e, "tauri runtime error");
        std::process::exit(1);
    });
}

/// WebKitGTK settings (ADR-43): CPU rendering instead of accelerated
/// compositing roughly halves the WebKit process memory (RNF-12/13) and
/// avoids the driver problems compositing has on some Linux systems; the
/// interface has no heavy animation. The smallest cache model, because the
/// application loads only its own local page. `SSHM_WEBKIT_ACCELERATION=1`
/// restores WebKit's default policy.
fn tune_webview<R: tauri::Runtime>(app: &tauri::App<R>) {
    use tauri::Manager;
    #[cfg(target_os = "linux")]
    if let Some(w) = app.get_webview_window("main") {
        let accelerate = std::env::var("SSHM_WEBKIT_ACCELERATION").as_deref() == Ok("1");
        let r = w.with_webview(move |wv| {
            use webkit2gtk::{
                CacheModel, HardwareAccelerationPolicy, SettingsExt, WebContextExt, WebViewExt,
            };
            let view = wv.inner();
            if !accelerate && let Some(settings) = WebViewExt::settings(&view) {
                settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
            }
            if let Some(ctx) = view.context() {
                ctx.set_cache_model(CacheModel::DocumentViewer);
            }
        });
        if let Err(e) = r {
            tracing::warn!(error = %e, "could not tune the WebView");
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app;
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_phase3;
#[cfg(test)]
mod tests_phase4;
#[cfg(test)]
mod tests_phase5;
#[cfg(test)]
mod tests_phase5b;
#[cfg(test)]
mod tests_phase6;
#[cfg(test)]
mod tests_phase7;
#[cfg(test)]
mod tests_phase8;
#[cfg(test)]
mod tests_phase9;
#[cfg(test)]
mod tests_rename;
