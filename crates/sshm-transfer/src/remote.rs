//! Remote file operations over SFTP.

use std::sync::Arc;

use russh_sftp::client::SftpSession;
use russh_sftp::client::fs::Metadata;
use russh_sftp::protocol::{FileType, OpenFlags};

use crate::error::{FsError, FsResult};
use crate::model::{EntryKind, FileEntry, Listing};
use crate::names::{file_name, join, normalize_absolute, parent, validate_name};

pub fn kind_of(m: &Metadata) -> EntryKind {
    match m.file_type() {
        FileType::Dir => EntryKind::Dir,
        FileType::File => EntryKind::File,
        FileType::Symlink => EntryKind::Symlink,
        FileType::Other => EntryKind::Other,
    }
}

pub fn modified_ms(m: &Metadata) -> Option<i64> {
    m.mtime.map(|t| i64::from(t) * 1000)
}

fn entry(path: String, raw_name: &[u8], meta: &Metadata, target: Option<EntryKind>) -> FileEntry {
    let name_lossy = std::str::from_utf8(raw_name).is_err();
    let name = String::from_utf8_lossy(raw_name).into_owned();
    let kind = kind_of(meta);
    FileEntry {
        hidden: name.starts_with('.'),
        name,
        path,
        kind,
        target_kind: target,
        size: if kind == EntryKind::File {
            meta.len()
        } else {
            0
        },
        modified: modified_ms(meta),
        mode: meta.permissions.map(|p| p & 0o777),
        name_lossy,
    }
}

/// Paths received from the UI are absolute and normalised.
fn checked(path: &str) -> FsResult<String> {
    normalize_absolute(path)
}

/// SFTP client for one server.
#[derive(Clone)]
pub struct RemoteFs {
    sftp: Arc<SftpSession>,
}

impl RemoteFs {
    pub fn new(sftp: SftpSession) -> Self {
        Self {
            sftp: Arc::new(sftp),
        }
    }

    pub fn sftp(&self) -> &SftpSession {
        &self.sftp
    }

    /// The login directory (`realpath .`).
    pub async fn home(&self) -> FsResult<String> {
        let p = self.sftp.canonicalize(".").await?;
        String::from_utf8(p.into_bytes()).map_err(|_| FsError::NonUtf8)
    }

    pub async fn list(&self, path: &str) -> FsResult<Listing> {
        let path = checked(path)?;
        let canonical = self.sftp.canonicalize(path.as_str()).await?;
        let canonical = String::from_utf8(canonical.into_bytes()).map_err(|_| FsError::NonUtf8)?;
        let meta = self.sftp.metadata(canonical.as_str()).await?;
        if !meta.is_dir() {
            return Err(FsError::NotADirectory);
        }
        let mut entries = vec![];
        for e in self.sftp.read_dir(canonical.as_str()).await? {
            let raw = e.file_name().into_bytes();
            if raw == b"." || raw == b".." {
                continue;
            }
            let lossy = String::from_utf8_lossy(&raw).into_owned();
            let full = join(&canonical, &lossy);
            let meta = e.metadata();
            // Symlinks: one extra round trip to know whether they lead to
            // a folder (navigation follows them, transfers do not).
            let target = if kind_of(&meta) == EntryKind::Symlink {
                self.sftp
                    .metadata(full.as_str())
                    .await
                    .ok()
                    .map(|m| kind_of(&m))
            } else {
                None
            };
            entries.push(entry(full, &raw, &meta, target));
        }
        Ok(Listing {
            path: canonical,
            entries,
        })
    }

    /// `lstat`: `None` if it does not exist.
    pub async fn stat(&self, path: &str) -> FsResult<Option<FileEntry>> {
        let path = checked(path)?;
        match self.sftp.symlink_metadata(path.as_str()).await {
            Ok(m) => {
                let name = file_name(&path).as_bytes().to_vec();
                Ok(Some(entry(path, &name, &m, None)))
            }
            Err(e) => match FsError::from(e) {
                FsError::NotFound => Ok(None),
                other => Err(other),
            },
        }
    }

    pub async fn exists(&self, path: &str) -> FsResult<bool> {
        Ok(self.stat(path).await?.is_some())
    }

    pub async fn mkdir(&self, parent_dir: &str, name: &str) -> FsResult<String> {
        validate_name(name)?;
        let target = join(&checked(parent_dir)?, name);
        if self.exists(&target).await? {
            return Err(FsError::AlreadyExists);
        }
        self.sftp.create_dir(target.as_str()).await?;
        Ok(target)
    }

    /// Renames within the same folder; never replaces an existing entry.
    pub async fn rename(&self, path: &str, new_name: &str) -> FsResult<String> {
        validate_name(new_name)?;
        let from = checked(path)?;
        let to = join(&parent(&from), new_name);
        if self.exists(&to).await? {
            return Err(FsError::AlreadyExists);
        }
        self.sftp.rename(from.as_str(), to.as_str()).await?;
        Ok(to)
    }

    /// Deletes files and folders recursively. Symlinks are removed
    /// themselves; their targets are never followed.
    pub async fn delete(&self, paths: &[String]) -> FsResult<()> {
        for p in paths {
            let p = checked(p)?;
            if p == "/" {
                return Err(FsError::Protected);
            }
            self.delete_one(&p).await?;
        }
        Ok(())
    }

    async fn delete_one(&self, path: &str) -> FsResult<()> {
        // Iterative post-order walk (no recursion through async fns).
        let meta = self.sftp.symlink_metadata(path).await?;
        if !meta.is_dir() {
            self.sftp.remove_file(path).await?;
            return Ok(());
        }
        let mut stack = vec![(path.to_owned(), false)];
        while let Some((dir, expanded)) = stack.pop() {
            if expanded {
                self.sftp.remove_dir(dir.as_str()).await?;
                continue;
            }
            stack.push((dir.clone(), true));
            for e in self.sftp.read_dir(dir.as_str()).await? {
                let raw = e.file_name().into_bytes();
                if raw == b"." || raw == b".." {
                    continue;
                }
                let name = String::from_utf8(raw).map_err(|_| FsError::NonUtf8)?;
                let child = join(&dir, &name);
                if e.metadata().is_dir() {
                    stack.push((child, false));
                } else {
                    self.sftp.remove_file(child.as_str()).await?;
                }
            }
        }
        Ok(())
    }

    /// Creates or truncates `path` for writing, failing if it exists.
    pub(crate) async fn create_new(&self, path: &str) -> FsResult<russh_sftp::client::fs::File> {
        let attrs = Metadata {
            permissions: Some(0o600),
            ..Default::default()
        };
        Ok(self
            .sftp
            .open_with_flags_and_attributes(
                path,
                OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE | OpenFlags::TRUNCATE,
                attrs,
            )
            .await?)
    }

    pub(crate) async fn set_mode(&self, path: &str, mode: u32) -> FsResult<()> {
        let attrs = Metadata {
            permissions: Some(mode & 0o777),
            ..Default::default()
        };
        self.sftp.set_metadata(path, attrs).await?;
        Ok(())
    }

    /// Moves `from` onto `to`, replacing it if `replace`.
    pub(crate) async fn rename_into_place(
        &self,
        from: &str,
        to: &str,
        replace: bool,
    ) -> FsResult<()> {
        if replace {
            // posix-rename@openssh.com replaces atomically; plain SFTP
            // rename refuses an existing target.
            match self.sftp.posix_rename(from, to).await {
                Ok(true) => return Ok(()),
                Ok(false) => {
                    let _ = self.sftp.remove_file(to).await;
                }
                Err(e) => return Err(e.into()),
            }
        }
        self.sftp.rename(from, to).await?;
        Ok(())
    }
}
