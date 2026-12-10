//! Migration of the data of SSH Manager (≤ 0.10.0) to WorkShell (0.11.0).
//!
//! SSH Manager kept its files in `~/.local/share/ssh-manager`,
//! `~/.local/state/ssh-manager` and `~/.cache/ssh-manager`, and the database
//! in `ssh-manager.db`. WorkShell uses `workshell` and `workshell.db`.
//!
//! Rules (the user's data is never deleted, copied or overwritten):
//! 1. Only the legacy folder exists → it is **renamed** (atomic, same file
//!    system) to the new name, and a symbolic link with the old name points
//!    to it, so nothing that still uses the old path breaks.
//! 2. The legacy path is already that link → already migrated, nothing to do.
//! 3. Both exist as real folders → nothing is touched; WorkShell uses its
//!    own folder and reports the legacy one (Settings → Local data).
//! 4. The rename fails (for example, another file system) → WorkShell keeps
//!    using the legacy folder as it is.
//!
//! Inside the data folder, `ssh-manager.db` (and its `-wal` / `-shm` side
//! files, which belong to it by name) becomes `workshell.db`, side files
//! first and the database last, so an interrupted run resumes correctly. If
//! `workshell.db` already exists, the legacy file is left alone.

use std::path::{Path, PathBuf};

pub const LEGACY_DIR: &str = "ssh-manager";
pub const LEGACY_DB: &str = "ssh-manager.db";
/// Process name of SSH Manager (`/proc/<pid>/comm`).
pub const LEGACY_PROCESS: &str = "ssh-manager";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirOutcome {
    /// No legacy folder: nothing to migrate.
    NothingToDo,
    /// Renamed to the new name; the old name is now a link to it.
    Moved { link_created: bool },
    /// The legacy path is already a link (an earlier migration).
    AlreadyMigrated,
    /// Both folders exist: the legacy one is left untouched.
    BothExist,
    /// The rename failed: the legacy folder is used as it is.
    UsingLegacy(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbOutcome {
    NothingToDo,
    Renamed,
    /// `workshell.db` exists and so does a real `ssh-manager.db`: untouched.
    LegacyIgnored,
    Failed(String),
}

/// Migrates one folder. Returns the folder to use and what happened.
pub fn migrate_dir(legacy: &Path, new: &Path) -> (PathBuf, DirOutcome) {
    let legacy_meta = std::fs::symlink_metadata(legacy);
    let Ok(meta) = legacy_meta else {
        return (new.to_path_buf(), DirOutcome::NothingToDo);
    };
    if meta.file_type().is_symlink() {
        return (new.to_path_buf(), DirOutcome::AlreadyMigrated);
    }
    if !meta.is_dir() {
        return (new.to_path_buf(), DirOutcome::NothingToDo);
    }
    if std::fs::symlink_metadata(new).is_ok() {
        return (new.to_path_buf(), DirOutcome::BothExist);
    }
    if let Some(parent) = new.parent()
        && let Err(e) = std::fs::create_dir_all(parent)
    {
        return (legacy.to_path_buf(), DirOutcome::UsingLegacy(e.to_string()));
    }
    // rename(2) is atomic and never replaces a non-empty directory; `new`
    // was checked to be absent just before.
    if let Err(e) = std::fs::rename(legacy, new) {
        return (legacy.to_path_buf(), DirOutcome::UsingLegacy(e.to_string()));
    }
    // Relative link: survives a moved home folder.
    let target = new
        .file_name()
        .map(PathBuf::from)
        .unwrap_or_else(|| new.to_path_buf());
    let link_created = std::os::unix::fs::symlink(target, legacy).is_ok();
    (new.to_path_buf(), DirOutcome::Moved { link_created })
}

/// Renames the legacy database file inside `data_dir` to `new_name`.
pub fn migrate_db(data_dir: &Path, new_name: &str) -> DbOutcome {
    let legacy = data_dir.join(LEGACY_DB);
    let new = data_dir.join(new_name);
    let legacy_is_file = std::fs::symlink_metadata(&legacy).is_ok_and(|m| m.is_file());
    if !legacy_is_file {
        return DbOutcome::NothingToDo;
    }
    if std::fs::symlink_metadata(&new).is_ok() {
        return DbOutcome::LegacyIgnored;
    }
    for suffix in ["-wal", "-shm"] {
        let from = data_dir.join(format!("{LEGACY_DB}{suffix}"));
        let to = data_dir.join(format!("{new_name}{suffix}"));
        if from.exists()
            && !to.exists()
            && let Err(e) = std::fs::rename(&from, &to)
        {
            return DbOutcome::Failed(e.to_string());
        }
    }
    match std::fs::rename(&legacy, &new) {
        Ok(()) => DbOutcome::Renamed,
        Err(e) => DbOutcome::Failed(e.to_string()),
    }
}

/// True if a process named like SSH Manager runs for this user. Moving its
/// folders while it has the database open would be unsafe.
pub fn legacy_process_running() -> bool {
    let Ok(rd) = std::fs::read_dir("/proc") else {
        return false;
    };
    // SAFETY-free: own uid from /proc/self.
    let Some(uid) = owner(Path::new("/proc/self")) else {
        return false;
    };
    rd.flatten().any(|e| {
        let p = e.path();
        e.file_name()
            .to_string_lossy()
            .bytes()
            .all(|b| b.is_ascii_digit())
            && owner(&p) == Some(uid)
            && std::fs::read_to_string(p.join("comm")).is_ok_and(|c| c.trim() == LEGACY_PROCESS)
    })
}

fn owner(p: &Path) -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).ok().map(|m| m.uid())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(root: &Path) -> (PathBuf, PathBuf) {
        (root.join("share/ssh-manager"), root.join("share/workshell"))
    }

    #[test]
    fn legacy_folder_is_moved_and_linked() {
        let t = tempfile::tempdir().unwrap();
        let (old, new) = tree(t.path());
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("vault.json"), b"v").unwrap();
        std::fs::write(old.join(LEGACY_DB), b"db").unwrap();
        let (dir, out) = migrate_dir(&old, &new);
        assert_eq!(dir, new);
        assert_eq!(out, DirOutcome::Moved { link_created: true });
        assert_eq!(std::fs::read(new.join("vault.json")).unwrap(), b"v");
        // The old path still works, through the link.
        assert!(
            std::fs::symlink_metadata(&old)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(std::fs::read(old.join(LEGACY_DB)).unwrap(), b"db");
        // Running again changes nothing.
        assert_eq!(
            migrate_dir(&old, &new),
            (new.clone(), DirOutcome::AlreadyMigrated)
        );
    }

    #[test]
    fn nothing_to_migrate_and_both_existing_are_left_alone() {
        let t = tempfile::tempdir().unwrap();
        let (old, new) = tree(t.path());
        assert_eq!(
            migrate_dir(&old, &new),
            (new.clone(), DirOutcome::NothingToDo)
        );
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("vault.json"), b"old").unwrap();
        std::fs::write(new.join("vault.json"), b"new").unwrap();
        assert_eq!(
            migrate_dir(&old, &new),
            (new.clone(), DirOutcome::BothExist)
        );
        assert_eq!(std::fs::read(old.join("vault.json")).unwrap(), b"old");
        assert_eq!(std::fs::read(new.join("vault.json")).unwrap(), b"new");
    }

    #[test]
    fn failed_rename_keeps_using_the_legacy_folder() {
        let t = tempfile::tempdir().unwrap();
        let old = t.path().join("ssh-manager");
        std::fs::create_dir_all(&old).unwrap();
        // The parent of the new folder is a file: create_dir_all fails.
        std::fs::write(t.path().join("blocked"), b"").unwrap();
        let new = t.path().join("blocked/workshell");
        let (dir, out) = migrate_dir(&old, &new);
        assert_eq!(dir, old);
        assert!(matches!(out, DirOutcome::UsingLegacy(_)));
        assert!(old.is_dir());
    }

    #[test]
    fn database_and_side_files_are_renamed_once() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        std::fs::write(d.join(LEGACY_DB), b"db").unwrap();
        std::fs::write(d.join("ssh-manager.db-wal"), b"wal").unwrap();
        std::fs::write(d.join("ssh-manager.db-shm"), b"shm").unwrap();
        assert_eq!(migrate_db(d, "workshell.db"), DbOutcome::Renamed);
        assert_eq!(std::fs::read(d.join("workshell.db")).unwrap(), b"db");
        assert_eq!(std::fs::read(d.join("workshell.db-wal")).unwrap(), b"wal");
        assert_eq!(std::fs::read(d.join("workshell.db-shm")).unwrap(), b"shm");
        assert!(!d.join(LEGACY_DB).exists());
        assert_eq!(migrate_db(d, "workshell.db"), DbOutcome::NothingToDo);
    }

    #[test]
    fn an_existing_new_database_is_never_overwritten() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        std::fs::write(d.join(LEGACY_DB), b"old").unwrap();
        std::fs::write(d.join("workshell.db"), b"new").unwrap();
        assert_eq!(migrate_db(d, "workshell.db"), DbOutcome::LegacyIgnored);
        assert_eq!(std::fs::read(d.join("workshell.db")).unwrap(), b"new");
        assert_eq!(std::fs::read(d.join(LEGACY_DB)).unwrap(), b"old");
    }

    #[test]
    fn an_interrupted_run_resumes() {
        // Side files renamed, database not yet (the process stopped there).
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        std::fs::write(d.join(LEGACY_DB), b"db").unwrap();
        std::fs::write(d.join("workshell.db-wal"), b"wal").unwrap();
        assert_eq!(migrate_db(d, "workshell.db"), DbOutcome::Renamed);
        assert_eq!(std::fs::read(d.join("workshell.db-wal")).unwrap(), b"wal");
    }

    #[test]
    fn this_test_process_is_not_ssh_manager() {
        assert!(!legacy_process_running());
    }
}
