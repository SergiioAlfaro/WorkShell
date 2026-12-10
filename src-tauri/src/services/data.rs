//! Local data management (RF-CFG-08) and connection export (RF-CONN-13).

use std::path::{Path, PathBuf};

use serde::Serialize;
use sshm_core::activity::{ActivityCategory, ActivityEvent, Outcome, Severity};
use sshm_core::{AppError, AppResult, ErrorCode, time};
use ts_rs::TS;

use crate::state::AppState;

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DataInfo {
    pub data_dir: String,
    pub state_dir: String,
    pub cache_dir: String,
    /// Encrypted database (with its write-ahead log).
    #[ts(type = "number")]
    pub database_bytes: u64,
    #[ts(type = "number")]
    pub logs_bytes: u64,
    #[ts(type = "number")]
    pub cache_bytes: u64,
    /// SSH Manager folders or files left untouched next to WorkShell's own
    /// (never deleted automatically; see the migration guide).
    pub legacy_paths: Vec<String>,
    /// Folders taken over from SSH Manager at this start.
    pub migrated_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BackupResult {
    /// Folder holding the backup.
    pub path: String,
    #[ts(type = "number")]
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConnectionsExport {
    pub path: String,
    pub connections: u32,
    pub groups: u32,
}

fn size_of(path: &Path) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::read_dir(path)
            .map(|it| it.flatten().map(|e| size_of(&e.path())).sum())
            .unwrap_or(0),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

fn io_err(e: &std::io::Error) -> AppError {
    tracing::warn!(kind = ?e.kind(), "data export failed");
    AppError::new(ErrorCode::ExportFailed)
}

const BACKUP_README: &str = "WorkShell backup\n\
================\n\n\
workshell.db    the encrypted database (SQLCipher, same key as the original)\n\
vault.json      the key material, protected by your master password\n\
known_hosts     the host keys you accepted\n\n\
Both the database and the vault are needed, and only your master password\n\
opens them. To restore: close WorkShell, copy these three files into the\n\
data folder shown in Settings > Data (replacing the ones there) and start\n\
WorkShell again. Backups made by SSH Manager (0.10.0 or earlier) contain\n\
ssh-manager.db instead: copy it with that name and WorkShell renames it at\n\
start, if there is no workshell.db in the folder.\n";

impl AppState {
    pub async fn data_info(&self) -> AppResult<DataInfo> {
        self.require_unlocked().await?;
        let p = self.paths.clone();
        let m = self.migration.clone();
        tokio::task::spawn_blocking(move || {
            let db = p.database_file();
            let wal = PathBuf::from(format!("{}-wal", db.display()));
            DataInfo {
                data_dir: p.data_dir.display().to_string(),
                state_dir: p.state_dir.display().to_string(),
                cache_dir: p.cache_dir.display().to_string(),
                database_bytes: size_of(&db) + size_of(&wal),
                logs_bytes: size_of(&p.logs_dir()),
                cache_bytes: size_of(&p.cache_dir),
                legacy_paths: m
                    .legacy_left
                    .iter()
                    .map(|x| x.display().to_string())
                    .collect(),
                migrated_paths: m.moved.iter().map(|x| x.display().to_string()).collect(),
            }
        })
        .await
        .map_err(|e| AppError::internal("blocking task", e))
    }

    /// Writes an encrypted backup into a new folder inside `parent`. The
    /// database copy is made by SQLCipher itself (`sqlcipher_export` into a
    /// database attached without a key clause, so it keeps the same key):
    /// consistent even while the application is running, and never in clear.
    pub async fn data_backup_to(&self, parent: PathBuf) -> AppResult<BackupResult> {
        let h = self.require_unlocked().await?;
        if !parent.is_absolute() || !parent.is_dir() {
            return Err(AppError::invalid("path", "not_a_folder"));
        }
        let stamp = time::now_ms() / 1000;
        let dir = parent.join(format!("workshell-backup-{stamp}"));
        sshm_core::fsutil::ensure_private_dir(&dir).map_err(|e| io_err(&e))?;
        let db_copy = dir.join(sshm_core::paths::DB_FILE);
        let target = db_copy.to_string_lossy().into_owned();
        if target.contains('\'') {
            return Err(AppError::invalid("path", "unsupported_character"));
        }
        h.store
            .call(move |c| {
                let err = |e| AppError::internal("backup", e);
                // sqlcipher_export copies schema and data but not the schema
                // version, which the migrations need.
                let version: i64 = c
                    .query_row("PRAGMA user_version", [], |r| r.get(0))
                    .map_err(err)?;
                c.execute_batch(&format!(
                    "ATTACH DATABASE '{target}' AS backup; SELECT sqlcipher_export('backup'); \
                     PRAGMA backup.user_version = {version}; DETACH DATABASE backup;"
                ))
                .map_err(err)
            })
            .await?;
        let p = self.paths.clone();
        let d = dir.clone();
        let bytes = tokio::task::spawn_blocking(move || -> std::io::Result<u64> {
            use std::os::unix::fs::OpenOptionsExt;
            let copy = |from: &Path, name: &str| -> std::io::Result<()> {
                if !from.exists() {
                    return Ok(());
                }
                let data = std::fs::read(from)?;
                let mut f = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(d.join(name))?;
                std::io::Write::write_all(&mut f, &data)?;
                f.sync_all()
            };
            // Created by SQLite: private whatever the umask.
            std::fs::set_permissions(
                d.join(sshm_core::paths::DB_FILE),
                std::os::unix::fs::PermissionsExt::from_mode(0o600),
            )?;
            copy(&p.vault_file(), "vault.json")?;
            copy(&p.known_hosts_file(), "known_hosts")?;
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(d.join("README.txt"))?;
            std::io::Write::write_all(&mut f, BACKUP_README.as_bytes())?;
            Ok(size_of(&d))
        })
        .await
        .map_err(|e| AppError::internal("blocking task", e))?
        .map_err(|e| io_err(&e))?;
        self.record(
            ActivityEvent::new(
                ActivityCategory::Security,
                "backup_created",
                Severity::Info,
                Outcome::Success,
            )
            .detail("bytes", bytes),
        )
        .await;
        Ok(BackupResult {
            path: dir.display().to_string(),
            bytes,
        })
    }

    /// Connections and groups as JSON, without any secret (the model holds
    /// none: only whether one is stored).
    pub async fn connections_export_to(&self, path: PathBuf) -> AppResult<ConnectionsExport> {
        self.require_unlocked().await?;
        if !path.is_absolute() {
            return Err(AppError::invalid("path", "not_absolute"));
        }
        let mut connections = self.connections_list().await?;
        // The knock sequence is a shared secret: only say whether it is used.
        for c in &mut connections {
            if let Some(k) = c.port_knocking.as_mut() {
                k.steps.clear();
            }
        }
        let groups = self.groups_list().await?;
        let doc = serde_json::json!({
            "application": format!("WorkShell {}", env!("CARGO_PKG_VERSION")),
            "format": "workshell-connections",
            "version": 1,
            "exportedAt": time::now_ms(),
            "note": "No passwords, passphrases, private keys or port knocking sequences are included.",
            "groups": groups,
            "connections": connections,
        });
        let data = serde_json::to_vec_pretty(&doc).map_err(|e| AppError::internal("json", e))?;
        let target = path.clone();
        tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            use std::os::unix::fs::OpenOptionsExt;
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&target)?;
            std::io::Write::write_all(&mut f, &data)?;
            f.sync_all()
        })
        .await
        .map_err(|e| AppError::internal("blocking task", e))?
        .map_err(|e| io_err(&e))?;
        self.record(
            ActivityEvent::new(
                ActivityCategory::Application,
                "connections_exported",
                Severity::Info,
                Outcome::Success,
            )
            .detail("connections", connections.len() as u64),
        )
        .await;
        Ok(ConnectionsExport {
            path: path.display().to_string(),
            connections: connections.len() as u32,
            groups: groups.len() as u32,
        })
    }
}
