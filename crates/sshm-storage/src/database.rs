//! Opening and keying the SQLCipher database.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use sshm_core::{AppError, ErrorCode};
use zeroize::Zeroizing;

use crate::migrations;

/// Number of pre-migration backups kept next to the database.
const BACKUPS_KEPT: usize = 3;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// Wrong key, not a database, or an authentication (HMAC) failure.
    #[error("database unreadable or corrupt")]
    Corrupt,
    #[error("sqlcipher not available")]
    NoCipher,
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("migration failed")]
    Migration,
    #[error("io")]
    Io(#[from] std::io::Error),
}

impl From<StorageError> for AppError {
    fn from(e: StorageError) -> Self {
        match e {
            StorageError::Corrupt => AppError::new(ErrorCode::StorageCorrupt),
            StorageError::Io(io) => io.into(),
            other => {
                tracing::error!(error = %other, "storage error");
                AppError::new(ErrorCode::StorageError)
            }
        }
    }
}

fn is_corruption(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(rusqlite::ErrorCode::NotADatabase) | Some(rusqlite::ErrorCode::DatabaseCorrupt)
    )
}

pub struct Database {
    conn: Connection,
    path: PathBuf,
}

impl Database {
    /// Opens (creating if needed) the database encrypted with the 32-byte
    /// raw `key` (SQLCipher raw-key mode: no extra KDF, the key already
    /// comes from Argon2id + HKDF), then applies pending migrations.
    pub fn open(path: &Path, key: &[u8; 32]) -> Result<Self, StorageError> {
        let existed = path.exists();
        if !existed {
            // Create it private first; SQLite gives the -wal/-shm files the
            // same permissions as the database file.
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path)?;
        }
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let pragma = Zeroizing::new(format!("PRAGMA key = \"x'{}'\";", hex::encode(key)));
        conn.execute_batch(&pragma)?;
        drop(pragma);

        let cipher: Option<String> = conn
            .query_row("PRAGMA cipher_version", [], |r| r.get(0))
            .ok();
        if cipher.as_deref().unwrap_or("").is_empty() {
            return Err(StorageError::NoCipher);
        }
        // First real read: fails here on a wrong key or a corrupt file.
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })
        .map_err(|e| {
            if is_corruption(&e) {
                StorageError::Corrupt
            } else {
                e.into()
            }
        })?;

        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA secure_delete = ON;
             PRAGMA busy_timeout = 5000;",
        )?;

        let mut db = Self {
            conn,
            path: path.to_owned(),
        };
        db.migrate(existed)?;
        Ok(db)
    }

    fn migrate(&mut self, existed: bool) -> Result<(), StorageError> {
        let migrations = migrations::all();
        let current: i64 = self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?;
        let target = migrations::all()
            .pending_migrations(&self.conn)
            .map_err(|_| StorageError::Migration)?;
        if existed && current > 0 && target > 0 {
            self.backup_before_migration(current)?;
        }
        migrations.to_latest(&mut self.conn).map_err(|e| {
            tracing::error!(error = %e, "migration failed");
            StorageError::Migration
        })
    }

    fn backup_before_migration(&self, version: i64) -> Result<(), StorageError> {
        self.conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        let backup = self.path.with_extension(format!("db.bak-v{version}"));
        std::fs::copy(&self.path, &backup)?;
        tracing::info!(version, "database backed up before migration");
        // Keep only the newest backups.
        let dir = self.path.parent().unwrap_or(Path::new("."));
        let stem = self
            .path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut backups: Vec<_> = std::fs::read_dir(dir)?
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(&format!("{stem}.bak-v"))
            })
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        backups.sort();
        while backups.len() > BACKUPS_KEPT {
            let (_, p) = backups.remove(0);
            let _ = std::fs::remove_file(p);
        }
        Ok(())
    }

    /// Verifies page HMACs and SQLite structure.
    pub fn integrity_ok(&self) -> Result<bool, StorageError> {
        let mut stmt = self.conn.prepare("PRAGMA cipher_integrity_check")?;
        let problems: Vec<String> = stmt
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        if !problems.is_empty() {
            return Ok(false);
        }
        let ok: String = self
            .conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        Ok(ok == "ok")
    }

    pub fn conn(&mut self) -> &mut Connection {
        &mut self.conn
    }

    pub fn schema_version(&self) -> Result<i64, StorageError> {
        Ok(self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [7u8; 32];

    #[test]
    fn creates_encrypted_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let mut db = Database::open(&path, &KEY).unwrap();
        db.conn()
            .execute(
                "INSERT INTO settings VALUES ('marker', '\"PLAINTEXT-MARKER-123\"', 0)",
                [],
            )
            .unwrap();
        assert_eq!(db.schema_version().unwrap(), 6);
        assert!(db.integrity_ok().unwrap());
        drop(db);
        let raw = std::fs::read(&path).unwrap();
        assert!(
            !raw.starts_with(b"SQLite format 3"),
            "header must be encrypted"
        );
        assert!(!raw.windows(20).any(|w| w == b"PLAINTEXT-MARKER-123"));
        assert!(
            !raw.windows(8).any(|w| w == b"settings"),
            "schema must be encrypted"
        );
    }

    #[test]
    fn wrong_key_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        drop(Database::open(&path, &KEY).unwrap());
        assert!(matches!(
            Database::open(&path, &[8u8; 32]),
            Err(StorageError::Corrupt)
        ));
        assert!(Database::open(&path, &KEY).is_ok());
    }

    #[test]
    fn tampering_is_detected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        {
            let mut db = Database::open(&path, &KEY).unwrap();
            let c = db.conn();
            for i in 0..200 {
                c.execute(
                    "INSERT INTO settings VALUES (?1, '\"v\"', 0)",
                    [format!("k{i}")],
                )
                .unwrap();
            }
            c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
        }
        let mut raw = std::fs::read(&path).unwrap();
        assert!(raw.len() > 8192);
        raw[4096 + 200] ^= 0x01; // inside page 2
        std::fs::write(&path, raw).unwrap();
        let result = Database::open(&path, &KEY).and_then(|mut db| {
            let n: rusqlite::Result<i64> =
                db.conn()
                    .query_row("SELECT count(*) FROM settings", [], |r| r.get(0));
            match n {
                Ok(_) => Ok(db.integrity_ok()?),
                Err(e) if is_corruption(&e) => Err(StorageError::Corrupt),
                Err(e) => Err(e.into()),
            }
        });
        assert!(
            matches!(result, Err(StorageError::Corrupt) | Ok(false)),
            "tampering must be detected"
        );
    }

    #[test]
    fn reopening_does_not_remigrate() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        drop(Database::open(&path, &KEY).unwrap());
        let db = Database::open(&path, &KEY).unwrap();
        assert_eq!(db.schema_version().unwrap(), 6);
        let backups = std::fs::read_dir(dir.path()).unwrap().filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains(".bak-")
        });
        assert_eq!(backups.count(), 0);
    }
}

#[cfg(test)]
mod migration_tests {
    use super::*;

    /// A v1 database (Phase 2) upgrades to the latest version, keeping its
    /// data and leaving a backup.
    #[test]
    fn upgrades_v1_with_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .unwrap();
            let mut conn = Connection::open(&path).unwrap();
            conn.execute_batch("PRAGMA key = \"x'0909090909090909090909090909090909090909090909090909090909090909'\";").unwrap();
            let v1 = rusqlite_migration::Migrations::new(migrations::all_for_tests()[..1].to_vec());
            v1.to_latest(&mut conn).unwrap();
            conn.execute("INSERT INTO settings VALUES ('k', '1', 0)", [])
                .unwrap();
        }
        let mut db = Database::open(&path, &[9u8; 32]).unwrap();
        assert_eq!(db.schema_version().unwrap(), 6);
        let v: String = db
            .conn()
            .query_row("SELECT value FROM settings WHERE key='k'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, "1");
        assert!(
            dir.path().join("t.db.bak-v1").exists(),
            "backup before migrating"
        );
    }
}
