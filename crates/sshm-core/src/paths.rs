//! Application directories following the XDG base directory specification.
//!
//! `SSHM_DATA_DIR`, `SSHM_STATE_DIR` and `SSHM_CACHE_DIR` override the
//! defaults (used by tests and for portable setups).

use std::path::{Path, PathBuf};

use crate::fsutil;
use crate::migration::{self, DbOutcome, DirOutcome};

pub const APP_DIR: &str = "workshell";
pub const DB_FILE: &str = "workshell.db";

/// What the start-up migration from SSH Manager did (shown in Settings →
/// Local data and written to the log).
#[derive(Debug, Clone, Default)]
pub struct MigrationReport {
    /// Folders renamed from the SSH Manager name.
    pub moved: Vec<PathBuf>,
    /// SSH Manager folders or files left untouched next to WorkShell's own
    /// (both existed, or the rename failed).
    pub legacy_left: Vec<PathBuf>,
    /// The database file was renamed to `workshell.db`.
    pub db_renamed: bool,
    /// Error messages (no data was changed by a failed step).
    pub errors: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub state_dir: PathBuf,
    pub cache_dir: PathBuf,
}

impl AppPaths {
    /// Resolves the directories from the environment.
    pub fn from_env() -> std::io::Result<Self> {
        let base = directories::BaseDirs::new()
            .ok_or_else(|| std::io::Error::other("no home directory"))?;
        let data_dir = env_dir("SSHM_DATA_DIR").unwrap_or_else(|| base.data_dir().join(APP_DIR));
        let state_dir = env_dir("SSHM_STATE_DIR").unwrap_or_else(|| {
            base.state_dir()
                .map(|d| d.join(APP_DIR))
                .unwrap_or_else(|| base.home_dir().join(".local/state").join(APP_DIR))
        });
        let cache_dir = env_dir("SSHM_CACHE_DIR").unwrap_or_else(|| base.cache_dir().join(APP_DIR));
        Ok(Self {
            data_dir,
            state_dir,
            cache_dir,
        })
    }

    /// Like [`AppPaths::from_env`], migrating SSH Manager's folders and
    /// database file first (see [`crate::migration`]). Folders given with
    /// the environment variables are used as they are; only the database
    /// file inside them is renamed.
    ///
    /// If SSH Manager is running, nothing is moved: its folders are used as
    /// they are (two processes sharing them was already possible before)
    /// and the migration happens at a later start.
    pub fn from_env_migrating() -> std::io::Result<(Self, MigrationReport)> {
        let base = directories::BaseDirs::new()
            .ok_or_else(|| std::io::Error::other("no home directory"))?;
        let mut paths = Self::from_env()?;
        let mut report = MigrationReport::default();
        let postpone = migration::legacy_process_running();
        let state_base = base
            .state_dir()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| base.home_dir().join(".local/state"));
        let pairs: [(&str, PathBuf, &mut PathBuf); 3] = [
            (
                "SSHM_DATA_DIR",
                base.data_dir().to_path_buf(),
                &mut paths.data_dir,
            ),
            ("SSHM_STATE_DIR", state_base, &mut paths.state_dir),
            (
                "SSHM_CACHE_DIR",
                base.cache_dir().to_path_buf(),
                &mut paths.cache_dir,
            ),
        ];
        for (var, parent, dir) in pairs {
            if env_dir(var).is_some() {
                continue;
            }
            let legacy = parent.join(migration::LEGACY_DIR);
            if postpone {
                let pending = std::fs::symlink_metadata(&legacy).is_ok_and(|m| m.is_dir())
                    && std::fs::symlink_metadata(&*dir).is_err();
                if pending {
                    report.errors.push(format!(
                        "{}: SSH Manager is running, migration postponed",
                        legacy.display()
                    ));
                    *dir = legacy;
                }
                continue;
            }
            let (use_dir, outcome) = migration::migrate_dir(&legacy, dir);
            match outcome {
                DirOutcome::Moved { .. } => report.moved.push(dir.clone()),
                DirOutcome::BothExist => report.legacy_left.push(legacy),
                DirOutcome::UsingLegacy(e) => {
                    report.errors.push(format!("{}: {e}", legacy.display()));
                    report.legacy_left.push(legacy);
                }
                DirOutcome::NothingToDo | DirOutcome::AlreadyMigrated => {}
            }
            *dir = use_dir;
        }
        if postpone {
            return Ok((paths, report));
        }
        match migration::migrate_db(&paths.data_dir, DB_FILE) {
            DbOutcome::Renamed => report.db_renamed = true,
            DbOutcome::LegacyIgnored => report
                .legacy_left
                .push(paths.data_dir.join(migration::LEGACY_DB)),
            DbOutcome::Failed(e) => report.errors.push(format!("{}: {e}", migration::LEGACY_DB)),
            DbOutcome::NothingToDo => {}
        }
        Ok((paths, report))
    }

    /// True if there is anything of SSH Manager left to migrate.
    pub fn legacy_pending() -> bool {
        let Some(base) = directories::BaseDirs::new() else {
            return false;
        };
        let legacy = base.data_dir().join(migration::LEGACY_DIR);
        std::fs::symlink_metadata(&legacy).is_ok_and(|m| m.is_dir())
            && std::fs::symlink_metadata(base.data_dir().join(APP_DIR)).is_err()
    }

    /// All directories under one root (tests).
    pub fn under(root: &Path) -> Self {
        Self {
            data_dir: root.join("data"),
            state_dir: root.join("state"),
            cache_dir: root.join("cache"),
        }
    }

    /// Creates the directories with 0700 permissions.
    pub fn ensure(&self) -> std::io::Result<()> {
        for d in [
            &self.data_dir,
            &self.state_dir,
            &self.cache_dir,
            &self.logs_dir(),
        ] {
            fsutil::ensure_private_dir(d)?;
        }
        Ok(())
    }

    pub fn vault_file(&self) -> PathBuf {
        self.data_dir.join("vault.json")
    }
    /// `workshell.db`, unless only SSH Manager's `ssh-manager.db` exists
    /// (migration postponed or failed): then that one, so the user's data is
    /// always the database that opens.
    pub fn database_file(&self) -> PathBuf {
        let new = self.data_dir.join(DB_FILE);
        let legacy = self.data_dir.join(migration::LEGACY_DB);
        if !new.exists() && legacy.is_file() {
            legacy
        } else {
            new
        }
    }
    pub fn prefs_file(&self) -> PathBuf {
        self.data_dir.join("prefs.json")
    }
    pub fn known_hosts_file(&self) -> PathBuf {
        self.data_dir.join("known_hosts")
    }
    pub fn logs_dir(&self) -> PathBuf {
        self.state_dir.join("logs")
    }
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_file_falls_back_to_the_legacy_name_only_when_needed() {
        let t = tempfile::tempdir().unwrap();
        let p = AppPaths::under(t.path());
        std::fs::create_dir_all(&p.data_dir).unwrap();
        assert!(p.database_file().ends_with(DB_FILE));
        std::fs::write(p.data_dir.join(migration::LEGACY_DB), b"x").unwrap();
        assert!(p.database_file().ends_with(migration::LEGACY_DB));
        std::fs::write(p.data_dir.join(DB_FILE), b"y").unwrap();
        assert!(p.database_file().ends_with(DB_FILE));
    }
}
