//! IPC commands. Each one is a thin wrapper over [`AppState`]; passwords
//! are moved into `SecretString` (zeroised on drop) as soon as they arrive.

use std::sync::Arc;

use secrecy::SecretString;
use sshm_core::activity::ActivityEvent;
use sshm_core::{AppError, AppResult, ErrorCode};
use tauri::{AppHandle, Emitter, Runtime, State};

use crate::model::{
    AUTO_LOCK_CHOICES, AppInfo, AppSettings, DashboardSummary, LOCKED_EVENT, LockReason,
    LockedEvent, Prefs, SUPPORTED_LANGUAGES, VaultStatus,
};
use crate::model::{RemoteOpened, TerminalAttach, TerminalInfo, TransferInfo};
use crate::services::terminals::OutputSink;
use crate::state::AppState;
use sshm_transfer::model::{ConflictDecision, Direction, ItemResult, Listing};

type S<'a> = State<'a, Arc<AppState>>;

pub fn emit_locked<R: Runtime>(app: &AppHandle<R>, reason: LockReason) {
    if let Err(e) = app.emit(LOCKED_EVENT, LockedEvent { reason }) {
        tracing::warn!(error = %e, "could not emit locked event");
    }
}

// ----- public ------------------------------------------------------------

#[tauri::command]
pub fn app_info<R: Runtime>(app: AppHandle<R>) -> AppInfo {
    AppInfo {
        name: "WorkShell".into(),
        version: app.package_info().version.to_string(),
        supported_languages: SUPPORTED_LANGUAGES.iter().map(|s| s.to_string()).collect(),
        auto_lock_choices: AUTO_LOCK_CHOICES.to_vec(),
    }
}

#[tauri::command]
pub async fn vault_status(state: S<'_>) -> AppResult<VaultStatus> {
    state.vault_status().await
}

#[tauri::command]
pub async fn vault_initialize(
    state: S<'_>,
    password: String,
    confirmation: String,
) -> AppResult<VaultStatus> {
    state
        .initialize(
            SecretString::from(password),
            SecretString::from(confirmation),
        )
        .await
}

#[tauri::command]
pub async fn vault_unlock(state: S<'_>, password: String) -> AppResult<VaultStatus> {
    state.unlock(SecretString::from(password)).await
}

#[tauri::command]
pub async fn vault_lock<R: Runtime>(app: AppHandle<R>, state: S<'_>) -> AppResult<()> {
    if state.lock(LockReason::Manual).await {
        emit_locked(&app, LockReason::Manual);
    }
    Ok(())
}

#[tauri::command]
pub async fn vault_reset<R: Runtime>(
    app: AppHandle<R>,
    state: S<'_>,
    confirmation: String,
) -> AppResult<VaultStatus> {
    let status = state.reset(&confirmation).await?;
    emit_locked(&app, LockReason::Reset);
    Ok(status)
}

#[tauri::command]
pub fn prefs_get(state: S<'_>) -> Prefs {
    state.prefs_get()
}

#[tauri::command]
pub fn prefs_set(state: S<'_>, prefs: Prefs) -> AppResult<Prefs> {
    state.prefs_set(prefs)
}

/// Called (throttled) by the frontend on user input to reset the
/// inactivity timer.
#[tauri::command]
pub fn user_activity(state: S<'_>) {
    state.touch();
}

// ----- protected ---------------------------------------------------------

#[tauri::command]
pub async fn vault_change_password(
    state: S<'_>,
    current: String,
    new_password: String,
    confirmation: String,
) -> AppResult<()> {
    state
        .change_password(
            SecretString::from(current),
            SecretString::from(new_password),
            SecretString::from(confirmation),
        )
        .await
}

#[tauri::command]
pub async fn settings_get(state: S<'_>) -> AppResult<AppSettings> {
    state.settings_get().await
}

#[tauri::command]
pub async fn settings_update(state: S<'_>, settings: AppSettings) -> AppResult<AppSettings> {
    state.settings_update(settings).await
}

#[tauri::command]
pub async fn activity_recent(
    state: S<'_>,
    limit: u32,
    only_errors: bool,
) -> AppResult<Vec<ActivityEvent>> {
    state.activity_recent(limit, only_errors).await
}

#[tauri::command]
pub async fn dashboard_summary(state: S<'_>) -> AppResult<DashboardSummary> {
    state.dashboard_summary().await
}

// ----- Phase 3: connections, groups, sessions ------------------------------

use sshm_core::model::{Connection, ConnectionInput, Group, GroupInput, SessionRecord};
use sshm_ssh::client::HostKeyDecision;

use crate::model::{
    AgentStatus, ImportPreviewView, ImportResult, KnownHostEntry, SessionInfo, TestReport,
};

#[tauri::command]
pub async fn connections_list(state: S<'_>) -> AppResult<Vec<Connection>> {
    state.connections_list().await
}

#[tauri::command]
pub async fn connection_get(state: S<'_>, id: String) -> AppResult<Connection> {
    state.connection_get(&id).await
}

#[tauri::command]
pub async fn connection_save(
    state: S<'_>,
    id: Option<String>,
    input: ConnectionInput,
) -> AppResult<Connection> {
    state.connection_save(id, input).await
}

#[tauri::command]
pub async fn connection_delete(
    state: S<'_>,
    id: String,
    confirm_name: Option<String>,
) -> AppResult<()> {
    state.connection_delete(&id, confirm_name).await
}

#[tauri::command]
pub async fn connection_duplicate(
    state: S<'_>,
    id: String,
    new_name: String,
) -> AppResult<Connection> {
    state.connection_duplicate(&id, new_name).await
}

#[tauri::command]
pub async fn connection_set_favorite(
    state: S<'_>,
    id: String,
    favorite: bool,
) -> AppResult<Connection> {
    state.connection_set_favorite(&id, favorite).await
}

#[tauri::command]
pub async fn connection_set_group(
    state: S<'_>,
    id: String,
    group_id: Option<String>,
) -> AppResult<Connection> {
    state.connection_set_group(&id, group_id).await
}

#[tauri::command]
pub async fn connection_history(
    state: S<'_>,
    id: String,
    limit: u32,
) -> AppResult<Vec<SessionRecord>> {
    state.connection_history(&id, limit).await
}

#[tauri::command]
pub async fn connection_test(
    state: S<'_>,
    id: String,
    attempt_id: String,
) -> AppResult<TestReport> {
    state.connection_test(&id, &attempt_id).await
}

#[tauri::command]
pub async fn groups_list(state: S<'_>) -> AppResult<Vec<Group>> {
    state.groups_list().await
}

#[tauri::command]
pub async fn group_save(state: S<'_>, id: Option<String>, input: GroupInput) -> AppResult<Group> {
    state.group_save(id, input).await
}

#[tauri::command]
pub async fn group_delete(state: S<'_>, id: String) -> AppResult<()> {
    state.group_delete(&id).await
}

#[tauri::command]
pub async fn ssh_config_preview(state: S<'_>) -> AppResult<ImportPreviewView> {
    state.ssh_config_preview().await
}

#[tauri::command]
pub async fn ssh_config_import(
    state: S<'_>,
    aliases: Vec<String>,
    group_id: Option<String>,
) -> AppResult<ImportResult> {
    state.ssh_config_import(aliases, group_id).await
}

#[tauri::command]
pub async fn known_hosts_list(state: S<'_>) -> AppResult<Vec<KnownHostEntry>> {
    state.known_hosts_list().await
}

#[tauri::command]
pub async fn known_host_remove(state: S<'_>, line: u32, fingerprint: String) -> AppResult<()> {
    state.known_host_remove(line, fingerprint).await
}

#[tauri::command]
pub async fn ssh_agent_status(state: S<'_>) -> AppResult<AgentStatus> {
    state.ssh_agent_status().await
}

#[tauri::command]
pub async fn session_open(
    state: S<'_>,
    connection_id: String,
    confirm_retry: Option<bool>,
) -> AppResult<SessionInfo> {
    state
        .inner()
        .session_open(&connection_id, confirm_retry.unwrap_or(false))
        .await
}

#[tauri::command]
pub async fn session_close(state: S<'_>, id: String) -> AppResult<()> {
    state.session_close(&id).await
}

#[tauri::command]
pub async fn sessions_list(state: S<'_>) -> AppResult<Vec<SessionInfo>> {
    state.sessions_list().await
}

#[tauri::command]
pub async fn prompt_answer_host_key(
    state: S<'_>,
    id: String,
    decision: HostKeyDecision,
) -> AppResult<()> {
    state.require_unlocked().await?;
    state.prompts.answer_host_key(&id, decision)
}

/// `values = null` cancels.
#[tauri::command]
pub async fn prompt_answer_credential(
    state: S<'_>,
    id: String,
    values: Option<Vec<String>>,
) -> AppResult<()> {
    state.require_unlocked().await?;
    state.prompts.answer_credential(&id, values)
}

// ----- terminals ----------------------------------------------------------

/// Output channel to xterm.js: raw bytes, no JSON (ADR-05).
struct ChannelSink(tauri::ipc::Channel<tauri::ipc::InvokeResponseBody>);

impl OutputSink for ChannelSink {
    fn send(&self, data: Vec<u8>) -> bool {
        self.0
            .send(tauri::ipc::InvokeResponseBody::Raw(data))
            .is_ok()
    }
}

#[tauri::command]
pub async fn terminal_open(
    state: S<'_>,
    session_id: String,
    cols: u32,
    rows: u32,
    adopt_session: bool,
) -> AppResult<TerminalInfo> {
    state
        .inner()
        .terminal_open(&session_id, cols, rows, adopt_session)
        .await
}

#[tauri::command]
pub async fn terminal_attach(
    state: S<'_>,
    id: String,
    output: tauri::ipc::Channel<tauri::ipc::InvokeResponseBody>,
) -> AppResult<TerminalAttach> {
    state
        .terminal_attach(&id, Arc::new(ChannelSink(output)))
        .await
}

/// `binary`: xterm.js `onBinary` data (one byte per character, used by some
/// mouse reports); otherwise UTF-8 text.
#[tauri::command]
pub async fn terminal_input(state: S<'_>, id: String, data: String, binary: bool) -> AppResult<()> {
    let bytes = if binary {
        data.chars()
            .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
            .collect()
    } else {
        data.into_bytes()
    };
    state.terminal_input(&id, bytes).await
}

#[tauri::command]
pub async fn terminal_resize(state: S<'_>, id: String, cols: u32, rows: u32) -> AppResult<()> {
    state.terminal_resize(&id, cols, rows).await
}

#[tauri::command]
pub async fn terminal_ack(state: S<'_>, id: String, generation: u32, bytes: u32) -> AppResult<()> {
    state.terminal_ack(&id, generation, u64::from(bytes)).await
}

#[tauri::command]
pub async fn terminal_close(state: S<'_>, id: String) -> AppResult<()> {
    state.terminal_close(&id).await
}

#[tauri::command]
pub async fn terminals_list(state: S<'_>) -> AppResult<Vec<TerminalInfo>> {
    state.terminals_list().await
}

#[tauri::command]
pub async fn terminal_rename(
    state: S<'_>,
    id: String,
    title: Option<String>,
) -> AppResult<TerminalInfo> {
    state.terminal_rename(&id, title).await
}

// ----- clipboard and links (terminal) -------------------------------------
//
// Backend commands rather than plugin permissions for the WebView: they only
// work while unlocked, and links are validated before anything is opened.

const CLIPBOARD_MAX: usize = 4 * 1024 * 1024;

#[tauri::command]
pub async fn clipboard_read_text<R: Runtime>(app: AppHandle<R>, state: S<'_>) -> AppResult<String> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    state.require_unlocked().await?;
    // An empty or non-text clipboard reads as "".
    let text = app.clipboard().read_text().unwrap_or_default();
    if text.len() > CLIPBOARD_MAX {
        return Err(AppError::new(ErrorCode::InvalidInput));
    }
    Ok(text)
}

#[tauri::command]
pub async fn clipboard_write_text<R: Runtime>(
    app: AppHandle<R>,
    state: S<'_>,
    text: String,
) -> AppResult<()> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    state.require_unlocked().await?;
    if text.len() > CLIPBOARD_MAX {
        return Err(AppError::new(ErrorCode::InvalidInput));
    }
    app.clipboard()
        .write_text(text)
        .map_err(|e| AppError::internal("clipboard", e))
}

/// Only absolute http/https URLs (RF-TERM-11); the UI asks first.
pub fn validate_external_url(url: &str) -> AppResult<tauri::Url> {
    let invalid = || AppError::new(ErrorCode::InvalidInput);
    if url.len() > 2048 || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(invalid());
    }
    let parsed = tauri::Url::parse(url).map_err(|_| invalid())?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(invalid());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(invalid()); // no credentials in links
    }
    Ok(parsed)
}

#[tauri::command]
pub async fn open_external_url<R: Runtime>(
    app: AppHandle<R>,
    state: S<'_>,
    url: String,
) -> AppResult<()> {
    use tauri_plugin_opener::OpenerExt;
    state.require_unlocked().await?;
    let parsed = validate_external_url(&url)?;
    app.opener()
        .open_url(parsed.as_str(), None::<&str>)
        .map_err(|e| AppError::internal("opener", e))
}

// ----- files and transfers -------------------------------------------------

#[tauri::command]
pub async fn local_home(state: S<'_>) -> AppResult<String> {
    state.local_home().await
}

#[tauri::command]
pub async fn local_list(state: S<'_>, path: String) -> AppResult<Listing> {
    state.local_list(path).await
}

#[tauri::command]
pub async fn local_mkdir(state: S<'_>, parent: String, name: String) -> AppResult<String> {
    state.local_mkdir(parent, name).await
}

#[tauri::command]
pub async fn local_rename(state: S<'_>, path: String, new_name: String) -> AppResult<String> {
    state.local_rename(path, new_name).await
}

#[tauri::command]
pub async fn local_delete(state: S<'_>, paths: Vec<String>, permanently: bool) -> AppResult<()> {
    state.local_delete(paths, permanently).await
}

#[tauri::command]
pub async fn remote_open(
    state: S<'_>,
    session_id: String,
    adopt_session: bool,
) -> AppResult<RemoteOpened> {
    state.remote_open(&session_id, adopt_session).await
}

#[tauri::command]
pub async fn remote_close(state: S<'_>, session_id: String) -> AppResult<()> {
    state.remote_close(&session_id).await
}

#[tauri::command]
pub async fn remote_list(state: S<'_>, session_id: String, path: String) -> AppResult<Listing> {
    state.remote_list(&session_id, &path).await
}

#[tauri::command]
pub async fn remote_mkdir(
    state: S<'_>,
    session_id: String,
    parent: String,
    name: String,
) -> AppResult<String> {
    state.remote_mkdir(&session_id, &parent, &name).await
}

#[tauri::command]
pub async fn remote_rename(
    state: S<'_>,
    session_id: String,
    path: String,
    new_name: String,
) -> AppResult<String> {
    state.remote_rename(&session_id, &path, &new_name).await
}

#[tauri::command]
pub async fn remote_delete(
    state: S<'_>,
    session_id: String,
    paths: Vec<String>,
    confirm_name: Option<String>,
) -> AppResult<()> {
    state.remote_delete(&session_id, paths, confirm_name).await
}

#[tauri::command]
pub async fn transfer_start(
    state: S<'_>,
    session_id: String,
    direction: Direction,
    sources: Vec<String>,
    destination: String,
) -> AppResult<TransferInfo> {
    state
        .inner()
        .transfer_start(&session_id, direction, sources, destination)
        .await
}

#[tauri::command]
pub async fn transfer_resolve_conflict(
    state: S<'_>,
    transfer_id: String,
    conflict_id: String,
    decision: ConflictDecision,
    apply_to_all: bool,
) -> AppResult<()> {
    state
        .transfer_resolve_conflict(&transfer_id, &conflict_id, decision, apply_to_all)
        .await
}

#[tauri::command]
pub async fn transfer_cancel(state: S<'_>, id: String) -> AppResult<()> {
    state.transfer_cancel(&id).await
}

#[tauri::command]
pub async fn transfer_cancel_all(state: S<'_>) -> AppResult<()> {
    state.transfer_cancel_all().await
}

#[tauri::command]
pub async fn transfer_retry(state: S<'_>, id: String) -> AppResult<TransferInfo> {
    state.inner().transfer_retry(&id).await
}

#[tauri::command]
pub async fn transfer_results(state: S<'_>, id: String) -> AppResult<Vec<ItemResult>> {
    state.transfer_results(&id).await
}

#[tauri::command]
pub async fn transfer_dismiss(state: S<'_>, id: Option<String>) -> AppResult<()> {
    state.transfer_dismiss(id).await
}

#[tauri::command]
pub async fn transfers_list(state: S<'_>) -> AppResult<Vec<TransferInfo>> {
    state.transfers_list().await
}

// ----- monitor --------------------------------------------------------------

struct MonitorChannel(tauri::ipc::Channel<crate::services::monitor::MonitorEvent>);

impl crate::services::monitor::MonitorSink for MonitorChannel {
    fn send(&self, event: crate::services::monitor::MonitorEvent) -> bool {
        self.0.send(event).is_ok()
    }
}

/// Starts sampling a session. Only the session is chosen here: the commands
/// run on the server come from the backend catalogue (RF-MON-03).
#[tauri::command]
pub async fn monitor_start(
    state: S<'_>,
    session_id: String,
    adopt_session: bool,
    events: tauri::ipc::Channel<crate::services::monitor::MonitorEvent>,
) -> AppResult<()> {
    state
        .inner()
        .monitor_start(&session_id, adopt_session, Arc::new(MonitorChannel(events)))
        .await
}

#[tauri::command]
pub async fn monitor_stop(state: S<'_>, session_id: String) -> AppResult<()> {
    state.monitor_stop(&session_id).await
}

// ----- history ----------------------------------------------------------------

use crate::services::history::{CommandHistory, ExportFormat, ExportResult};
use sshm_core::activity::{ActivityEvent as HistoryEvent, ActivityPage, ActivityQuery, ClearScope};

#[tauri::command]
pub async fn activity_query(state: S<'_>, query: ActivityQuery) -> AppResult<ActivityPage> {
    state.activity_query(query).await
}

#[tauri::command]
pub async fn activity_get(state: S<'_>, id: String) -> AppResult<HistoryEvent> {
    state.activity_get(&id).await
}

#[tauri::command]
pub async fn activity_servers(state: S<'_>) -> AppResult<Vec<String>> {
    state.activity_servers().await
}

#[tauri::command]
pub async fn activity_clear(state: S<'_>, scope: ClearScope) -> AppResult<u32> {
    state.activity_clear(scope).await
}

/// Asks where to save with the native dialog (opened by the backend: the
/// WebView gets no file system access), then writes the export. `None`:
/// the user cancelled. `SSHM_E2E_EXPORT_DIR` skips the dialog (automated
/// tests cannot drive it).
#[tauri::command]
pub async fn activity_export<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: S<'_>,
    format: ExportFormat,
    query: ActivityQuery,
    include_commands: bool,
) -> AppResult<Option<ExportResult>> {
    use tauri_plugin_dialog::DialogExt;
    state.require_unlocked().await?;
    let ext = match format {
        ExportFormat::Csv => "csv",
        ExportFormat::Json => "json",
    };
    let stamp = sshm_core::time::now_ms() / 1000;
    let name = format!("workshell-history-{stamp}.{ext}");
    let path = match std::env::var_os("SSHM_E2E_EXPORT_DIR").filter(|v| !v.is_empty()) {
        Some(dir) => Some(std::path::PathBuf::from(dir).join(&name)),
        None => tokio::task::spawn_blocking(move || {
            let mut d = app
                .dialog()
                .file()
                .set_file_name(&name)
                .add_filter(ext.to_uppercase(), &[ext]);
            if let Some(dl) =
                directories::UserDirs::new().and_then(|u| u.download_dir().map(|p| p.to_path_buf()))
            {
                d = d.set_directory(dl);
            }
            d.blocking_save_file()
        })
        .await
        .map_err(|e| sshm_core::AppError::internal("dialog", e))?
        .and_then(|p| p.into_path().ok()),
    };
    match path {
        Some(p) => state
            .activity_export_to(p, format, query, include_commands)
            .await
            .map(Some),
        None => Ok(None),
    }
}

#[tauri::command]
pub async fn command_history(
    state: S<'_>,
    server: Option<String>,
    text: String,
) -> AppResult<CommandHistory> {
    state.command_history(server, text).await
}

#[tauri::command]
pub async fn command_history_clear(state: S<'_>) -> AppResult<u32> {
    state.command_history_clear().await
}

// ----- local data ---------------------------------------------------------------

use crate::services::data::{BackupResult, ConnectionsExport, DataInfo};

/// The folder the automated tests use instead of a dialog.
fn e2e_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("SSHM_E2E_EXPORT_DIR")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
}

fn downloads() -> Option<std::path::PathBuf> {
    directories::UserDirs::new().and_then(|u| u.download_dir().map(|p| p.to_path_buf()))
}

#[tauri::command]
pub async fn data_info(state: S<'_>) -> AppResult<DataInfo> {
    state.data_info().await
}

/// Asks for a folder (native dialog opened here) and writes the backup in a
/// new subfolder. `None`: cancelled.
#[tauri::command]
pub async fn data_backup<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: S<'_>,
) -> AppResult<Option<BackupResult>> {
    use tauri_plugin_dialog::DialogExt;
    state.require_unlocked().await?;
    let dir = match e2e_dir() {
        Some(d) => Some(d),
        None => tokio::task::spawn_blocking(move || {
            let mut d = app.dialog().file();
            if let Some(dl) = downloads() {
                d = d.set_directory(dl);
            }
            d.blocking_pick_folder()
        })
        .await
        .map_err(|e| sshm_core::AppError::internal("dialog", e))?
        .and_then(|p| p.into_path().ok()),
    };
    match dir {
        Some(d) => state.data_backup_to(d).await.map(Some),
        None => Ok(None),
    }
}

#[tauri::command]
pub async fn connections_export<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: S<'_>,
) -> AppResult<Option<ConnectionsExport>> {
    use tauri_plugin_dialog::DialogExt;
    state.require_unlocked().await?;
    let name = format!(
        "workshell-connections-{}.json",
        sshm_core::time::now_ms() / 1000
    );
    let path = match e2e_dir() {
        Some(d) => Some(d.join(&name)),
        None => tokio::task::spawn_blocking(move || {
            let mut d = app
                .dialog()
                .file()
                .set_file_name(&name)
                .add_filter("JSON", &["json"]);
            if let Some(dl) = downloads() {
                d = d.set_directory(dl);
            }
            d.blocking_save_file()
        })
        .await
        .map_err(|e| sshm_core::AppError::internal("dialog", e))?
        .and_then(|p| p.into_path().ok()),
    };
    match path {
        Some(p) => state.connections_export_to(p).await.map(Some),
        None => Ok(None),
    }
}

// ----- Phase 9: port knocking and bulk operations --------------------------

#[tauri::command]
pub async fn knock_test(
    state: S<'_>,
    test_id: String,
    input: crate::model::KnockTestInput,
) -> AppResult<crate::model::KnockTestReport> {
    state.knock_test(&test_id, input).await
}

#[tauri::command]
pub async fn knock_test_cancel(state: S<'_>, test_id: String) -> AppResult<()> {
    state.knock_test_cancel(&test_id).await
}

#[tauri::command]
pub async fn bulk_command_check(
    state: S<'_>,
    command: String,
) -> AppResult<crate::model::BulkCommandCheck> {
    state.bulk_command_check(command).await
}

#[tauri::command]
pub async fn bulk_command_start(
    state: S<'_>,
    input: crate::model::BulkCommandInput,
) -> AppResult<crate::model::BulkRun> {
    state.inner().bulk_command_start(input).await
}

#[tauri::command]
pub async fn bulk_cancel(state: S<'_>, id: String) -> AppResult<()> {
    state.bulk_cancel(&id).await
}

#[tauri::command]
pub async fn bulk_runs_list(state: S<'_>) -> AppResult<Vec<crate::model::BulkRun>> {
    state.bulk_runs_list().await
}

#[tauri::command]
pub async fn bulk_run_dismiss(state: S<'_>, id: String) -> AppResult<()> {
    state.bulk_run_dismiss(&id).await
}

#[tauri::command]
pub async fn bulk_upload_start(
    state: S<'_>,
    input: crate::model::BulkUploadInput,
) -> AppResult<crate::model::BulkRun> {
    state.inner().bulk_upload_start(input).await
}

#[tauri::command]
pub async fn bulk_download_start(
    state: S<'_>,
    input: crate::model::BulkDownloadInput,
) -> AppResult<crate::model::BulkRun> {
    state.inner().bulk_download_start(input).await
}

#[tauri::command]
pub async fn bulk_retry_transfers(state: S<'_>, id: String) -> AppResult<crate::model::BulkRun> {
    state.inner().bulk_retry_transfers(&id).await
}
