//! Local file operations (LocalFsService, SECURITY §9): validated paths,
//! deletion to the freedesktop trash, the root and the home directory itself
//! are never deleted.

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::error::{FsError, FsResult};
use crate::model::{EntryKind, FileEntry, Listing};
use crate::names::{normalize_absolute, validate_name};

/// Path received from the UI: absolute, normalised, UTF-8.
pub fn checked_path(path: &str) -> FsResult<PathBuf> {
    Ok(PathBuf::from(normalize_absolute(path)?))
}

fn to_string(p: &Path) -> FsResult<String> {
    p.to_str().map(str::to_owned).ok_or(FsError::NonUtf8)
}

pub fn kind_of(ft: std::fs::FileType) -> EntryKind {
    if ft.is_symlink() {
        EntryKind::Symlink
    } else if ft.is_dir() {
        EntryKind::Dir
    } else if ft.is_file() {
        EntryKind::File
    } else {
        EntryKind::Other
    }
}

pub fn modified_ms(m: &std::fs::Metadata) -> Option<i64> {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
}

fn entry(path: &Path, meta: &std::fs::Metadata) -> FileEntry {
    let raw = path.file_name().unwrap_or(path.as_os_str());
    let name_lossy = raw.to_str().is_none();
    let name = raw.to_string_lossy().into_owned();
    let kind = kind_of(meta.file_type());
    let target_kind = (kind == EntryKind::Symlink)
        .then(|| std::fs::metadata(path).ok().map(|m| kind_of(m.file_type())));
    FileEntry {
        hidden: name.starts_with('.'),
        path: path.to_string_lossy().into_owned(),
        name,
        kind,
        target_kind: target_kind.flatten(),
        size: if kind == EntryKind::File {
            meta.len()
        } else {
            0
        },
        modified: modified_ms(meta),
        mode: Some(meta.mode() & 0o777),
        name_lossy,
    }
}

/// The user's home directory.
pub fn home() -> FsResult<String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or(FsError::NotFound)?;
    to_string(&home)
}

/// Lists a directory (entries are not sorted: the UI sorts).
pub fn list(path: &str) -> FsResult<Listing> {
    let dir = checked_path(path)?;
    let canonical = std::fs::canonicalize(&dir)?;
    if !canonical.is_dir() {
        return Err(FsError::NotADirectory);
    }
    let mut entries = vec![];
    for item in std::fs::read_dir(&canonical)? {
        let Ok(item) = item else { continue };
        let p = item.path();
        if let Ok(meta) = std::fs::symlink_metadata(&p) {
            entries.push(entry(&p, &meta));
        }
    }
    Ok(Listing {
        path: canonical.to_string_lossy().into_owned(),
        entries,
    })
}

pub fn stat(path: &str) -> FsResult<Option<FileEntry>> {
    let p = checked_path(path)?;
    match std::fs::symlink_metadata(&p) {
        Ok(m) => Ok(Some(entry(&p, &m))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Creates `parent/name` (fails if it exists). Returns the new path.
pub fn mkdir(parent: &str, name: &str) -> FsResult<String> {
    validate_name(name)?;
    let target = checked_path(parent)?.join(name);
    std::fs::create_dir(&target)?;
    // Folders made by the user get the usual permissions, not the
    // process umask (0077, which is for the application's own files).
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))?;
    to_string(&target)
}

/// Renames within the same folder; never replaces an existing entry.
pub fn rename(path: &str, new_name: &str) -> FsResult<String> {
    validate_name(new_name)?;
    let from = checked_path(path)?;
    let parent = from.parent().ok_or(FsError::Protected)?;
    let to = parent.join(new_name);
    if std::fs::symlink_metadata(&to).is_ok() {
        return Err(FsError::AlreadyExists);
    }
    std::fs::rename(&from, &to)?;
    to_string(&to)
}

/// The root and the home directory itself can never be deleted.
fn check_deletable(p: &Path) -> FsResult<()> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if p == Path::new("/") || home.as_deref() == Some(p) {
        return Err(FsError::Protected);
    }
    Ok(())
}

/// Moves to the trash (freedesktop). With `permanently`, deletes for good
/// (the UI asks for an explicit confirmation first). Symlinks are removed
/// themselves, never their targets.
pub fn delete(paths: &[String], permanently: bool) -> FsResult<()> {
    let checked: Vec<PathBuf> = paths
        .iter()
        .map(|p| checked_path(p))
        .collect::<FsResult<_>>()?;
    for p in &checked {
        check_deletable(p)?;
        std::fs::symlink_metadata(p)?;
    }
    if permanently {
        for p in &checked {
            let m = std::fs::symlink_metadata(p)?;
            if m.is_dir() {
                std::fs::remove_dir_all(p)?;
            } else {
                std::fs::remove_file(p)?;
            }
        }
        return Ok(());
    }
    trash::delete_all(&checked).map_err(|e| {
        tracing::warn!(error = %e, "trash failed");
        FsError::TrashUnavailable
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(p: &Path) -> String {
        p.to_str().unwrap().to_owned()
    }

    #[test]
    fn list_mkdir_rename_and_symlinks() {
        let d = tempfile::tempdir().unwrap();
        let root = s(d.path());
        std::fs::write(d.path().join("a b.txt"), b"12345").unwrap();
        std::os::unix::fs::symlink("a b.txt", d.path().join("link")).unwrap();
        std::os::unix::fs::symlink("missing", d.path().join("dangling")).unwrap();
        let made = mkdir(&root, "ñandú 漢字").unwrap();
        assert_eq!(mkdir(&root, "ñandú 漢字"), Err(FsError::AlreadyExists));
        assert_eq!(mkdir(&root, "a/b"), Err(FsError::InvalidName));

        let l = list(&root).unwrap();
        let get = |n: &str| l.entries.iter().find(|e| e.name == n).unwrap().clone();
        assert_eq!(get("a b.txt").size, 5);
        assert_eq!(get("link").kind, EntryKind::Symlink);
        assert_eq!(get("link").target_kind, Some(EntryKind::File));
        assert_eq!(get("dangling").target_kind, None);
        assert_eq!(get("ñandú 漢字").kind, EntryKind::Dir);
        assert_eq!(get("ñandú 漢字").mode, Some(0o755));

        assert_eq!(rename(&made, "a b.txt"), Err(FsError::AlreadyExists));
        let renamed = rename(&made, "other").unwrap();
        assert!(Path::new(&renamed).is_dir());
        assert_eq!(
            list(&format!("{root}/missing")).unwrap_err(),
            FsError::NotFound
        );
    }

    #[test]
    fn delete_permanently_and_protections() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("tree");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/f"), b"x").unwrap();
        let outside = d.path().join("outside.txt");
        std::fs::write(&outside, b"keep").unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("sub/to-outside")).unwrap();
        delete(&[s(&dir)], true).unwrap();
        assert!(!dir.exists());
        assert!(outside.exists(), "symlink target untouched");

        assert_eq!(delete(&["/".into()], true), Err(FsError::Protected));
        let home = std::env::var("HOME").unwrap();
        assert_eq!(delete(&[home], true), Err(FsError::Protected));
        assert_eq!(
            delete(&["relative".into()], true),
            Err(FsError::InvalidName)
        );
    }
}
