//! Transfer engine: expands the selection, resolves conflicts before each
//! item, copies through a temporary file and renames it into place
//! (ARCHITECTURE §6.3). Symlinks are never followed (SECURITY §8).

use std::collections::HashSet;
use std::future::Future;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::pin::Pin;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use crate::error::{FsError, FsResult};
use crate::local;
use crate::model::{Conflict, ConflictDecision, Direction, EntryKind, ItemResult, ItemStatus};
use crate::names::{file_name, join, normalize_absolute, parent, suggest_free_name, temp_name};
use crate::remote::{self, RemoteFs};

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Copy buffer (several SFTP packets, pipelined by russh-sftp).
const CHUNK: usize = 256 * 1024;

/// Asks the user what to do with an existing destination.
pub trait ConflictResolver: Send + Sync {
    /// Returns the decision and whether it applies to the remaining conflicts.
    fn resolve(&self, conflict: Conflict) -> BoxFuture<(ConflictDecision, bool)>;
}

/// Live counters, read by the UI at a low rate.
#[derive(Debug, Default)]
pub struct Progress {
    pub total_bytes: AtomicU64,
    pub done_bytes: AtomicU64,
    pub total_files: AtomicU32,
    pub done_files: AtomicU32,
    pub current: Mutex<String>,
    /// Files finished since the last drain (saved incrementally).
    pub completed: Mutex<Vec<ItemResult>>,
    /// Remote temporary files that could not be removed (connection lost).
    pub leftovers: Mutex<Vec<String>>,
}

impl Progress {
    pub(crate) fn file_done(&self, r: &ItemResult) {
        self.completed.lock().expect("progress").push(r.clone());
    }

    pub fn drain_completed(&self) -> Vec<ItemResult> {
        std::mem::take(&mut *self.completed.lock().expect("progress"))
    }

    pub(crate) fn set_current(&self, rel: &str) {
        *self.current.lock().expect("progress") = rel.to_owned();
    }
}

/// A transfer between a local folder and a remote one.
pub struct Job {
    pub direction: Direction,
    /// Absolute paths on the source side (local for uploads).
    pub sources: Vec<String>,
    /// Destination folder (remote for uploads).
    pub destination: String,
    /// Retry: only these relative paths (and the folders leading to them).
    pub only: Option<HashSet<String>>,
    /// Resume: files already copied (relative paths), left out.
    pub skip: Option<HashSet<String>>,
}

#[derive(Debug, Clone)]
pub(crate) struct Item {
    pub(crate) source: String,
    pub(crate) rel: String,
    pub(crate) kind: EntryKind,
    pub(crate) size: u64,
    pub(crate) mode: u32,
    pub(crate) modified: Option<i64>,
}

/// What a selection expands to.
#[derive(Debug, Default)]
pub struct Plan {
    pub(crate) items: Vec<Item>,
    /// Symlinks, special files and unreadable entries, reported, not copied.
    pub excluded: Vec<ItemResult>,
    pub total_bytes: u64,
    pub total_files: u32,
}

pub(crate) fn excluded(rel: String, kind: EntryKind, reason: &str) -> ItemResult {
    ItemResult {
        relative: rel,
        kind,
        status: ItemStatus::Excluded,
        reason: Some(reason.into()),
        bytes: 0,
    }
}

/// Expands local sources (uploads).
pub(crate) fn plan_local(sources: &[String]) -> FsResult<Plan> {
    let mut plan = Plan::default();
    for src in sources {
        let root = local::checked_path(src)?;
        let base = parent(src);
        let walker = walkdir::WalkDir::new(&root)
            .follow_links(false)
            .sort_by_file_name();
        for entry in walker {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    let rel = e
                        .path()
                        .and_then(|p| p.to_str())
                        .map(|p| rel_of(&base, p))
                        .unwrap_or_default();
                    let code = e
                        .into_io_error()
                        .map(FsError::from)
                        .unwrap_or(FsError::NotFound);
                    plan.excluded
                        .push(excluded(rel, EntryKind::Other, &code.code_str()));
                    continue;
                }
            };
            let Some(path) = entry.path().to_str() else {
                let rel = rel_of(&base, &entry.path().to_string_lossy());
                // Children of such a folder are excluded the same way.
                plan.excluded
                    .push(excluded(rel, EntryKind::Other, "non_utf8"));
                continue;
            };
            let rel = rel_of(&base, path);
            let kind = local::kind_of(entry.file_type());
            match kind {
                EntryKind::Symlink => plan.excluded.push(excluded(rel, kind, "symlink")),
                EntryKind::Other => plan.excluded.push(excluded(rel, kind, "special")),
                EntryKind::File | EntryKind::Dir => {
                    let meta = entry.metadata().map_err(|e| {
                        e.into_io_error()
                            .map(FsError::from)
                            .unwrap_or(FsError::NotFound)
                    })?;
                    let size = if kind == EntryKind::File {
                        meta.len()
                    } else {
                        0
                    };
                    plan.total_bytes += size;
                    plan.total_files += u32::from(kind == EntryKind::File);
                    plan.items.push(Item {
                        source: path.to_owned(),
                        rel,
                        kind,
                        size,
                        mode: meta.mode() & 0o777,
                        modified: local::modified_ms(&meta),
                    });
                }
            }
        }
    }
    Ok(plan)
}

/// Expands remote sources (downloads), without following symlinks.
async fn plan_remote(fs: &RemoteFs, sources: &[String]) -> FsResult<Plan> {
    let mut plan = Plan::default();
    for src in sources {
        let src = normalize_absolute(src)?;
        let base = parent(&src);
        let mut stack = vec![src.clone()];
        while let Some(path) = stack.pop() {
            let meta = match fs.sftp().symlink_metadata(path.as_str()).await {
                Ok(m) => m,
                Err(e) => {
                    plan.excluded.push(excluded(
                        rel_of(&base, &path),
                        EntryKind::Other,
                        &FsError::from(e).code_str(),
                    ));
                    continue;
                }
            };
            let rel = rel_of(&base, &path);
            let kind = remote::kind_of(&meta);
            match kind {
                EntryKind::Symlink => plan.excluded.push(excluded(rel, kind, "symlink")),
                EntryKind::Other => plan.excluded.push(excluded(rel, kind, "special")),
                EntryKind::File | EntryKind::Dir => {
                    let size = if kind == EntryKind::File {
                        meta.len()
                    } else {
                        0
                    };
                    plan.total_bytes += size;
                    plan.total_files += u32::from(kind == EntryKind::File);
                    plan.items.push(Item {
                        source: path.clone(),
                        rel,
                        kind,
                        size,
                        mode: meta.permissions.unwrap_or(0o644) & 0o777,
                        modified: remote::modified_ms(&meta),
                    });
                    if kind == EntryKind::Dir {
                        let mut children = vec![];
                        match fs.sftp().read_dir(path.as_str()).await {
                            Ok(rd) => {
                                for e in rd {
                                    let raw = e.file_name().into_bytes();
                                    if raw == b"." || raw == b".." {
                                        continue;
                                    }
                                    match String::from_utf8(raw) {
                                        Ok(name) => children.push(join(&path, &name)),
                                        Err(e) => {
                                            let lossy =
                                                String::from_utf8_lossy(e.as_bytes()).into_owned();
                                            plan.excluded.push(excluded(
                                                rel_of(&base, &join(&path, &lossy)),
                                                EntryKind::Other,
                                                "non_utf8",
                                            ));
                                        }
                                    }
                                }
                            }
                            Err(e) => {
                                plan.excluded.push(excluded(
                                    rel_of(&base, &path),
                                    kind,
                                    &FsError::from(e).code_str(),
                                ));
                            }
                        }
                        // Reverse so the stack yields them in name order.
                        children.sort();
                        stack.extend(children.into_iter().rev());
                    }
                }
            }
        }
    }
    Ok(plan)
}

fn rel_of(base: &str, path: &str) -> String {
    let base = base.trim_end_matches('/');
    path.strip_prefix(base)
        .unwrap_or(path)
        .trim_start_matches('/')
        .to_owned()
}

/// Destination-side metadata, independent of the direction.
struct Existing {
    kind: EntryKind,
    size: u64,
    modified: Option<i64>,
}

enum Dest<'a> {
    Local,
    Remote(&'a RemoteFs),
}

impl Dest<'_> {
    async fn stat(&self, path: &str) -> FsResult<Option<Existing>> {
        let e = match self {
            Dest::Local => local::stat(path)?,
            Dest::Remote(fs) => fs.stat(path).await?,
        };
        Ok(e.map(|e| Existing {
            kind: e.kind,
            size: e.size,
            modified: e.modified,
        }))
    }

    async fn free_name(&self, dir: &str, name: &str) -> FsResult<String> {
        // Gather the taken names first (the callback is synchronous).
        let taken: HashSet<String> = match self {
            Dest::Local => local::list(dir)?
                .entries
                .into_iter()
                .map(|e| e.name)
                .collect(),
            Dest::Remote(fs) => fs
                .list(dir)
                .await?
                .entries
                .into_iter()
                .map(|e| e.name)
                .collect(),
        };
        Ok(suggest_free_name(name, |n| taken.contains(n)))
    }

    async fn mkdir(&self, path: &str) -> FsResult<()> {
        match self {
            Dest::Local => {
                std::fs::create_dir(path)?;
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
                Ok(())
            }
            Dest::Remote(fs) => Ok(fs.sftp().create_dir(path).await?),
        }
    }

    async fn set_mode(&self, path: &str, mode: u32) -> FsResult<()> {
        match self {
            Dest::Local => Ok(std::fs::set_permissions(
                path,
                std::fs::Permissions::from_mode(mode & 0o777),
            )?),
            Dest::Remote(fs) => fs.set_mode(path, mode).await,
        }
    }
}

/// Runs a job. Never returns an error for a single item: each one gets its
/// own result; `Err` only if planning failed.
pub async fn run(
    job: &Job,
    fs: &RemoteFs,
    resolver: &dyn ConflictResolver,
    progress: &Progress,
    cancel: &CancellationToken,
) -> FsResult<Vec<ItemResult>> {
    let destination = normalize_absolute(&job.destination)?;
    let plan = match job.direction {
        Direction::Upload => {
            let sources = job.sources.clone();
            tokio::task::spawn_blocking(move || plan_local(&sources))
                .await
                .map_err(|e| FsError::Io(e.to_string()))??
        }
        Direction::Download => plan_remote(fs, &job.sources).await?,
    };
    let mut plan = plan;
    if let Some(only) = &job.only {
        plan.items.retain(|i| {
            only.contains(&i.rel)
                || (i.kind == EntryKind::Dir
                    && only.iter().any(|o| o.starts_with(&format!("{}/", i.rel))))
        });
        plan.excluded.retain(|i| only.contains(&i.relative));
        plan.total_bytes = plan.items.iter().map(|i| i.size).sum();
        plan.total_files = plan
            .items
            .iter()
            .filter(|i| i.kind == EntryKind::File)
            .count() as u32;
    }
    if let Some(skip) = &job.skip {
        plan.items
            .retain(|i| i.kind == EntryKind::Dir || !skip.contains(&i.rel));
        plan.excluded.clear();
        plan.total_bytes = plan.items.iter().map(|i| i.size).sum();
        plan.total_files = plan
            .items
            .iter()
            .filter(|i| i.kind == EntryKind::File)
            .count() as u32;
    }
    let dest = match job.direction {
        Direction::Upload => Dest::Remote(fs),
        Direction::Download => Dest::Local,
    };
    match dest.stat(&destination).await? {
        Some(e) if e.kind == EntryKind::Dir => {}
        Some(_) => return Err(FsError::NotADirectory),
        None => return Err(FsError::NotFound),
    }
    progress
        .total_bytes
        .store(plan.total_bytes, Ordering::Relaxed);
    progress
        .total_files
        .store(plan.total_files, Ordering::Relaxed);

    // Known conflicts, to tell the user how many «apply to all» covers.
    // Children of folders that do not exist yet cannot conflict.
    let mut conflicts = vec![false; plan.items.len()];
    let mut new_dirs: Vec<String> = vec![];
    for (i, item) in plan.items.iter().enumerate() {
        if cancel.is_cancelled() {
            break;
        }
        if new_dirs
            .iter()
            .any(|d| item.rel.starts_with(&format!("{d}/")))
        {
            continue;
        }
        match dest
            .stat(&join(&destination, &item.rel))
            .await
            .ok()
            .flatten()
        {
            None if item.kind == EntryKind::Dir => new_dirs.push(item.rel.clone()),
            None => {}
            Some(e) => conflicts[i] = !(e.kind == EntryKind::Dir && item.kind == EntryKind::Dir),
        }
    }

    let mut results = plan.excluded.clone();
    let mut sticky: Option<ConflictDecision> = None;
    // Folders renamed or skipped by a decision: (old prefix, new prefix or None).
    let mut remapped: Vec<(String, Option<String>)> = vec![];
    let mut dir_modes: Vec<(String, u32)> = vec![];
    let mut cancelled = false;
    // Once the connection is gone every remaining item would fail the same
    // way: mark them at once so the caller can retry them.
    let mut lost = false;

    for (i, item) in plan.items.iter().enumerate() {
        let mut rel = item.rel.clone();
        let mut skipped_by_parent = false;
        for (old, new) in &remapped {
            if let Some(rest) = rel.strip_prefix(&format!("{old}/")) {
                match new {
                    Some(n) => rel = format!("{n}/{rest}"),
                    None => skipped_by_parent = true,
                }
            }
        }
        let result = |status, reason: Option<String>, bytes| ItemResult {
            relative: item.rel.clone(),
            kind: item.kind,
            status,
            reason,
            bytes,
        };
        if cancelled || cancel.is_cancelled() {
            cancelled = true;
            results.push(result(ItemStatus::Cancelled, None, 0));
            continue;
        }
        if skipped_by_parent {
            results.push(result(ItemStatus::Skipped, None, 0));
            continue;
        }
        if lost {
            progress.done_bytes.fetch_add(item.size, Ordering::Relaxed);
            results.push(result(
                ItemStatus::Failed,
                Some(FsError::Connection.code_str()),
                0,
            ));
            continue;
        }
        progress.set_current(&rel);
        let mut target = join(&destination, &rel);
        let mut overwrite = false;

        // Resolve a conflict before touching anything.
        if let Some(existing) = dest.stat(&target).await.ok().flatten() {
            let merge = existing.kind == EntryKind::Dir && item.kind == EntryKind::Dir;
            if !merge {
                let can_overwrite = existing.kind == item.kind && item.kind == EntryKind::File;
                let suggested = match dest.free_name(&parent(&target), file_name(&target)).await {
                    Ok(n) => n,
                    Err(e) => {
                        results.push(result(ItemStatus::Failed, Some(e.code_str()), 0));
                        continue;
                    }
                };
                let decision = match sticky {
                    Some(d) if d != ConflictDecision::Overwrite || can_overwrite => d,
                    _ => {
                        let remaining = conflicts[i + 1..].iter().filter(|c| **c).count() as u32;
                        let c = Conflict {
                            relative: rel.clone(),
                            destination: target.clone(),
                            source_kind: item.kind,
                            existing_kind: existing.kind,
                            source_size: item.size,
                            source_modified: item.modified,
                            existing_size: existing.size,
                            existing_modified: existing.modified,
                            suggested_name: suggested.clone(),
                            can_overwrite,
                            remaining,
                        };
                        let (d, all) = tokio::select! {
                            r = resolver.resolve(c) => r,
                            _ = cancel.cancelled() => (ConflictDecision::Cancel, false),
                        };
                        if all && d != ConflictDecision::Cancel {
                            sticky = Some(d);
                        }
                        d
                    }
                };
                match decision {
                    ConflictDecision::Cancel => {
                        cancel.cancel();
                        cancelled = true;
                        results.push(result(ItemStatus::Cancelled, None, 0));
                        continue;
                    }
                    ConflictDecision::Skip => {
                        if item.kind == EntryKind::Dir {
                            remapped.push((rel.clone(), None));
                        }
                        results.push(result(ItemStatus::Skipped, None, 0));
                        progress
                            .done_files
                            .fetch_add(u32::from(item.kind == EntryKind::File), Ordering::Relaxed);
                        progress.done_bytes.fetch_add(item.size, Ordering::Relaxed);
                        continue;
                    }
                    ConflictDecision::Rename => {
                        let new_rel = match rel.rfind('/') {
                            Some(i) => format!("{}/{suggested}", &rel[..i]),
                            None => suggested.clone(),
                        };
                        if item.kind == EntryKind::Dir {
                            remapped.push((rel.clone(), Some(new_rel.clone())));
                        }
                        rel = new_rel;
                        target = join(&destination, &rel);
                    }
                    ConflictDecision::Overwrite if can_overwrite => overwrite = true,
                    ConflictDecision::Overwrite => {
                        // Kinds differ: overwriting is not offered; treat as skip.
                        results.push(result(ItemStatus::Skipped, Some("kind_mismatch".into()), 0));
                        continue;
                    }
                }
            }
            if merge {
                dir_modes.push((target.clone(), item.mode));
                continue;
            }
        }

        let outcome = match item.kind {
            EntryKind::Dir => dest.mkdir(&target).await.map(|_| {
                dir_modes.push((target.clone(), item.mode));
                0
            }),
            _ => match job.direction {
                Direction::Upload => {
                    upload_file(fs, item, &target, overwrite, progress, cancel).await
                }
                Direction::Download => {
                    download_file(fs, item, &target, overwrite, progress, cancel).await
                }
            },
        };
        match outcome {
            Ok(bytes) => {
                if item.kind == EntryKind::File {
                    progress.done_files.fetch_add(1, Ordering::Relaxed);
                    let r = result(ItemStatus::Done, None, bytes);
                    progress.file_done(&r);
                    results.push(r);
                }
            }
            Err(FsError::Cancelled) => {
                progress.done_bytes.fetch_add(item.size, Ordering::Relaxed);
                cancelled = true;
                results.push(result(ItemStatus::Cancelled, None, 0));
            }
            Err(e) => {
                lost |= e == FsError::Connection;
                if item.kind == EntryKind::Dir {
                    // Nothing can be written inside: skip the subtree.
                    remapped.push((rel.clone(), None));
                }
                // Count it as processed so the progress bar can finish.
                progress.done_bytes.fetch_add(item.size, Ordering::Relaxed);
                results.push(result(ItemStatus::Failed, Some(e.code_str()), 0));
            }
        }
    }
    // Final folder permissions last (a read-only folder can be filled first).
    for (path, mode) in dir_modes.iter().rev() {
        let _ = dest.set_mode(path, *mode).await;
    }
    Ok(results)
}

/// Waits for `fut` unless the transfer is cancelled first.
pub(crate) async fn or_cancel<T>(
    cancel: &CancellationToken,
    fut: impl Future<Output = FsResult<T>>,
) -> FsResult<T> {
    tokio::select! {
        r = fut => r,
        _ = cancel.cancelled() => Err(FsError::Cancelled),
    }
}

async fn upload_file(
    fs: &RemoteFs,
    item: &Item,
    target: &str,
    overwrite: bool,
    progress: &Progress,
    cancel: &CancellationToken,
) -> FsResult<u64> {
    let tmp = join(&parent(target), &temp_name(file_name(target)));
    let copied = AtomicU64::new(0);
    let result = async {
        let mut src = tokio::fs::File::open(&item.source).await?;
        let mut dst = or_cancel(cancel, fs.create_new(&tmp)).await?;
        let mut buf = vec![0u8; CHUNK];
        let mut total = 0u64;
        loop {
            let n = or_cancel(cancel, async { Ok(src.read(&mut buf).await?) }).await?;
            if n == 0 {
                break;
            }
            or_cancel(cancel, async { Ok(dst.write_all(&buf[..n]).await?) }).await?;
            total += n as u64;
            copied.fetch_add(n as u64, Ordering::Relaxed);
            progress.done_bytes.fetch_add(n as u64, Ordering::Relaxed);
        }
        // Waits for every pending write to be acknowledged.
        or_cancel(cancel, async { Ok(dst.shutdown().await?) }).await?;
        fs.set_mode(&tmp, item.mode).await?;
        fs.rename_into_place(&tmp, target, overwrite).await?;
        Ok(total)
    }
    .await;
    if result.is_err() {
        // The caller accounts for the whole item; undo the partial count.
        progress
            .done_bytes
            .fetch_sub(copied.load(Ordering::Relaxed), Ordering::Relaxed);
        if fs.sftp().remove_file(tmp.as_str()).await.is_err() {
            progress
                .leftovers
                .lock()
                .expect("progress")
                .push(tmp.clone());
        }
    }
    result
}

async fn download_file(
    fs: &RemoteFs,
    item: &Item,
    target: &str,
    overwrite: bool,
    progress: &Progress,
    cancel: &CancellationToken,
) -> FsResult<u64> {
    let tmp = join(&parent(target), &temp_name(file_name(target)));
    let copied = AtomicU64::new(0);
    let result = async {
        let mut src = or_cancel(cancel, async {
            Ok(fs.sftp().open(item.source.as_str()).await?)
        })
        .await?;
        let mut dst = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)
            .await?;
        let mut buf = vec![0u8; CHUNK];
        let mut total = 0u64;
        loop {
            let n = or_cancel(cancel, async { Ok(src.read(&mut buf).await?) }).await?;
            if n == 0 {
                break;
            }
            dst.write_all(&buf[..n]).await?;
            total += n as u64;
            copied.fetch_add(n as u64, Ordering::Relaxed);
            progress.done_bytes.fetch_add(n as u64, Ordering::Relaxed);
        }
        dst.flush().await?;
        dst.sync_all().await?;
        drop(dst);
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(item.mode))?;
        if overwrite {
            std::fs::rename(&tmp, target)?;
        } else {
            // hard_link fails if the target appeared meanwhile: never replaces.
            std::fs::hard_link(&tmp, target)?;
            std::fs::remove_file(&tmp)?;
        }
        Ok(total)
    }
    .await;
    if result.is_err() {
        progress
            .done_bytes
            .fetch_sub(copied.load(Ordering::Relaxed), Ordering::Relaxed);
        let _ = std::fs::remove_file(Path::new(&tmp));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths() {
        assert_eq!(rel_of("/home/u", "/home/u/a/b"), "a/b");
        assert_eq!(rel_of("/", "/a"), "a");
    }

    #[test]
    fn local_plan_excludes_links_and_specials() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("tree");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/f.txt"), b"abc").unwrap();
        std::fs::write(root.join("empty"), b"").unwrap();
        std::os::unix::fs::symlink("/etc", root.join("etc-link")).unwrap();
        let plan = plan_local(&[root.to_str().unwrap().to_owned()]).unwrap();
        let rels: Vec<_> = plan.items.iter().map(|i| i.rel.as_str()).collect();
        assert_eq!(rels, ["tree", "tree/empty", "tree/sub", "tree/sub/f.txt"]);
        assert_eq!(plan.total_bytes, 3);
        assert_eq!(plan.total_files, 2);
        assert_eq!(plan.excluded.len(), 1);
        assert_eq!(plan.excluded[0].relative, "tree/etc-link");
        assert_eq!(plan.excluded[0].reason.as_deref(), Some("symlink"));
    }
}
