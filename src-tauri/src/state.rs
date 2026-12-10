//! Application state and services. Commands are thin wrappers over the
//! methods here, so the lock guard and the logic are testable without a
//! window.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use secrecy::SecretString;
use sshm_core::activity::{ActivityCategory, ActivityEvent, Outcome, Severity};
use sshm_core::paths::AppPaths;
use sshm_core::{AppError, AppResult, ErrorCode, fsutil, time};
use sshm_storage::{Database, Store, repo};
use sshm_vault::{KdfParams, UnlockedKeys, VaultError, VaultState, VaultStore};
use tokio::sync::Mutex;

use sshm_core::model::SessionRecord;
use sshm_ssh::known_hosts::KnownHosts;

use crate::model::{AppSettings, DashboardSummary, LockReason, Prefs, VaultStateName, VaultStatus};
use crate::services::files::Browsers;
use crate::services::prompts::PromptBroker;
use crate::services::sessions::SessionManager;
use crate::services::terminals::TerminalManager;
use crate::services::transfers::Transfers;

/// Events recorded while locked are kept in memory (the database is
/// closed) and written at the next unlock. Bounded to avoid growth.
const MAX_PENDING_EVENTS: usize = 500;
/// Phrase the user must type to reset the vault.
pub const RESET_CONFIRMATION: &str = "RESET";

/// How vault key-derivation parameters are chosen for new passwords.
#[derive(Debug, Clone, Copy)]
pub enum KdfPolicy {
    /// Measure this machine and target the given duration (production).
    Calibrated(Duration),
    /// Fixed parameters (tests).
    Fixed(KdfParams),
}

impl KdfPolicy {
    fn params(self) -> KdfParams {
        match self {
            KdfPolicy::Calibrated(target) => KdfParams::calibrated(target),
            KdfPolicy::Fixed(p) => p,
        }
    }
}

struct Unlocked {
    keys: Arc<UnlockedKeys>,
    store: Arc<Store>,
}

/// Writes produced while locked (the database is closed), flushed at unlock.
#[derive(Debug, Clone)]
pub(crate) enum PendingWrite {
    Activity(ActivityEvent),
    History(SessionRecord),
    Transfer(repo::transfers::TransferRow),
    TransferItems(String, Vec<repo::transfers::ItemRow>),
    TransferDelete(String),
}

#[derive(Default)]
struct Inner {
    unlocked: Option<Unlocked>,
    pending: Vec<PendingWrite>,
    settings: AppSettings,
}

/// Emits an event to the frontend (Tauri in the app, a recorder in tests).
pub type EventSink = Arc<dyn Fn(&'static str, serde_json::Value) + Send + Sync>;

pub struct AppState {
    pub paths: AppPaths,
    kdf: KdfPolicy,
    inner: Mutex<Inner>,
    last_activity_ms: AtomicI64,
    prefs: std::sync::Mutex<Prefs>,
    sink: std::sync::RwLock<Option<EventSink>>,
    pub(crate) known_hosts: Arc<KnownHosts>,
    pub(crate) agent_socket: Option<std::path::PathBuf>,
    pub(crate) sessions: SessionManager,
    pub(crate) prompts: Arc<PromptBroker>,
    pub(crate) terminals: TerminalManager,
    pub(crate) browsers: Browsers,
    pub(crate) transfers: Transfers,
    pub(crate) bulk: crate::services::bulk::BulkRuns,
    /// What the start-up migration from SSH Manager did (Settings → Data).
    pub(crate) migration: sshm_core::paths::MigrationReport,
    pub(crate) monitors: crate::services::monitor::Monitors,
    /// Command history recording on (settings, unlocked); read on every
    /// keystroke, so kept outside the async lock.
    pub(crate) record_commands: std::sync::atomic::AtomicBool,
}

/// Handle to the open database, cloned out of the state so the state lock
/// is not held while queries run.
pub struct UnlockedHandle {
    pub store: Arc<Store>,
    #[allow(dead_code)] // used by Phase 3 (credential encryption)
    pub keys: Arc<UnlockedKeys>,
}

fn blocking_err(e: tokio::task::JoinError) -> AppError {
    AppError::internal("blocking task", e)
}

impl AppState {
    pub fn new(paths: AppPaths, kdf: KdfPolicy) -> AppResult<Self> {
        paths.ensure()?;
        let prefs = read_prefs(&paths);
        let known_hosts = Arc::new(KnownHosts::standard(paths.known_hosts_file()));
        let agent_socket = std::env::var_os("SSH_AUTH_SOCK")
            .filter(|v| !v.is_empty())
            .map(Into::into);
        Ok(Self {
            paths,
            kdf,
            inner: Mutex::new(Inner::default()),
            last_activity_ms: AtomicI64::new(time::now_ms()),
            prefs: std::sync::Mutex::new(prefs),
            sink: std::sync::RwLock::new(None),
            known_hosts,
            agent_socket,
            sessions: SessionManager::default(),
            prompts: Arc::new(PromptBroker::default()),
            terminals: TerminalManager::default(),
            browsers: Browsers::default(),
            transfers: Transfers::default(),
            bulk: Default::default(),
            migration: Default::default(),
            monitors: Default::default(),
            record_commands: Default::default(),
        })
    }

    /// Tests: isolated known_hosts files and agent socket.
    #[cfg(test)]
    pub(crate) fn with_ssh_env(
        mut self,
        known_hosts: KnownHosts,
        agent_socket: Option<std::path::PathBuf>,
    ) -> Self {
        self.known_hosts = Arc::new(known_hosts);
        self.agent_socket = agent_socket;
        self
    }

    pub fn with_migration(mut self, report: sshm_core::paths::MigrationReport) -> Self {
        self.migration = report;
        self
    }

    pub fn set_sink(&self, sink: EventSink) {
        *self.sink.write().expect("sink lock") = Some(sink);
    }

    pub(crate) fn emit(&self, event: &'static str, payload: impl serde::Serialize) {
        let sink = self.sink.read().expect("sink lock").clone();
        if let (Some(sink), Ok(v)) = (sink, serde_json::to_value(payload)) {
            sink(event, v);
        }
    }

    pub(crate) fn sink(&self) -> Option<EventSink> {
        self.sink.read().expect("sink lock").clone()
    }

    fn vault(&self, params: KdfParams) -> VaultStore {
        VaultStore::new(self.paths.vault_file(), params)
    }

    fn vault_for_reading(&self) -> VaultStore {
        // Parameters are only used when writing a new password.
        self.vault(KdfParams::default())
    }

    // ----- lock guard ---------------------------------------------------

    /// Returns the open database or `VAULT_LOCKED`. Every protected
    /// command goes through here.
    pub async fn require_unlocked(&self) -> AppResult<UnlockedHandle> {
        let inner = self.inner.lock().await;
        let u = inner
            .unlocked
            .as_ref()
            .ok_or_else(|| AppError::new(ErrorCode::VaultLocked))?;
        Ok(UnlockedHandle {
            store: u.store.clone(),
            keys: u.keys.clone(),
        })
    }

    pub async fn is_unlocked(&self) -> bool {
        self.inner.lock().await.unlocked.is_some()
    }

    // ----- activity -----------------------------------------------------

    pub async fn record(&self, event: ActivityEvent) {
        self.write_or_buffer(PendingWrite::Activity(event)).await;
    }

    pub(crate) async fn record_history(&self, record: SessionRecord) {
        self.write_or_buffer(PendingWrite::History(record)).await;
    }

    pub(crate) async fn write_or_buffer(&self, w: PendingWrite) {
        let store = {
            let mut inner = self.inner.lock().await;
            match &inner.unlocked {
                Some(u) => u.store.clone(),
                None => {
                    if inner.pending.len() >= MAX_PENDING_EVENTS {
                        inner.pending.remove(0);
                    }
                    inner.pending.push(w);
                    return;
                }
            }
        };
        if let Err(e) = store.call(move |c| apply_pending(c, &w)).await {
            tracing::warn!(code = ?e.code, "could not record activity");
        }
    }

    pub fn touch(&self) {
        self.last_activity_ms
            .store(time::now_ms(), Ordering::Relaxed);
    }

    // ----- vault --------------------------------------------------------

    pub async fn vault_status(&self) -> AppResult<VaultStatus> {
        if self.is_unlocked().await {
            return Ok(VaultStatus {
                state: VaultStateName::Unlocked,
                retry_after_ms: None,
            });
        }
        let vault = self.vault_for_reading();
        Ok(match vault.state() {
            VaultState::Uninitialized => VaultStatus {
                state: VaultStateName::Uninitialized,
                retry_after_ms: None,
            },
            VaultState::Locked => VaultStatus {
                state: VaultStateName::Locked,
                retry_after_ms: vault.retry_after_ms().map_err(AppError::from)?,
            },
        })
    }

    pub async fn initialize(
        &self,
        password: SecretString,
        confirmation: SecretString,
    ) -> AppResult<VaultStatus> {
        use secrecy::ExposeSecret;
        if password.expose_secret() != confirmation.expose_secret() {
            return Err(AppError::new(ErrorCode::PasswordMismatch));
        }
        drop(confirmation);
        let kdf = self.kdf;
        let vault_path = self.paths.vault_file();
        let db_path = self.paths.database_file();
        let (keys, db) = tokio::task::spawn_blocking(move || -> AppResult<_> {
            let vault = VaultStore::new(vault_path, kdf.params());
            if vault.state() != VaultState::Uninitialized {
                return Err(VaultError::AlreadyInitialized.into());
            }
            // A database without a vault is unreadable leftover: remove it.
            remove_database_files(&db_path)?;
            let keys = vault.initialize(&password)?;
            let db = Database::open(&db_path, keys.database_key().expose())?;
            Ok((keys, db))
        })
        .await
        .map_err(blocking_err)??;

        self.finish_unlock(keys, db, 0).await?;
        self.record(ActivityEvent::new(
            ActivityCategory::Security,
            "vault_created",
            Severity::Info,
            Outcome::Success,
        ))
        .await;
        tracing::info!("vault created");
        Ok(VaultStatus {
            state: VaultStateName::Unlocked,
            retry_after_ms: None,
        })
    }

    pub async fn unlock(&self, password: SecretString) -> AppResult<VaultStatus> {
        if self.is_unlocked().await {
            return Ok(VaultStatus {
                state: VaultStateName::Unlocked,
                retry_after_ms: None,
            });
        }
        let vault = self.vault_for_reading();
        let db_path = self.paths.database_file();
        let result = tokio::task::spawn_blocking(move || -> AppResult<_> {
            let outcome = vault.unlock(&password)?;
            let db = Database::open(&db_path, outcome.keys.database_key().expose())?;
            Ok((outcome.keys, db, outcome.failed_attempts_before))
        })
        .await
        .map_err(blocking_err)?;

        match result {
            Ok((keys, db, failed_before)) => {
                self.finish_unlock(keys, db, failed_before).await?;
                let mut ev = ActivityEvent::new(
                    ActivityCategory::Security,
                    "vault_unlocked",
                    Severity::Info,
                    Outcome::Success,
                );
                if failed_before > 0 {
                    ev = ev.detail("failed_attempts_before", failed_before);
                    ev.severity = Severity::Warning;
                }
                self.record(ev).await;
                tracing::info!(failed_before, "vault unlocked");
                Ok(VaultStatus {
                    state: VaultStateName::Unlocked,
                    retry_after_ms: None,
                })
            }
            Err(e) => {
                if e.code == ErrorCode::VaultWrongPassword {
                    self.record(ActivityEvent::new(
                        ActivityCategory::Security,
                        "vault_unlock_failed",
                        Severity::Warning,
                        Outcome::Failure,
                    ))
                    .await;
                    tracing::warn!("unlock failed: wrong password");
                } else {
                    tracing::warn!(code = ?e.code, "unlock failed");
                }
                Err(e)
            }
        }
    }

    async fn finish_unlock(&self, keys: UnlockedKeys, db: Database, _failed: u32) -> AppResult<()> {
        let store = Arc::new(Store::spawn(db));
        let settings_map = store.call(|c| repo::settings::get_all(c)).await?;
        let settings = AppSettings::from_map(&settings_map);
        let pending = {
            let mut inner = self.inner.lock().await;
            inner.settings = settings.clone();
            inner.unlocked = Some(Unlocked {
                keys: Arc::new(keys),
                store: store.clone(),
            });
            std::mem::take(&mut inner.pending)
        };
        if !pending.is_empty() {
            store
                .call(move |c| {
                    let tx = c.transaction().map_err(|e| AppError::internal("tx", e))?;
                    for w in &pending {
                        apply_pending(&tx, w)?;
                    }
                    tx.commit().map_err(|e| AppError::internal("tx", e))
                })
                .await?;
        }
        self.record_commands
            .store(settings.command_history_enabled, Ordering::SeqCst);
        self.apply_retention().await?;
        // Transfers: 90-day retention (DATABASE_DESIGN §4), then the queue.
        let cutoff = time::now_ms() - 90 * 86_400_000;
        let _ = store
            .call(move |c| repo::transfers::purge_older_than(c, cutoff))
            .await;
        self.transfers.set_limit(settings.transfers_max_parallel);
        self.load_saved_transfers().await;
        self.touch();
        Ok(())
    }

    /// Locks: drops the keys and closes the database (SQLCipher wipes its
    /// key copy on close). Returns false if it was already locked.
    pub async fn lock(&self, reason: LockReason) -> bool {
        let (was_unlocked, keep_sessions) = {
            let mut inner = self.inner.lock().await;
            (
                inner.unlocked.take().is_some(),
                inner.settings.keep_sessions_on_lock,
            )
        };
        self.record_commands.store(false, Ordering::SeqCst);
        // Pending questions are cancelled: nobody can answer them while locked.
        self.prompts.cancel_all();
        // Nothing is streamed to the WebView while locked; output keeps
        // being buffered and is replayed after unlocking.
        self.terminals.detach_all();
        self.close_all_browsers().await;
        self.stop_all_monitors().await;
        // Bulk commands need someone watching them (ADR-49).
        self.bulk.cancel_commands();
        if was_unlocked && !keep_sessions {
            self.close_all_sessions().await;
        }
        if was_unlocked {
            let action = match reason {
                LockReason::Manual => "vault_locked_manual",
                LockReason::Inactivity => "vault_locked_inactivity",
                LockReason::Reset => "vault_reset",
            };
            self.record(ActivityEvent::new(
                ActivityCategory::Security,
                action,
                Severity::Info,
                Outcome::Success,
            ))
            .await;
            tracing::info!(?reason, "application locked");
        }
        was_unlocked
    }

    pub async fn change_password(
        &self,
        current: SecretString,
        new: SecretString,
        confirmation: SecretString,
    ) -> AppResult<()> {
        use secrecy::ExposeSecret;
        self.require_unlocked().await?;
        if new.expose_secret() != confirmation.expose_secret() {
            return Err(AppError::new(ErrorCode::PasswordMismatch));
        }
        drop(confirmation);
        let kdf = self.kdf;
        let path = self.paths.vault_file();
        let result = tokio::task::spawn_blocking(move || {
            VaultStore::new(path, kdf.params()).change_password(&current, &new)
        })
        .await
        .map_err(blocking_err)?;
        let ok = result.is_ok();
        self.record(ActivityEvent::new(
            ActivityCategory::Security,
            "master_password_changed",
            if ok {
                Severity::Info
            } else {
                Severity::Warning
            },
            if ok {
                Outcome::Success
            } else {
                Outcome::Failure
            },
        ))
        .await;
        result.map_err(AppError::from)
    }

    /// Deletes the vault and the encrypted database. Without the master
    /// password the database is unreadable, so everything in it is lost.
    pub async fn reset(&self, confirmation: &str) -> AppResult<VaultStatus> {
        if confirmation != RESET_CONFIRMATION {
            return Err(AppError::new(ErrorCode::ResetConfirmationInvalid));
        }
        self.prompts.cancel_all();
        self.record_commands.store(false, Ordering::SeqCst);
        self.transfers.cancel_all();
        self.bulk.clear();
        self.close_all_browsers().await;
        self.stop_all_monitors().await;
        self.close_all_terminals().await;
        self.close_all_sessions().await;
        {
            let mut inner = self.inner.lock().await;
            inner.unlocked = None; // closes the database before deleting it
            inner.pending.clear();
            inner.settings = AppSettings::default();
        }
        let vault = self.vault_for_reading();
        let db_path = self.paths.database_file();
        tokio::task::spawn_blocking(move || -> AppResult<()> {
            vault.reset()?;
            remove_database_files(&db_path)?;
            Ok(())
        })
        .await
        .map_err(blocking_err)??;
        tracing::warn!("vault reset: all local data deleted");
        Ok(VaultStatus {
            state: VaultStateName::Uninitialized,
            retry_after_ms: None,
        })
    }

    // ----- settings -----------------------------------------------------

    pub async fn settings_get(&self) -> AppResult<AppSettings> {
        self.require_unlocked().await?;
        Ok(self.inner.lock().await.settings.clone())
    }

    pub async fn settings_update(&self, settings: AppSettings) -> AppResult<AppSettings> {
        let h = self.require_unlocked().await?;
        settings.validate()?;
        let entries = settings.to_entries();
        let now = time::now_ms();
        h.store
            .call(move |c| {
                for (k, v) in &entries {
                    repo::settings::set(c, k, v, now)?;
                }
                Ok(())
            })
            .await?;
        self.inner.lock().await.settings = settings.clone();
        self.transfers.set_limit(settings.transfers_max_parallel);
        // Turning the command history off stops recording at once.
        self.record_commands
            .store(settings.command_history_enabled, Ordering::SeqCst);
        self.apply_retention().await?;
        Ok(settings)
    }

    pub(crate) async fn settings_snapshot(&self) -> AppSettings {
        self.inner.lock().await.settings.clone()
    }

    pub async fn auto_lock_minutes(&self) -> Option<u32> {
        let inner = self.inner.lock().await;
        inner
            .unlocked
            .as_ref()
            .map(|_| inner.settings.auto_lock_minutes)
    }

    pub fn idle_ms(&self) -> i64 {
        time::now_ms() - self.last_activity_ms.load(Ordering::Relaxed)
    }

    // ----- activity & dashboard ----------------------------------------

    pub async fn activity_recent(
        &self,
        limit: u32,
        only_errors: bool,
    ) -> AppResult<Vec<ActivityEvent>> {
        let h = self.require_unlocked().await?;
        let limit = limit.clamp(1, 200);
        let min = only_errors.then_some(Severity::Error);
        h.store
            .call(move |c| repo::activity::recent(c, limit, min))
            .await
    }

    pub async fn dashboard_summary(&self) -> AppResult<DashboardSummary> {
        let h = self.require_unlocked().await?;
        let (recent_activity, recent_errors) = h
            .store
            .call(|c| {
                Ok((
                    repo::activity::recent(c, 8, None)?,
                    repo::activity::recent(c, 5, Some(Severity::Warning))?,
                ))
            })
            .await?;
        let rows = h.store.call(|c| repo::connections::list(c)).await?;
        let mut all: Vec<_> = rows.into_iter().map(|r| r.connection).collect();
        let favorites: Vec<_> = all.iter().filter(|c| c.is_favorite).cloned().collect();
        let servers_total = all.len() as u32;
        all.retain(|c| c.last_connected_at.is_some());
        all.sort_by_key(|c| std::cmp::Reverse(c.last_connected_at));
        all.truncate(5);
        // Transfers arrive in Phase 5: truthfully zero until then.
        Ok(DashboardSummary {
            favorites_total: favorites.len() as u32,
            favorites: favorites.into_iter().take(8).collect(),
            recent_connections: all,
            servers_total,
            active_sessions: self.sessions.connected_count(),
            transfers_running: self.transfers.active_count(),
            recent_activity,
            recent_errors,
        })
    }

    // ----- preferences (readable while locked) --------------------------

    pub fn prefs_get(&self) -> Prefs {
        self.prefs.lock().expect("prefs lock").clone()
    }

    pub fn prefs_set(&self, prefs: Prefs) -> AppResult<Prefs> {
        prefs.validate()?;
        let json = serde_json::to_vec_pretty(&prefs).map_err(|e| AppError::internal("prefs", e))?;
        fsutil::write_atomic_private(&self.paths.prefs_file(), &json)?;
        *self.prefs.lock().expect("prefs lock") = prefs.clone();
        Ok(prefs)
    }
}

fn apply_pending(c: &sshm_storage::Connection, w: &PendingWrite) -> AppResult<()> {
    match w {
        PendingWrite::Activity(e) => repo::activity::insert(c, e),
        PendingWrite::History(r) => repo::history::insert(c, r),
        PendingWrite::Transfer(r) => repo::transfers::upsert(c, r),
        PendingWrite::TransferItems(id, items) => repo::transfers::put_items(c, id, items),
        PendingWrite::TransferDelete(id) => repo::transfers::delete(c, id).map(|_| ()),
    }
}

fn read_prefs(paths: &AppPaths) -> Prefs {
    std::fs::read(paths.prefs_file())
        .ok()
        .and_then(|b| serde_json::from_slice::<Prefs>(&b).ok())
        .filter(|p| p.validate().is_ok())
        .unwrap_or_default()
}

fn remove_database_files(db: &std::path::Path) -> std::io::Result<()> {
    let dir = db.parent().unwrap_or(std::path::Path::new("."));
    let name = db
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let fname = entry.file_name().to_string_lossy().into_owned();
        // db, db-wal, db-shm, db-journal and pre-migration backups.
        if fname == name
            || fname.starts_with(&format!("{name}-"))
            || fname.starts_with(&format!("{name}.bak-"))
        {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

impl AppState {
    /// Locks if the configured inactivity time has passed. Returns true if
    /// it locked now.
    pub async fn lock_if_idle(&self) -> bool {
        match self.auto_lock_minutes().await {
            Some(minutes) if minutes > 0 && self.idle_ms() >= i64::from(minutes) * 60_000 => {
                self.lock(LockReason::Inactivity).await
            }
            _ => false,
        }
    }

    #[cfg(test)]
    pub(crate) fn backdate_activity(&self, ms: i64) {
        self.last_activity_ms.fetch_sub(ms, Ordering::Relaxed);
    }
}

/// Background task: checks every 5 s and locks after the configured inactivity.
pub async fn inactivity_watcher<F: Fn(LockReason) + Send + 'static>(
    state: Arc<AppState>,
    on_lock: F,
) {
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    loop {
        tick.tick().await;
        if state.lock_if_idle().await {
            on_lock(LockReason::Inactivity);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    pub(crate) fn paths_of(st: &super::AppState) -> sshm_core::paths::AppPaths {
        st.paths.clone()
    }
}
