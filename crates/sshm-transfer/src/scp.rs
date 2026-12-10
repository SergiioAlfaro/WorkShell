//! SCP client (legacy rcp protocol over `scp -t` / `scp -f`), for servers
//! without SFTP (RF-FT-12, ADR-38).
//!
//! The protocol lets the server choose the names it sends, so every name is
//! validated as a single path component, the top-level name must be the one
//! requested, entries are written under a fresh temporary folder or file with
//! `O_EXCL`, and nesting is bounded. Nothing is ever written outside the
//! destination (SECURITY §8).

use std::collections::HashSet;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Duration;

use sshm_ssh::client::SshSession;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use crate::engine::{ConflictResolver, Item, Job, Progress, excluded, or_cancel, plan_local};
use crate::error::{FsError, FsResult};
use crate::model::{Conflict, ConflictDecision, Direction, EntryKind, ItemResult, ItemStatus};
use crate::names::{
    file_name, join, normalize_absolute, suggest_free_name, temp_name, validate_name,
};

/// Longest control line accepted from the server.
pub const MAX_LINE: usize = 4096;
/// Deepest folder nesting accepted (also stops symlink loops on the server).
pub const MAX_DEPTH: usize = 64;
const CHUNK: usize = 64 * 1024;
const EXEC_TIMEOUT: Duration = Duration::from_secs(30);

/// A control message of the protocol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Header {
    File {
        mode: u32,
        size: u64,
        name: String,
    },
    Dir {
        mode: u32,
        name: String,
    },
    End,
    /// Times (`T`), ignored.
    Time,
}

fn proto(msg: &str) -> FsError {
    FsError::Protocol(msg.to_owned())
}

/// Parses one control line (without the final `\n`).
pub fn parse_header(line: &[u8]) -> FsResult<Header> {
    let (&kind, rest) = line.split_first().ok_or_else(|| proto("empty line"))?;
    match kind {
        b'E' if rest.is_empty() => Ok(Header::End),
        b'T' => {
            // T<mtime> 0 <atime> 0
            let text = std::str::from_utf8(rest).map_err(|_| proto("bad time line"))?;
            let parts: Vec<&str> = text.split(' ').collect();
            if parts.len() != 4
                || !parts.iter().all(|p| {
                    !p.is_empty() && p.len() <= 20 && p.bytes().all(|b| b.is_ascii_digit())
                })
            {
                return Err(proto("bad time line"));
            }
            Ok(Header::Time)
        }
        b'C' | b'D' => {
            // C0644 <size> <name>
            let text = std::str::from_utf8(rest).map_err(|_| proto("name is not UTF-8"))?;
            let mut it = text.splitn(3, ' ');
            let mode = it.next().unwrap_or_default();
            let size = it.next().ok_or_else(|| proto("missing size"))?;
            let name = it.next().ok_or_else(|| proto("missing name"))?;
            if mode.len() != 4 || !mode.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
                return Err(proto("bad mode"));
            }
            let mode = u32::from_str_radix(mode, 8).map_err(|_| proto("bad mode"))? & 0o777;
            if size.is_empty() || size.len() > 20 || !size.bytes().all(|b| b.is_ascii_digit()) {
                return Err(proto("bad size"));
            }
            let size: u64 = size.parse().map_err(|_| proto("bad size"))?;
            // A single, ordinary component: no "/", ".", "..", NUL or newline.
            validate_name(name).map_err(|_| proto("unsafe name"))?;
            if name.contains('\n') {
                return Err(proto("unsafe name"));
            }
            let name = name.to_owned();
            Ok(if kind == b'C' {
                Header::File { mode, size, name }
            } else {
                Header::Dir { mode, name }
            })
        }
        _ => Err(proto("unknown message")),
    }
}

/// Single-quotes a string for the remote POSIX shell.
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Maps a message sent by the remote scp (`scp: path: reason`).
fn remote_error(msg: &str) -> FsError {
    if msg.contains("No such file") {
        FsError::NotFound
    } else if msg.contains("Permission denied") {
        FsError::PermissionDenied
    } else if msg.contains("Not a directory") {
        FsError::NotADirectory
    } else {
        FsError::Io(msg.chars().take(200).collect())
    }
}

async fn read_line<R: AsyncRead + Unpin>(r: &mut R) -> FsResult<Vec<u8>> {
    let mut line = vec![];
    loop {
        let b = r.read_u8().await.map_err(|_| proto("unexpected end"))?;
        if b == b'\n' {
            return Ok(line);
        }
        if line.len() >= MAX_LINE {
            return Err(proto("line too long"));
        }
        line.push(b);
    }
}

/// Reads an acknowledgement: `\0` ok, `\1`/`\2` + message error.
async fn read_ack<R: AsyncRead + Unpin>(r: &mut R) -> FsResult<()> {
    match r.read_u8().await.map_err(|_| proto("unexpected end"))? {
        0 => Ok(()),
        1 | 2 => {
            let msg = read_line(r).await?;
            Err(remote_error(&String::from_utf8_lossy(&msg)))
        }
        _ => Err(proto("bad acknowledgement")),
    }
}

async fn ok<W: AsyncWrite + Unpin>(w: &mut W) -> FsResult<()> {
    w.write_all(&[0]).await?;
    w.flush().await?;
    Ok(())
}

// ----- receiving (download) -------------------------------------------------

/// Where received entries go. `path[0]` is the requested top-level name;
/// every component has been validated.
pub trait ReceiveSink: Send {
    fn dir(&mut self, path: &[String], mode: u32) -> FsResult<()>;
    fn file(&mut self, path: &[String], mode: u32, size: u64) -> FsResult<()>;
    fn write(&mut self, data: &[u8]) -> FsResult<()>;
    fn finish_file(&mut self) -> FsResult<()>;
    /// The server could not send one entry (e.g. unreadable) and went on.
    fn warning(&mut self, path: &[String], message: &str);
}

/// Receives one top-level entry named `expected` (`scp -f` side).
pub async fn receive<R, W>(
    r: &mut R,
    w: &mut W,
    expected: &str,
    sink: &mut dyn ReceiveSink,
    progress: &Progress,
    cancel: &CancellationToken,
) -> FsResult<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    ok(w).await?;
    let mut stack: Vec<String> = vec![];
    let mut top_done = false;
    // A source that cannot be read is reported as a warning and then the
    // server exits: that warning is the reason.
    let mut top_warning: Option<FsError> = None;
    let mut buf = vec![0u8; CHUNK];
    loop {
        let first = match or_cancel(cancel, async { Ok(r.read_u8().await) }).await? {
            Ok(b) => b,
            Err(_) if top_done => return Ok(()),
            Err(_) => return Err(top_warning.unwrap_or_else(|| proto("unexpected end"))),
        };
        if top_done {
            // A second top-level entry was never requested.
            return Err(proto("unexpected extra entry"));
        }
        match first {
            1 => {
                let msg = String::from_utf8_lossy(&read_line(r).await?).into_owned();
                if stack.is_empty() {
                    top_warning = Some(remote_error(&msg));
                } else {
                    sink.warning(&stack, &msg);
                }
                continue;
            }
            2 => {
                let msg = read_line(r).await?;
                return Err(remote_error(&String::from_utf8_lossy(&msg)));
            }
            _ => {}
        }
        let mut line = vec![first];
        line.extend(read_line(r).await?);
        match parse_header(&line)? {
            Header::Time => ok(w).await?,
            Header::End => {
                if stack.pop().is_none() {
                    return Err(proto("unbalanced end"));
                }
                top_done = stack.is_empty();
                ok(w).await?;
            }
            Header::Dir { mode, name } => {
                if stack.is_empty() && name != expected {
                    return Err(proto("name differs from the one requested"));
                }
                if stack.len() >= MAX_DEPTH {
                    return Err(proto("too deep"));
                }
                stack.push(name);
                sink.dir(&stack, mode)?;
                ok(w).await?;
            }
            Header::File { mode, size, name } => {
                if stack.is_empty() && name != expected {
                    return Err(proto("name differs from the one requested"));
                }
                let mut path = stack.clone();
                path.push(name);
                sink.file(&path, mode, size)?;
                ok(w).await?;
                let mut left = size;
                while left > 0 {
                    let want = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
                    let n =
                        or_cancel(cancel, async { Ok(r.read(&mut buf[..want]).await?) }).await?;
                    if n == 0 {
                        return Err(proto("unexpected end"));
                    }
                    sink.write(&buf[..n])?;
                    left -= n as u64;
                    progress.done_bytes.fetch_add(n as u64, Ordering::Relaxed);
                }
                read_ack(r).await?;
                sink.finish_file()?;
                progress.done_files.fetch_add(1, Ordering::Relaxed);
                ok(w).await?;
                top_done = stack.is_empty();
            }
        }
    }
}

/// Writes under `root/<temp top>` only: fresh names, `O_EXCL`, no symlinks.
pub struct LocalSink {
    root: PathBuf,
    top_temp: String,
    current: Option<(std::fs::File, String)>,
    pub results: Vec<ItemResult>,
    /// Folder permissions, applied at the end.
    dir_modes: Vec<(PathBuf, u32)>,
}

impl LocalSink {
    pub fn new(root: &Path, top_temp: String) -> Self {
        Self {
            root: root.to_owned(),
            top_temp,
            current: None,
            results: vec![],
            dir_modes: vec![],
        }
    }

    fn local(&self, path: &[String]) -> PathBuf {
        let mut p = self.root.join(&self.top_temp);
        for c in &path[1..] {
            p.push(c);
        }
        p
    }

    fn rel(path: &[String]) -> String {
        path.join("/")
    }

    /// Applies folder permissions (deepest first).
    pub fn finish(&mut self) {
        for (p, mode) in self.dir_modes.drain(..).rev() {
            let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode));
        }
    }
}

impl ReceiveSink for LocalSink {
    fn dir(&mut self, path: &[String], mode: u32) -> FsResult<()> {
        let p = self.local(path);
        std::fs::create_dir(&p)?;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700))?;
        self.dir_modes.push((p, mode));
        Ok(())
    }

    fn file(&mut self, path: &[String], mode: u32, _size: u64) -> FsResult<()> {
        let p = self.local(path);
        let f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&p)?;
        f.set_permissions(std::fs::Permissions::from_mode(mode & 0o777))?;
        self.current = Some((f, Self::rel(path)));
        Ok(())
    }

    fn write(&mut self, data: &[u8]) -> FsResult<()> {
        let (f, _) = self
            .current
            .as_mut()
            .ok_or_else(|| proto("data outside a file"))?;
        f.write_all(data)?;
        Ok(())
    }

    fn finish_file(&mut self) -> FsResult<()> {
        let (f, rel) = self
            .current
            .take()
            .ok_or_else(|| proto("data outside a file"))?;
        f.sync_all()?;
        let bytes = f.metadata().map(|m| m.len()).unwrap_or(0);
        self.results.push(ItemResult {
            relative: rel,
            kind: EntryKind::File,
            status: ItemStatus::Done,
            reason: None,
            bytes,
        });
        Ok(())
    }

    fn warning(&mut self, path: &[String], message: &str) {
        self.results.push(ItemResult {
            relative: Self::rel(path),
            kind: EntryKind::Other,
            status: ItemStatus::Failed,
            reason: Some(remote_error(message).code_str()),
            bytes: 0,
        });
    }
}

// ----- sending (upload) -------------------------------------------------------

/// Sends one top-level local item (and its subtree) as `top_name`.
async fn send_tree<R, W>(
    r: &mut R,
    w: &mut W,
    items: &[&Item],
    top_name: &str,
    progress: &Progress,
    cancel: &CancellationToken,
    results: &mut Vec<ItemResult>,
) -> FsResult<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    or_cancel(cancel, read_ack(r)).await?;
    let mut open_dirs: Vec<String> = vec![];
    let mut buf = vec![0u8; CHUNK];
    for item in items {
        // Leave the folders this item is not in.
        let item_parent = item.rel.rfind('/').map(|i| &item.rel[..i]);
        while let Some(d) = open_dirs.last() {
            if item_parent.is_some_and(|p| p == d.as_str() || p.starts_with(&format!("{d}/"))) {
                break;
            }
            w.write_all(b"E\n").await?;
            or_cancel(cancel, read_ack(r)).await?;
            open_dirs.pop();
        }
        let name = if open_dirs.is_empty() {
            top_name
        } else {
            file_name(&item.rel)
        };
        match item.kind {
            EntryKind::Dir => {
                w.write_all(format!("D{:04o} 0 {name}\n", item.mode).as_bytes())
                    .await?;
                or_cancel(cancel, read_ack(r)).await?;
                open_dirs.push(item.rel.clone());
            }
            _ => {
                let mut f = tokio::fs::File::open(&item.source).await?;
                let size = f.metadata().await?.len();
                w.write_all(format!("C{:04o} {size} {name}\n", item.mode).as_bytes())
                    .await?;
                or_cancel(cancel, read_ack(r)).await?;
                let mut left = size;
                while left > 0 {
                    let want = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
                    let n = f.read(&mut buf[..want]).await?;
                    if n == 0 {
                        // The file shrank while being sent: the copy is wrong.
                        return Err(FsError::Io("file changed while sending".into()));
                    }
                    or_cancel(cancel, async { Ok(w.write_all(&buf[..n]).await?) }).await?;
                    left -= n as u64;
                    progress.done_bytes.fetch_add(n as u64, Ordering::Relaxed);
                }
                w.write_all(&[0]).await?;
                w.flush().await?;
                or_cancel(cancel, read_ack(r)).await?;
                progress.done_files.fetch_add(1, Ordering::Relaxed);
                let r = ItemResult {
                    relative: item.rel.clone(),
                    kind: EntryKind::File,
                    status: ItemStatus::Done,
                    reason: None,
                    bytes: size,
                };
                progress.file_done(&r);
                results.push(r);
            }
        }
    }
    while open_dirs.pop().is_some() {
        w.write_all(b"E\n").await?;
        or_cancel(cancel, read_ack(r)).await?;
    }
    w.flush().await?;
    Ok(())
}

// ----- jobs ------------------------------------------------------------------

/// Runs a shell command on the server; `Err` on a non-zero status.
async fn sh(ssh: &SshSession, cmd: &str) -> FsResult<Vec<u8>> {
    let (status, out) = ssh
        .exec_output(cmd, EXEC_TIMEOUT, 64 * 1024)
        .await
        .map_err(|_| FsError::Connection)?;
    match status {
        Some(0) => Ok(out),
        _ => Err(FsError::Io(format!("remote command failed: {status:?}"))),
    }
}

async fn remote_exists(ssh: &SshSession, path: &str) -> FsResult<Option<EntryKind>> {
    let q = shell_quote(path);
    let out = sh(ssh, &format!("if [ -d {q} ]; then echo d; elif [ -e {q} ] || [ -L {q} ]; then echo f; else echo n; fi")).await?;
    Ok(match out.first() {
        Some(b'd') => Some(EntryKind::Dir),
        Some(b'f') => Some(EntryKind::File),
        _ => None,
    })
}

/// The server has `scp` (checked once per transfer; a clear error otherwise).
pub async fn check_available(ssh: &SshSession) -> FsResult<()> {
    let (status, _) = ssh
        .exec_output("command -v scp", EXEC_TIMEOUT, 1024)
        .await
        .map_err(|_| FsError::Connection)?;
    if status == Some(0) {
        Ok(())
    } else {
        Err(FsError::ScpUnavailable)
    }
}

/// Login directory (SCP mode has no SFTP `realpath`).
pub async fn remote_home(ssh: &SshSession) -> FsResult<String> {
    let out = sh(ssh, "pwd").await?;
    let home = String::from_utf8(out).map_err(|_| FsError::NonUtf8)?;
    normalize_absolute(home.trim_end_matches('\n'))
}

async fn remote_free_name(ssh: &SshSession, dir: &str, name: &str) -> FsResult<String> {
    // Ask the server which candidates are taken, 20 at a time.
    let mut taken = HashSet::new();
    let mut candidates = vec![];
    for _ in 0..20 {
        let c = suggest_free_name(name, |n| taken.contains(n));
        taken.insert(c.clone());
        candidates.push(c);
    }
    let list: Vec<String> = candidates
        .iter()
        .map(|c| shell_quote(&join(dir, c)))
        .collect();
    let out = sh(ssh, &format!("for c in {}; do if [ ! -e \"$c\" ] && [ ! -L \"$c\" ]; then printf '%s' \"$c\"; exit 0; fi; done", list.join(" "))).await?;
    let found = String::from_utf8(out).map_err(|_| FsError::NonUtf8)?;
    if found.is_empty() {
        return Err(FsError::AlreadyExists);
    }
    Ok(file_name(&found).to_owned())
}

/// Upload or download a job over SCP. Conflicts are asked per top-level
/// item (SCP cannot list folders); an existing folder is merged.
pub async fn run(
    job: &Job,
    ssh: &SshSession,
    resolver: &dyn ConflictResolver,
    progress: &Progress,
    cancel: &CancellationToken,
) -> FsResult<Vec<ItemResult>> {
    check_available(ssh).await?;
    let destination = normalize_absolute(&job.destination)?;
    match job.direction {
        Direction::Upload => upload(job, &destination, ssh, resolver, progress, cancel).await,
        Direction::Download => download(job, &destination, ssh, resolver, progress, cancel).await,
    }
}

/// Outcome of asking about one top-level item.
enum Placement {
    New(String),
    Replace(String),
    Skip,
    Cancel,
}

async fn decide(
    resolver: &dyn ConflictResolver,
    sticky: &mut Option<ConflictDecision>,
    conflict: Conflict,
    cancel: &CancellationToken,
) -> ConflictDecision {
    if let Some(d) = *sticky
        && (d != ConflictDecision::Overwrite || conflict.can_overwrite)
    {
        return d;
    }
    let (d, all) = tokio::select! {
        r = resolver.resolve(conflict) => r,
        _ = cancel.cancelled() => (ConflictDecision::Cancel, false),
    };
    if all && d != ConflictDecision::Cancel {
        *sticky = Some(d);
    }
    d
}

async fn upload(
    job: &Job,
    destination: &str,
    ssh: &SshSession,
    resolver: &dyn ConflictResolver,
    progress: &Progress,
    cancel: &CancellationToken,
) -> FsResult<Vec<ItemResult>> {
    match remote_exists(ssh, destination).await? {
        Some(EntryKind::Dir) => {}
        Some(_) => return Err(FsError::NotADirectory),
        None => return Err(FsError::NotFound),
    }
    let sources = job.sources.clone();
    let mut plan = tokio::task::spawn_blocking(move || plan_local(&sources))
        .await
        .map_err(|e| FsError::Io(e.to_string()))??;
    // SCP cannot carry names with a newline.
    let mut results = std::mem::take(&mut plan.excluded);
    plan.items.retain(|i| {
        if i.rel.contains('\n') {
            results.push(excluded(i.rel.clone(), i.kind, "scp_newline"));
            false
        } else {
            true
        }
    });
    if let Some(only) = &job.only {
        plan.items.retain(|i| {
            only.contains(&i.rel)
                || (i.kind == EntryKind::Dir
                    && only.iter().any(|o| o.starts_with(&format!("{}/", i.rel))))
        });
    }
    if let Some(skip) = &job.skip {
        plan.items
            .retain(|i| i.kind == EntryKind::Dir || !skip.contains(&i.rel));
        results.clear();
    }
    progress
        .total_bytes
        .store(plan.items.iter().map(|i| i.size).sum(), Ordering::Relaxed);
    progress.total_files.store(
        plan.items
            .iter()
            .filter(|i| i.kind == EntryKind::File)
            .count() as u32,
        Ordering::Relaxed,
    );

    // Top-level items and what exists at the destination.
    let tops: Vec<&Item> = plan.items.iter().filter(|i| !i.rel.contains('/')).collect();
    let mut existing = vec![];
    for t in &tops {
        existing.push(remote_exists(ssh, &join(destination, &t.rel)).await?);
    }
    let mut sticky = None;
    for (n, top) in tops.iter().enumerate() {
        let subtree: Vec<&Item> = plan
            .items
            .iter()
            .filter(|i| i.rel == top.rel || i.rel.starts_with(&format!("{}/", top.rel)))
            .collect();
        let mark = |status: ItemStatus, results: &mut Vec<ItemResult>| {
            for i in subtree.iter().filter(|i| i.kind == EntryKind::File) {
                results.push(ItemResult {
                    relative: i.rel.clone(),
                    kind: i.kind,
                    status,
                    reason: None,
                    bytes: 0,
                });
            }
        };
        if cancel.is_cancelled() {
            mark(ItemStatus::Cancelled, &mut results);
            continue;
        }
        let final_path = join(destination, &top.rel);
        let placement = match existing[n] {
            None => Placement::New(final_path.clone()),
            Some(kind) => {
                let suggested = remote_free_name(ssh, destination, &top.rel).await?;
                let remaining = existing[n + 1..].iter().filter(|e| e.is_some()).count() as u32;
                let conflict = Conflict {
                    relative: top.rel.clone(),
                    destination: final_path.clone(),
                    source_kind: top.kind,
                    existing_kind: kind,
                    source_size: subtree.iter().map(|i| i.size).sum(),
                    source_modified: top.modified,
                    existing_size: 0,
                    existing_modified: None,
                    suggested_name: suggested.clone(),
                    can_overwrite: kind == top.kind,
                    remaining,
                };
                let can = conflict.can_overwrite;
                match decide(resolver, &mut sticky, conflict, cancel).await {
                    ConflictDecision::Overwrite if can => Placement::Replace(final_path.clone()),
                    ConflictDecision::Overwrite | ConflictDecision::Skip => Placement::Skip,
                    ConflictDecision::Rename => Placement::New(join(destination, &suggested)),
                    ConflictDecision::Cancel => Placement::Cancel,
                }
            }
        };
        let target = match placement {
            Placement::Skip => {
                mark(ItemStatus::Skipped, &mut results);
                let bytes: u64 = subtree.iter().map(|i| i.size).sum();
                progress.done_bytes.fetch_add(bytes, Ordering::Relaxed);
                continue;
            }
            Placement::Cancel => {
                cancel.cancel();
                mark(ItemStatus::Cancelled, &mut results);
                continue;
            }
            Placement::New(p) => (p, false),
            Placement::Replace(p) => (p, true),
        };
        let tmp_name = temp_name(file_name(&target.0));
        let tmp = join(destination, &tmp_name);
        progress.set_current(&top.rel);
        let before = progress.done_bytes.load(Ordering::Relaxed);
        let mut sent = vec![];
        let outcome = async {
            let mut stream = ssh
                .exec_stream(&format!("scp -r -t -- {}", shell_quote(destination)))
                .await
                .map_err(|_| FsError::Connection)?;
            let (mut r, mut w) = tokio::io::split(&mut stream);
            send_tree(
                &mut r, &mut w, &subtree, &tmp_name, progress, cancel, &mut sent,
            )
            .await?;
            drop((r, w));
            let _ = stream.shutdown().await;
            // Put it in place: rename, or merge into an existing folder.
            let (t, q) = (shell_quote(&target.0), shell_quote(&tmp));
            let cmd = if target.1 && top.kind == EntryKind::Dir {
                format!("cp -R -p -- {q}/. {t}/ && rm -rf -- {q}")
            } else {
                format!("mv -f -- {q} {t}")
            };
            sh(ssh, &cmd).await.map(|_| ())
        }
        .await;
        match outcome {
            Ok(()) => {
                // Report the final names (the subtree went in under `target`).
                let final_top = file_name(&target.0).to_owned();
                for mut r in sent {
                    r.relative = format!("{final_top}{}", &r.relative[top.rel.len()..]);
                    results.push(r);
                }
            }
            Err(e) => {
                if sh(ssh, &format!("rm -rf -- {}", shell_quote(&tmp)))
                    .await
                    .is_err()
                {
                    progress
                        .leftovers
                        .lock()
                        .expect("progress")
                        .push(tmp.clone());
                }
                let bytes: u64 = subtree.iter().map(|i| i.size).sum();
                let done = progress.done_bytes.load(Ordering::Relaxed) - before;
                progress.done_bytes.fetch_sub(done, Ordering::Relaxed);
                progress.done_bytes.fetch_add(bytes, Ordering::Relaxed);
                let status = if matches!(e, FsError::Cancelled) {
                    ItemStatus::Cancelled
                } else {
                    ItemStatus::Failed
                };
                let reason = (status == ItemStatus::Failed).then(|| e.code_str());
                for i in subtree.iter().filter(|i| i.kind == EntryKind::File) {
                    results.push(ItemResult {
                        relative: i.rel.clone(),
                        kind: i.kind,
                        status,
                        reason: reason.clone(),
                        bytes: 0,
                    });
                }
                if matches!(e, FsError::Connection) {
                    // The rest would fail the same way: let the caller retry.
                    return Err(e);
                }
            }
        }
    }
    Ok(results)
}

async fn download(
    job: &Job,
    destination: &str,
    ssh: &SshSession,
    resolver: &dyn ConflictResolver,
    progress: &Progress,
    cancel: &CancellationToken,
) -> FsResult<Vec<ItemResult>> {
    let dest = Path::new(destination);
    if !std::fs::metadata(dest)?.is_dir() {
        return Err(FsError::NotADirectory);
    }
    let sources: Vec<String> = job
        .sources
        .iter()
        .map(|s| normalize_absolute(s))
        .collect::<FsResult<_>>()?;
    // Sizes for the progress bar (best effort: GNU du/find).
    let mut total = 0u64;
    let mut files = 0u32;
    for s in &sources {
        let q = shell_quote(s);
        if let Ok(out) = sh(
            ssh,
            &format!(
                "du -sbL -- {q} 2>/dev/null | cut -f1; find -L {q} -type f 2>/dev/null | wc -l"
            ),
        )
        .await
        {
            let text = String::from_utf8_lossy(&out);
            let mut lines = text.lines();
            total += lines
                .next()
                .and_then(|l| l.trim().parse().ok())
                .unwrap_or(0);
            files += lines
                .next()
                .and_then(|l| l.trim().parse().ok())
                .unwrap_or(0);
        }
    }
    progress.total_bytes.store(total, Ordering::Relaxed);
    progress.total_files.store(files, Ordering::Relaxed);

    let existing: Vec<Option<EntryKind>> = sources
        .iter()
        .map(|s| {
            std::fs::symlink_metadata(dest.join(file_name(s)))
                .ok()
                .map(|m| {
                    if m.is_dir() {
                        EntryKind::Dir
                    } else {
                        EntryKind::File
                    }
                })
        })
        .collect();
    let mut results = vec![];
    let mut sticky = None;
    for (n, src) in sources.iter().enumerate() {
        let name = file_name(src).to_owned();
        validate_name(&name)?;
        if cancel.is_cancelled() {
            results.push(ItemResult {
                relative: name,
                kind: EntryKind::Other,
                status: ItemStatus::Cancelled,
                reason: None,
                bytes: 0,
            });
            continue;
        }
        let final_path = dest.join(&name);
        let (target, replace) = match existing[n] {
            None => (final_path, false),
            Some(kind) => {
                let taken: HashSet<String> = std::fs::read_dir(dest)?
                    .filter_map(|e| e.ok()?.file_name().into_string().ok())
                    .collect();
                let suggested = suggest_free_name(&name, |c| taken.contains(c));
                let remaining = existing[n + 1..].iter().filter(|e| e.is_some()).count() as u32;
                let conflict = Conflict {
                    relative: name.clone(),
                    destination: final_path.to_string_lossy().into_owned(),
                    // SCP cannot tell before receiving; offer replacing
                    // (a file replaces a file, a folder is merged).
                    source_kind: kind,
                    existing_kind: kind,
                    source_size: 0,
                    source_modified: None,
                    existing_size: std::fs::metadata(dest.join(&name))
                        .map(|m| m.len())
                        .unwrap_or(0),
                    existing_modified: std::fs::metadata(dest.join(&name))
                        .ok()
                        .as_ref()
                        .and_then(crate::local::modified_ms),
                    suggested_name: suggested.clone(),
                    can_overwrite: true,
                    remaining,
                };
                match decide(resolver, &mut sticky, conflict, cancel).await {
                    ConflictDecision::Overwrite => (final_path, true),
                    ConflictDecision::Rename => (dest.join(&suggested), false),
                    ConflictDecision::Skip => {
                        results.push(ItemResult {
                            relative: name,
                            kind: EntryKind::Other,
                            status: ItemStatus::Skipped,
                            reason: None,
                            bytes: 0,
                        });
                        continue;
                    }
                    ConflictDecision::Cancel => {
                        cancel.cancel();
                        results.push(ItemResult {
                            relative: name,
                            kind: EntryKind::Other,
                            status: ItemStatus::Cancelled,
                            reason: None,
                            bytes: 0,
                        });
                        continue;
                    }
                }
            }
        };
        progress.set_current(&name);
        let tmp_name = temp_name(&name);
        let tmp = dest.join(&tmp_name);
        let mut sink = LocalSink::new(dest, tmp_name);
        let outcome = async {
            let mut stream = ssh
                .exec_stream(&format!("scp -r -f -- {}", shell_quote(src)))
                .await
                .map_err(|_| FsError::Connection)?;
            let (mut r, mut w) = tokio::io::split(&mut stream);
            receive(&mut r, &mut w, &name, &mut sink, progress, cancel).await?;
            sink.finish();
            place_local(&tmp, &target, replace)
        }
        .await;
        let final_name = target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match outcome {
            Ok(()) => {
                for mut r in sink.results.drain(..) {
                    r.relative = format!("{final_name}{}", &r.relative[name.len()..]);
                    results.push(r);
                }
            }
            Err(e) => {
                remove_any(&tmp);
                let status = if matches!(e, FsError::Cancelled) {
                    ItemStatus::Cancelled
                } else {
                    ItemStatus::Failed
                };
                results.push(ItemResult {
                    relative: name.clone(),
                    kind: EntryKind::Other,
                    status,
                    reason: (status == ItemStatus::Failed).then(|| e.code_str()),
                    bytes: 0,
                });
                if matches!(e, FsError::Connection) {
                    return Err(e);
                }
            }
        }
    }
    Ok(results)
}

fn remove_any(p: &Path) {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => {
            let _ = std::fs::remove_dir_all(p);
        }
        Ok(_) => {
            let _ = std::fs::remove_file(p);
        }
        Err(_) => {}
    }
}

/// Moves a received temporary entry to its place. Replacing a folder
/// merges into it (files inside are replaced).
fn place_local(tmp: &Path, target: &Path, replace: bool) -> FsResult<()> {
    let tmp_is_dir = std::fs::symlink_metadata(tmp)?.is_dir();
    match std::fs::symlink_metadata(target) {
        Err(_) => {
            std::fs::rename(tmp, target)?;
            Ok(())
        }
        Ok(_) if !replace => Err(FsError::AlreadyExists),
        Ok(m) if m.is_dir() && tmp_is_dir => {
            merge_dir(tmp, target)?;
            std::fs::remove_dir_all(tmp)?;
            Ok(())
        }
        Ok(m) if !m.is_dir() && !tmp_is_dir => {
            std::fs::rename(tmp, target)?;
            Ok(())
        }
        Ok(_) => Err(FsError::AlreadyExists),
    }
}

fn merge_dir(from: &Path, into: &Path) -> FsResult<()> {
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let src = e.path();
        let dst = into.join(e.file_name());
        let src_dir = e.file_type()?.is_dir();
        match std::fs::symlink_metadata(&dst) {
            Ok(m) if m.is_dir() && src_dir => merge_dir(&src, &dst)?,
            Ok(m) if m.is_dir() || src_dir => return Err(FsError::AlreadyExists),
            _ => std::fs::rename(&src, &dst)?,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers() {
        assert_eq!(
            parse_header(b"C0644 12 a b.txt").unwrap(),
            Header::File {
                mode: 0o644,
                size: 12,
                name: "a b.txt".into()
            }
        );
        assert_eq!(
            parse_header(b"D0755 0 dir").unwrap(),
            Header::Dir {
                mode: 0o755,
                name: "dir".into()
            }
        );
        assert_eq!(
            parse_header(b"C4755 1 x").unwrap(),
            Header::File {
                mode: 0o755,
                size: 1,
                name: "x".into()
            },
            "setuid dropped"
        );
        assert_eq!(parse_header(b"E").unwrap(), Header::End);
        assert_eq!(
            parse_header(b"T1700000000 0 1700000000 0").unwrap(),
            Header::Time
        );
        for bad in [
            &b"C0644 1 ../x"[..],
            b"C0644 1 a/b",
            b"C0644 1 ..",
            b"C0644 1 .",
            b"C0644 1 ",
            b"D0755 0 /etc",
            b"C0644 1 a\0b",
            b"C064 1 x",
            b"C0948 1 x",
            b"C0644 -1 x",
            b"C0644 99999999999999999999999 x",
            b"C0644 x",
            b"Ex",
            b"X",
            b"",
            b"T1 2 3",
        ] {
            assert!(
                parse_header(bad).is_err(),
                "{:?}",
                String::from_utf8_lossy(bad)
            );
        }
    }

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
        assert_eq!(shell_quote("$(rm -rf ~)"), "'$(rm -rf ~)'");
    }

    /// A fake `scp -f` peer: plays `script` and checks what lands on disk.
    async fn fake_download(script: &[u8], expected: &str) -> (FsResult<()>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let mut sink = LocalSink::new(dir.path(), "tmp-top".into());
        let mut r = script;
        let mut w = tokio::io::sink();
        let res = receive(
            &mut r,
            &mut w,
            expected,
            &mut sink,
            &Progress::default(),
            &CancellationToken::new(),
        )
        .await;
        (res, dir)
    }

    fn all_paths(root: &Path) -> Vec<String> {
        walkdir::WalkDir::new(root)
            .min_depth(1)
            .into_iter()
            .map(|e| {
                e.unwrap()
                    .path()
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    #[tokio::test]
    async fn well_formed_tree_is_received() {
        let script = b"D0755 0 top\nC0644 3 a.txt\nabc\0D0700 0 sub\nC0600 0 empty\n\0E\nE\n";
        let (res, dir) = fake_download(script, "top").await;
        res.unwrap();
        let mut paths = all_paths(dir.path());
        paths.sort();
        assert_eq!(
            paths,
            [
                "tmp-top",
                "tmp-top/a.txt",
                "tmp-top/sub",
                "tmp-top/sub/empty"
            ]
        );
        assert_eq!(
            std::fs::read(dir.path().join("tmp-top/a.txt")).unwrap(),
            b"abc"
        );
    }

    #[tokio::test]
    async fn malicious_servers_are_rejected_without_writing_outside() {
        let cases: &[(&[u8], &str)] = &[
            (b"C0644 3 ../evil\nabc\0", "traversal"),
            (b"C0644 3 other.txt\nabc\0", "different name"),
            (b"D0755 0 top\nC0644 1 ../../x\nx\0E\n", "nested traversal"),
            (b"D0755 0 top\nD0755 0 ..\nE\nE\n", "dot-dot folder"),
            (b"D0755 0 top\nC0644 1 a/b\nx\0E\n", "slash in name"),
            (
                b"C0644 1 top\nx\0C0644 1 second\ny\0",
                "extra top-level entry",
            ),
            (b"E\n", "unbalanced end"),
            (
                b"D0755 0 top\nC0644 1 a\nx\0C0644 1 a\ny\0E\n",
                "duplicate name",
            ),
            (b"C0644 10 top\nshort", "truncated data"),
            (b"\x02scp: top: No such file or directory\n", "remote error"),
        ];
        for (script, what) in cases {
            let parent = tempfile::tempdir().unwrap();
            let marker = parent.path().join("outside-marker");
            let (res, dir) = fake_download(script, "top").await;
            assert!(res.is_err(), "{what} must be rejected");
            assert!(!marker.exists());
            for p in all_paths(dir.path()) {
                assert!(p.starts_with("tmp-top"), "{what}: wrote {p}");
                assert!(!p.contains(".."), "{what}: wrote {p}");
            }
            assert!(
                !dir.path().join("evil").exists()
                    && !dir.path().parent().unwrap().join("evil").exists()
            );
        }
        // Nesting is bounded (also protects against symlink loops).
        let mut deep = b"D0755 0 top\n".to_vec();
        for _ in 0..MAX_DEPTH {
            deep.extend_from_slice(b"D0755 0 d\n");
        }
        let (res, _dir) = fake_download(&deep, "top").await;
        assert!(res.is_err());
    }
}
