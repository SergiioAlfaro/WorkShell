//! Transfer queue (RF-FT-03..09, 12..14): configurable parallelism, SFTP or
//! SCP, conflicts asked before each item, cancellation, automatic retries
//! after a lost connection, manual retry, persistence across restarts.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sshm_core::activity::{ActivityCategory, ActivityEvent, Outcome, Severity};
use sshm_core::model::TransferProtocol;
use sshm_core::{AppError, AppResult, ErrorCode, ids, time};
use sshm_ssh::client::SshSession;
use sshm_storage::repo;
use sshm_transfer::engine::{self, BoxFuture, ConflictResolver, Job, Progress};
use sshm_transfer::model::{
    Conflict, ConflictDecision, Direction, EntryKind, ItemResult, ItemStatus,
};
use sshm_transfer::names::{file_name, normalize_absolute, parent};
use sshm_transfer::{CancellationToken, FsError, RemoteFs, scp};
use tokio::sync::{Notify, oneshot};

use crate::model::{
    ConflictPolicy, PendingConflict, SessionState, TRANSFER_EVENT, TransferCounts, TransferInfo,
    TransferState,
};
use crate::state::{AppState, PendingWrite};

const TICK: Duration = Duration::from_millis(250);
/// Progress and finished files are saved this often while running.
const SAVE_EVERY: u32 = 20; // ticks (5 s)
/// Finished transfers kept in the list and loaded at unlock.
const KEEP_FINISHED: usize = 200;
/// Automatic retries after a lost connection (RF-FT-08).
pub const MAX_RETRIES: u32 = 3;
const RECONNECT_TIMEOUT: Duration = Duration::from_secs(60);

struct Entry {
    info: TransferInfo,
    cancel: CancellationToken,
    results: Vec<ItemResult>,
    /// Sources as given (for retries).
    sources: Vec<String>,
    pending: Option<oneshot::Sender<(ConflictDecision, bool)>>,
}

/// Limits how many transfers run at once; the limit can change at any time.
struct Gate {
    state: Mutex<(usize, usize)>, // (running, limit)
    notify: Notify,
}

impl Gate {
    async fn enter(&self) {
        loop {
            let notified = self.notify.notified();
            {
                let mut s = self.state.lock().expect("gate");
                if s.0 < s.1 {
                    s.0 += 1;
                    return;
                }
            }
            notified.await;
        }
    }

    fn leave(&self) {
        self.state.lock().expect("gate").0 -= 1;
        self.notify.notify_waiters();
    }

    fn set_limit(&self, limit: usize) {
        self.state.lock().expect("gate").1 = limit.max(1);
        self.notify.notify_waiters();
    }
}

struct Slot<'a>(&'a Gate);
impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.leave();
    }
}

pub struct Transfers {
    entries: Mutex<HashMap<String, Entry>>,
    order: Mutex<Vec<String>>,
    gate: Gate,
}

impl Default for Transfers {
    fn default() -> Self {
        Self {
            entries: Mutex::default(),
            order: Mutex::default(),
            gate: Gate {
                state: Mutex::new((0, 3)),
                notify: Notify::new(),
            },
        }
    }
}

impl Transfers {
    fn update(&self, id: &str, f: impl FnOnce(&mut Entry)) -> Option<TransferInfo> {
        let mut map = self.entries.lock().expect("transfers");
        let e = map.get_mut(id)?;
        f(e);
        Some(e.info.clone())
    }

    pub fn list(&self) -> Vec<TransferInfo> {
        let map = self.entries.lock().expect("transfers");
        self.order
            .lock()
            .expect("transfer order")
            .iter()
            .filter_map(|id| map.get(id).map(|e| e.info.clone()))
            .collect()
    }

    pub(crate) fn set_limit(&self, n: u32) {
        self.gate.set_limit(n as usize);
    }

    pub(crate) fn cancel_all(&self) {
        for e in self.entries.lock().expect("transfers").values_mut() {
            e.cancel.cancel();
            if let Some(tx) = e.pending.take() {
                let _ = tx.send((ConflictDecision::Cancel, false));
            }
        }
    }

    pub fn active_count(&self) -> u32 {
        self.entries
            .lock()
            .expect("transfers")
            .values()
            .filter(|e| !e.info.state.is_finished())
            .count() as u32
    }

    fn insert(
        &self,
        info: TransferInfo,
        cancel: CancellationToken,
        sources: Vec<String>,
        results: Vec<ItemResult>,
    ) {
        let mut map = self.entries.lock().expect("transfers");
        let mut order = self.order.lock().expect("transfer order");
        if map.contains_key(&info.id) {
            return;
        }
        order.push(info.id.clone());
        order.sort_by_key(|id| {
            if *id == info.id {
                info.created_at
            } else {
                map.get(id).map_or(0, |e| e.info.created_at)
            }
        });
        map.insert(
            info.id.clone(),
            Entry {
                info,
                cancel,
                results,
                sources,
                pending: None,
            },
        );
        // Forget the oldest finished transfers.
        while order.len() > KEEP_FINISHED {
            let Some(pos) = order
                .iter()
                .position(|x| map.get(x).is_some_and(|e| e.info.state.is_finished()))
            else {
                break;
            };
            let old = order.remove(pos);
            map.remove(&old);
        }
    }
}

/// What is saved in `transfers.data` (the live state minus questions).
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    session_id: String,
    connection_id: String,
    label: String,
    direction: Direction,
    protocol: TransferProtocol,
    names: Vec<String>,
    sources: Vec<String>,
    source_dir: String,
    destination: String,
    state: TransferState,
    total_bytes: u64,
    done_bytes: u64,
    total_files: u32,
    done_files: u32,
    created_at: i64,
    finished_at: Option<i64>,
    counts: TransferCounts,
    error: Option<ErrorCode>,
    retry_of: Option<String>,
    attempt: u32,
    #[serde(default)]
    bulk_id: Option<String>,
    #[serde(default)]
    conflict_policy: ConflictPolicy,
    #[serde(default)]
    protocol_fixed: bool,
    #[serde(default)]
    create_destination: bool,
}

fn enum_text<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn to_row(info: &TransferInfo, sources: &[String]) -> repo::transfers::TransferRow {
    let stored = Stored {
        session_id: info.session_id.clone(),
        connection_id: info.connection_id.clone(),
        label: info.label.clone(),
        direction: info.direction,
        protocol: info.protocol,
        names: info.names.clone(),
        sources: sources.to_vec(),
        source_dir: info.source_dir.clone(),
        destination: info.destination.clone(),
        state: info.state,
        total_bytes: info.total_bytes,
        done_bytes: info.done_bytes,
        total_files: info.total_files,
        done_files: info.done_files,
        created_at: info.created_at,
        finished_at: info.finished_at,
        counts: info.counts.clone(),
        error: info.error.as_ref().map(|e| e.code),
        retry_of: info.retry_of.clone(),
        attempt: info.attempt,
        bulk_id: info.bulk_id.clone(),
        conflict_policy: info.conflict_policy,
        protocol_fixed: info.protocol_fixed,
        create_destination: info.create_destination,
    };
    repo::transfers::TransferRow {
        id: info.id.clone(),
        connection_id: Some(info.connection_id.clone()),
        connection_label: info.label.clone(),
        protocol: enum_text(&info.protocol),
        direction: enum_text(&info.direction),
        status: enum_text(&info.state),
        created_at: info.created_at,
        finished_at: info.finished_at,
        data: serde_json::to_string(&stored).unwrap_or_default(),
    }
}

/// A saved transfer as it appears after a restart: anything that was not
/// finished is «interrupted».
fn from_row(row: &repo::transfers::TransferRow) -> Option<(TransferInfo, Vec<String>)> {
    let s: Stored = serde_json::from_str(&row.data).ok()?;
    let mut state = s.state;
    if !state.is_finished() {
        state = TransferState::Interrupted;
    }
    Some((
        TransferInfo {
            id: row.id.clone(),
            session_id: s.session_id,
            connection_id: s.connection_id,
            label: s.label,
            direction: s.direction,
            protocol: s.protocol,
            names: s.names,
            source_dir: s.source_dir,
            destination: s.destination,
            state,
            conflict: None,
            total_bytes: s.total_bytes,
            done_bytes: s.done_bytes,
            total_files: s.total_files,
            done_files: s.done_files,
            current: None,
            speed: None,
            eta_ms: None,
            created_at: s.created_at,
            finished_at: s.finished_at,
            counts: s.counts,
            error: s.error.map(AppError::new),
            retry_of: s.retry_of,
            attempt: s.attempt,
            max_attempts: MAX_RETRIES + 1,
            next_retry_at: None,
            bulk_id: s.bulk_id,
            conflict_policy: s.conflict_policy,
            protocol_fixed: s.protocol_fixed,
            create_destination: s.create_destination,
        },
        s.sources,
    ))
}

fn item_rows(results: &[ItemResult]) -> Vec<repo::transfers::ItemRow> {
    results
        .iter()
        .map(|r| repo::transfers::ItemRow {
            relative: r.relative.clone(),
            kind: enum_text(&r.kind),
            status: enum_text(&r.status),
            reason: r.reason.clone(),
            bytes: r.bytes as i64,
        })
        .collect()
}

fn item_from_row(r: repo::transfers::ItemRow) -> Option<ItemResult> {
    Some(ItemResult {
        kind: serde_json::from_value(serde_json::Value::String(r.kind)).ok()?,
        status: serde_json::from_value(serde_json::Value::String(r.status)).ok()?,
        relative: r.relative,
        reason: r.reason,
        bytes: r.bytes.max(0) as u64,
    })
}

/// Holder name of a transfer in its session.
fn holder(id: &str) -> String {
    format!("transfer:{id}")
}

/// Asks the UI through the transfer's state (`waiting_conflict`), so the
/// question survives a lock/unlock of the window.
struct UiResolver {
    state: Arc<AppState>,
    transfer_id: String,
}

impl ConflictResolver for UiResolver {
    fn resolve(&self, conflict: Conflict) -> BoxFuture<(ConflictDecision, bool)> {
        let policy = {
            let map = self.state.transfers.entries.lock().expect("transfers");
            map.get(&self.transfer_id)
                .map(|e| e.info.conflict_policy)
                .unwrap_or_default()
        };
        let fixed = match policy {
            ConflictPolicy::Ask => None,
            ConflictPolicy::Overwrite => Some(ConflictDecision::Overwrite),
            ConflictPolicy::Skip => Some(ConflictDecision::Skip),
            ConflictPolicy::Rename => Some(ConflictDecision::Rename),
        };
        if let Some(d) = fixed {
            return Box::pin(async move { (d, true) });
        }
        let (tx, rx) = oneshot::channel();
        let pending = PendingConflict {
            id: ids::new_id(),
            conflict,
        };
        let info = self.state.transfers.update(&self.transfer_id, |e| {
            e.info.state = TransferState::WaitingConflict;
            e.info.conflict = Some(pending);
            e.pending = Some(tx);
        });
        if let Some(info) = info {
            self.state.emit(TRANSFER_EVENT, &info);
        }
        let state = self.state.clone();
        let id = self.transfer_id.clone();
        Box::pin(async move {
            let answer = rx.await.unwrap_or((ConflictDecision::Cancel, false));
            if let Some(info) = state.transfers.update(&id, |e| {
                e.info.state = TransferState::Running;
                e.info.conflict = None;
            }) {
                state.emit(TRANSFER_EVENT, &info);
            }
            answer
        })
    }
}

/// Smoothed speed and ETA from successive samples.
struct Meter {
    last: Option<(std::time::Instant, u64)>,
    speed: Option<f64>,
}

impl Meter {
    fn sample(&mut self, done: u64, total: u64) -> (Option<u64>, Option<u64>) {
        let now = std::time::Instant::now();
        if let Some((t, b)) = self.last {
            let dt = now.duration_since(t).as_secs_f64();
            if dt > 0.0 {
                let inst = done.saturating_sub(b) as f64 / dt;
                // Exponential smoothing over roughly two seconds.
                self.speed = Some(match self.speed {
                    Some(s) => s * 0.88 + inst * 0.12,
                    None => inst,
                });
            }
        }
        self.last = Some((now, done));
        let speed = self.speed.filter(|s| *s >= 1.0);
        let eta = speed
            .filter(|_| total >= done && total > 0)
            .map(|s| (total.saturating_sub(done) as f64 / s * 1000.0) as u64);
        (speed.map(|s| s as u64), eta)
    }
}

fn counts(results: &[ItemResult]) -> TransferCounts {
    let mut c = TransferCounts::default();
    for r in results
        .iter()
        .filter(|r| r.kind != EntryKind::Dir || r.status != ItemStatus::Done)
    {
        match r.status {
            ItemStatus::Done => c.done += 1,
            ItemStatus::Skipped => c.skipped += 1,
            ItemStatus::Excluded => c.excluded += 1,
            ItemStatus::Failed => c.failed += 1,
            ItemStatus::Cancelled => c.cancelled += 1,
        }
    }
    c
}

fn final_state(c: &TransferCounts, cancelled: bool) -> TransferState {
    if cancelled || c.cancelled > 0 {
        TransferState::Cancelled
    } else if c.failed > 0 && c.done == 0 && c.skipped == 0 {
        TransferState::Failed
    } else if c.failed > 0 || c.excluded > 0 {
        TransferState::Partial
    } else {
        TransferState::Completed
    }
}

/// Merges the results of a retry over the previous ones (same relative path).
fn merge(results: &mut Vec<ItemResult>, newer: Vec<ItemResult>) {
    let index: HashMap<String, usize> = results
        .iter()
        .enumerate()
        .map(|(i, r)| (r.relative.clone(), i))
        .collect();
    for r in newer {
        match index.get(&r.relative) {
            Some(&i) => results[i] = r,
            None => results.push(r),
        }
    }
}

fn lost_items(results: &[ItemResult]) -> HashSet<String> {
    let lost = FsError::Connection.code_str();
    results
        .iter()
        .filter(|r| r.status == ItemStatus::Failed && r.reason.as_deref() == Some(lost.as_str()))
        .map(|r| r.relative.clone())
        .collect()
}

/// Options of transfers started by bulk operations.
#[derive(Clone, Default)]
pub(crate) struct EnqueueOptions {
    /// Fixed protocol (no automatic fallback); `None`: the connection's.
    pub protocol: Option<TransferProtocol>,
    pub conflict_policy: ConflictPolicy,
    pub bulk_id: Option<String>,
    /// Create the remote destination folder first (uploads).
    pub create_destination: bool,
}

/// How the next attempt is limited.
#[derive(Clone, Default)]
struct Scope {
    only: Option<HashSet<String>>,
    skip: Option<HashSet<String>>,
}

impl AppState {
    /// Queues a transfer on a connected session. `sources` are absolute
    /// paths on the source side (local for uploads), all in one folder.
    pub async fn transfer_start(
        self: &Arc<Self>,
        session_id: &str,
        direction: Direction,
        sources: Vec<String>,
        destination: String,
    ) -> AppResult<TransferInfo> {
        self.require_unlocked().await?;
        let session = self
            .sessions
            .list()
            .into_iter()
            .find(|s| s.id == session_id)
            .ok_or_else(|| AppError::new(ErrorCode::SessionNotFound))?;
        self.enqueue(
            &session.connection_id,
            Some(session_id.to_owned()),
            direction,
            sources,
            destination,
            Scope::default(),
            None,
            EnqueueOptions::default(),
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn enqueue(
        self: &Arc<Self>,
        connection_id: &str,
        session_id: Option<String>,
        direction: Direction,
        sources: Vec<String>,
        destination: String,
        scope: Scope,
        retry_of: Option<String>,
        opts: EnqueueOptions,
    ) -> AppResult<TransferInfo> {
        let h = self.require_unlocked().await?;
        let invalid = || AppError::new(ErrorCode::InvalidInput);
        if sources.is_empty() || sources.len() > 10_000 {
            return Err(invalid());
        }
        let sources: Vec<String> = sources
            .iter()
            .map(|s| normalize_absolute(s))
            .collect::<Result<_, _>>()
            .map_err(|_| invalid())?;
        let destination = normalize_absolute(&destination).map_err(|_| invalid())?;
        let source_dir = parent(&sources[0]);
        if sources.iter().any(|s| parent(s) != source_dir || s == "/") {
            return Err(invalid());
        }
        let cid = connection_id.to_owned();
        let conn = h
            .store
            .call(move |c| repo::connections::get(c, &cid))
            .await?
            .ok_or_else(|| AppError::new(ErrorCode::ConnectionNotFound))?
            .connection;
        let id = ids::new_id();
        // With a session given, it must be usable now (immediate feedback).
        let session = match &session_id {
            Some(sid) => Some(self.sessions.retain(sid, &holder(&id), false)?),
            None => None,
        };
        let label = session
            .as_ref()
            .map(|(s, _)| s.label.clone())
            .unwrap_or_else(|| {
                format!(
                    "{} ({}@{}:{})",
                    conn.name, conn.username, conn.host, conn.port
                )
            });
        let info = TransferInfo {
            id: id.clone(),
            session_id: session_id.clone().unwrap_or_default(),
            connection_id: conn.id.clone(),
            label,
            direction,
            protocol: opts.protocol.unwrap_or(conn.transfer_protocol),
            names: sources.iter().map(|s| file_name(s).to_owned()).collect(),
            source_dir,
            destination: destination.clone(),
            state: TransferState::Queued,
            conflict: None,
            total_bytes: 0,
            done_bytes: 0,
            total_files: 0,
            done_files: 0,
            current: None,
            speed: None,
            eta_ms: None,
            created_at: time::now_ms(),
            finished_at: None,
            counts: TransferCounts::default(),
            error: None,
            retry_of,
            attempt: 1,
            max_attempts: MAX_RETRIES + 1,
            next_retry_at: None,
            bulk_id: opts.bulk_id,
            conflict_policy: opts.conflict_policy,
            protocol_fixed: opts.protocol.is_some(),
            create_destination: opts.create_destination && direction == Direction::Upload,
        };
        let cancel = CancellationToken::new();
        self.transfers
            .insert(info.clone(), cancel.clone(), sources.clone(), vec![]);
        self.persist(&info.id).await;
        self.emit(TRANSFER_EVENT, &info);

        let state = self.clone();
        tokio::spawn(async move {
            let job = Job {
                direction,
                sources,
                destination,
                only: scope.only,
                skip: scope.skip,
            };
            state
                .run_transfer(&id, session.map(|(s, ssh)| (s.id, ssh)), job, cancel)
                .await;
        });
        Ok(info)
    }

    /// Queues one transfer of a bulk operation (no session given: it uses
    /// or opens one for the connection, like automatic retries).
    pub(crate) async fn enqueue_bulk(
        self: &Arc<Self>,
        connection_id: &str,
        direction: Direction,
        sources: Vec<String>,
        destination: String,
        opts: EnqueueOptions,
    ) -> AppResult<TransferInfo> {
        self.enqueue(
            connection_id,
            None,
            direction,
            sources,
            destination,
            Scope::default(),
            None,
            opts,
        )
        .await
    }

    /// Saves the transfer row (buffered while locked).
    async fn persist(&self, id: &str) {
        let row = {
            let map = self.transfers.entries.lock().expect("transfers");
            map.get(id).map(|e| to_row(&e.info, &e.sources))
        };
        if let Some(row) = row {
            self.write_or_buffer(PendingWrite::Transfer(row)).await;
        }
    }

    async fn persist_items(&self, id: &str, items: &[ItemResult]) {
        if !items.is_empty() {
            self.write_or_buffer(PendingWrite::TransferItems(id.to_owned(), item_rows(items)))
                .await;
        }
    }

    /// A connected session for the connection, registered for `holder_id`.
    /// Reuses a live one or opens a new one (closed with its last user).
    /// Waits while the vault is locked (credentials are needed).
    pub(crate) async fn session_for(
        self: &Arc<Self>,
        connection_id: &str,
        holder_id: &str,
        cancel: &CancellationToken,
    ) -> AppResult<(String, Arc<SshSession>)> {
        while self.require_unlocked().await.is_err() {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                _ = cancel.cancelled() => return Err(AppError::new(ErrorCode::TransferCancelled)),
            }
        }
        let live = self
            .sessions
            .list()
            .into_iter()
            .find(|s| s.connection_id == connection_id && s.state == SessionState::Connected);
        if let Some(s) = live
            && let Ok((info, ssh)) = self.sessions.retain(&s.id, holder_id, false)
        {
            return Ok((info.id, ssh));
        }
        let opened = self.session_open_as(connection_id, false, true).await?;
        let deadline = tokio::time::Instant::now() + RECONNECT_TIMEOUT;
        loop {
            let now = self.sessions.list().into_iter().find(|s| s.id == opened.id);
            match now.map(|s| s.state) {
                Some(SessionState::Connected) => {
                    let (info, ssh) = self.sessions.retain(&opened.id, holder_id, true)?;
                    return Ok((info.id, ssh));
                }
                Some(SessionState::Connecting) => {}
                // Failed: keep the real reason (knocking, host key, auth…).
                _ => {
                    let reason = self.sessions.last_failure(&opened.id);
                    return Err(
                        reason.unwrap_or_else(|| AppError::new(ErrorCode::SshConnectionLost))
                    );
                }
            }
            if tokio::time::Instant::now() > deadline {
                // Nobody holds it yet: do not leave it connecting or open.
                let _ = self.close_session(&opened.id).await;
                return Err(AppError::new(ErrorCode::SshTimeout));
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(200)) => {}
                _ = cancel.cancelled() => {
                    let _ = self.close_session(&opened.id).await;
                    return Err(AppError::new(ErrorCode::TransferCancelled));
                }
            }
        }
    }

    /// One attempt with the right protocol: SFTP, or SCP when the
    /// connection asks for it or the server has no SFTP.
    async fn attempt(
        self: &Arc<Self>,
        id: &str,
        ssh: &SshSession,
        protocol: TransferProtocol,
        job: &Job,
        progress: &Progress,
        cancel: &CancellationToken,
    ) -> Result<(TransferProtocol, Vec<ItemResult>), (TransferProtocol, FsError)> {
        let resolver = UiResolver {
            state: self.clone(),
            transfer_id: id.to_owned(),
        };
        let fixed = {
            let map = self.transfers.entries.lock().expect("transfers");
            map.get(id).is_some_and(|e| e.info.protocol_fixed)
        };
        if protocol == TransferProtocol::Sftp
            && let Ok(sftp) = ssh.sftp().await
        {
            let fs = RemoteFs::new(sftp);
            return engine::run(job, &fs, &resolver, progress, cancel)
                .await
                .map(|r| (TransferProtocol::Sftp, r))
                .map_err(|e| (TransferProtocol::Sftp, e));
        }
        if protocol == TransferProtocol::Sftp && ssh.is_closed() {
            return Err((protocol, FsError::Connection));
        }
        if protocol == TransferProtocol::Sftp && fixed {
            return Err((protocol, FsError::SftpUnavailable));
        }
        scp::run(job, ssh, &resolver, progress, cancel)
            .await
            .map(|r| (TransferProtocol::Scp, r))
            .map_err(|e| (TransferProtocol::Scp, e))
    }

    async fn run_transfer(
        self: &Arc<Self>,
        id: &str,
        session: Option<(String, Arc<SshSession>)>,
        mut job: Job,
        cancel: CancellationToken,
    ) {
        let entered = tokio::select! {
            _ = self.transfers.gate.enter() => true,
            _ = cancel.cancelled() => false,
        };
        let _slot = entered.then(|| Slot(&self.transfers.gate));
        let (connection_id, mut protocol) = {
            let map = self.transfers.entries.lock().expect("transfers");
            match map.get(id) {
                Some(e) => (e.info.connection_id.clone(), e.info.protocol),
                None => return,
            }
        };
        let mut session = session;
        let mut results: Vec<ItemResult> = vec![];
        let mut error: Option<AppError> = None;
        let progress = Arc::new(Progress::default());
        let mut attempt = 1u32;
        let mut leftovers: Vec<String> = vec![];
        // Resuming after the application was closed: temporary files of
        // the top-level items may remain from the killed run.
        let resumed = {
            let map = self.transfers.entries.lock().expect("transfers");
            map.get(id)
                .and_then(|e| e.info.retry_of.clone())
                .is_some_and(|orig| {
                    map.get(&orig)
                        .is_some_and(|o| o.info.state == TransferState::Interrupted)
                })
        };
        if resumed {
            for src in &job.sources {
                let pattern = format!(".{}.sshm-", file_name(src));
                match job.direction {
                    Direction::Upload => {
                        leftovers.push(format!("{}/{pattern}*.part", job.destination))
                    }
                    Direction::Download => {
                        if let Ok(rd) = std::fs::read_dir(&job.destination) {
                            for e in rd.flatten() {
                                let n = e.file_name().to_string_lossy().into_owned();
                                if n.starts_with(&pattern) && n.ends_with(".part") {
                                    let _ = std::fs::remove_file(e.path());
                                }
                            }
                        }
                    }
                }
            }
        }

        while entered && !cancel.is_cancelled() {
            // A session for this attempt (a failed reconnection counts as a
            // failed attempt).
            let usable = match session.take() {
                Some(s) if !s.1.is_closed() => Ok(s),
                previous => {
                    if let Some((old, _)) = previous {
                        self.session_release(&old, &holder(id)).await;
                    }
                    self.session_for(&connection_id, &holder(id), &cancel).await
                }
            };
            let lost_whole = match usable {
                Err(e) => {
                    let network = e.category == sshm_core::error::ErrorCategory::Network
                        || e.code == ErrorCode::SshTimeout;
                    error = Some(e);
                    if !network || attempt == 1 {
                        break;
                    }
                    true
                }
                Ok((sid, ssh)) => {
                    // Temporary files left by an attempt that lost its connection.
                    for tmp in leftovers.drain(..) {
                        // A pattern keeps its `*` outside the quotes.
                        let arg = match tmp.strip_suffix("*.part") {
                            Some(prefix) => format!("{}*.part", scp::shell_quote(prefix)),
                            None => scp::shell_quote(&tmp),
                        };
                        let _ = ssh
                            .exec_output(&format!("rm -rf -- {arg}"), Duration::from_secs(15), 0)
                            .await;
                    }
                    let create = {
                        let map = self.transfers.entries.lock().expect("transfers");
                        map.get(id).is_some_and(|e| e.info.create_destination)
                    };
                    if create && job.direction == Direction::Upload {
                        // Errors show up as the copy's own error just after.
                        let _ = ssh
                            .exec_status(
                                &format!("mkdir -p -- {}", scp::shell_quote(&job.destination)),
                                Duration::from_secs(15),
                            )
                            .await;
                    }
                    if let Some(info) = self.transfers.update(id, |e| {
                        e.info.state = TransferState::Running;
                        e.info.session_id = sid.clone();
                        e.info.attempt = attempt;
                        e.info.next_retry_at = None;
                    }) {
                        self.emit(TRANSFER_EVENT, &info);
                        self.persist(id).await;
                    }
                    // Each attempt counts its own bytes from zero.
                    progress.done_bytes.store(0, Ordering::Relaxed);
                    progress.done_files.store(0, Ordering::Relaxed);
                    let ticker = self.spawn_ticker(id, progress.clone());
                    let outcome = self
                        .attempt(id, &ssh, protocol, &job, &progress, &cancel)
                        .await;
                    ticker.abort();
                    let done_now = progress.drain_completed();
                    self.persist_items(id, &done_now).await;
                    leftovers.extend(progress.leftovers.lock().expect("progress").drain(..));
                    // Whatever the error looked like, a dead connection is
                    // the cause: it may take a moment to be noticed.
                    let failed = match &outcome {
                        Ok((_, r)) => r.iter().any(|x| x.status == ItemStatus::Failed),
                        Err(_) => true,
                    };
                    let mut gone = false;
                    if failed && !cancel.is_cancelled() {
                        for _ in 0..30 {
                            if ssh.is_closed() {
                                gone = true;
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    }
                    session = Some((sid, ssh));
                    match outcome {
                        Ok((p, mut r)) => {
                            protocol = p;
                            if gone {
                                let lost = FsError::Connection.code_str();
                                for x in r.iter_mut().filter(|x| x.status == ItemStatus::Failed) {
                                    x.reason = Some(lost.clone());
                                }
                            }
                            merge(&mut results, r);
                            error = None;
                            false
                        }
                        Err((p, e)) => {
                            protocol = p;
                            let lost = gone || e == FsError::Connection;
                            error = Some(if lost {
                                AppError::new(ErrorCode::SshConnectionLost)
                            } else {
                                AppError::from(e)
                            });
                            lost
                        }
                    }
                }
            };
            let lost = lost_items(&results);
            let retry = (lost_whole || !lost.is_empty())
                && attempt <= MAX_RETRIES
                && !cancel.is_cancelled()
                && self.auto_retry_enabled().await;
            if !retry {
                break;
            }
            // Next attempt: only what was lost (or everything not done).
            let done: HashSet<String> = results
                .iter()
                .filter(|r| r.status == ItemStatus::Done)
                .map(|r| r.relative.clone())
                .collect();
            if !lost.is_empty() {
                job.only = Some(lost);
                job.skip = None;
            } else if !done.is_empty() {
                job.skip = Some(done);
            }
            let wait = Duration::from_secs(2u64.pow(attempt));
            if let Some(info) = self.transfers.update(id, |e| {
                e.info.state = TransferState::Retrying;
                e.info.attempt = attempt;
                e.info.protocol = protocol;
                e.info.next_retry_at = Some(time::now_ms() + wait.as_millis() as i64);
                e.info.current = None;
                e.info.speed = None;
            }) {
                self.emit(TRANSFER_EVENT, &info);
            }
            tracing::info!(transfer = %id, attempt, "connection lost, retrying");
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = cancel.cancelled() => {}
            }
            attempt += 1;
        }
        if let Some((sid, _)) = session.take() {
            self.session_release(&sid, &holder(id)).await;
        }

        let c = counts(&results);
        let state = if cancel.is_cancelled() {
            TransferState::Cancelled
        } else if error.is_some() && (results.is_empty() || !lost_items(&results).is_empty()) {
            TransferState::Failed
        } else {
            final_state(&c, false)
        };
        let total_done: u64 = results
            .iter()
            .filter(|r| r.status == ItemStatus::Done)
            .map(|r| r.bytes)
            .sum();
        let info = self.transfers.update(id, |e| {
            e.info.state = state;
            e.info.attempt = attempt;
            e.info.protocol = protocol;
            e.info.conflict = None;
            e.info.total_bytes = e
                .info
                .total_bytes
                .max(progress.total_bytes.load(Ordering::Relaxed));
            e.info.total_files = e
                .info
                .total_files
                .max(progress.total_files.load(Ordering::Relaxed));
            e.info.done_bytes = total_done.max(e.info.done_bytes.min(e.info.total_bytes));
            e.info.done_files = c.done;
            e.info.current = None;
            e.info.speed = None;
            e.info.eta_ms = None;
            e.info.next_retry_at = None;
            e.info.finished_at = Some(time::now_ms());
            e.info.counts = c.clone();
            e.info.error = if state == TransferState::Completed {
                None
            } else {
                error.clone()
            };
            e.results = results.clone();
            e.pending = None;
        });
        let Some(info) = info else { return };
        self.persist(id).await;
        self.persist_items(id, &results).await;
        self.emit(TRANSFER_EVENT, &info);
        let (sev, out, action) = match state {
            TransferState::Completed => (Severity::Info, Outcome::Success, "transfer_completed"),
            TransferState::Partial => (Severity::Warning, Outcome::Failure, "transfer_partial"),
            TransferState::Cancelled => (Severity::Info, Outcome::Cancelled, "transfer_cancelled"),
            _ => (Severity::Warning, Outcome::Failure, "transfer_failed"),
        };
        let mut ev = ActivityEvent::new(ActivityCategory::Transfer, action, sev, out)
            .detail(
                "direction",
                serde_json::to_value(info.direction).unwrap_or_default(),
            )
            .detail(
                "protocol",
                serde_json::to_value(info.protocol).unwrap_or_default(),
            )
            .detail("files", info.counts.done)
            .detail("failed", info.counts.failed)
            .detail("attempts", info.attempt)
            .detail("bytes", info.done_bytes);
        ev.connection_id = Some(info.connection_id.clone());
        ev.connection_label = Some(info.label.clone());
        ev.session_id = Some(info.session_id.clone());
        ev.transfer_id = Some(info.id.clone());
        ev.duration_ms = info.finished_at.map(|f| f - info.created_at);
        if let Some(e) = &info.error {
            ev = ev.detail("code", serde_json::to_value(e.code).unwrap_or_default());
        }
        self.record(ev).await;
    }

    fn spawn_ticker(
        self: &Arc<Self>,
        id: &str,
        progress: Arc<Progress>,
    ) -> tokio::task::JoinHandle<()> {
        let state = self.clone();
        let id = id.to_owned();
        tokio::spawn(async move {
            let mut meter = Meter {
                last: None,
                speed: None,
            };
            let mut ticks = 0u32;
            loop {
                tokio::time::sleep(TICK).await;
                ticks += 1;
                let done = progress.done_bytes.load(Ordering::Relaxed);
                let total = progress.total_bytes.load(Ordering::Relaxed);
                let (speed, eta) = meter.sample(done, total);
                let current = progress.current.lock().expect("progress").clone();
                let info = state.transfers.update(&id, |e| {
                    e.info.done_bytes = done;
                    e.info.total_bytes = total;
                    e.info.done_files = progress.done_files.load(Ordering::Relaxed);
                    e.info.total_files = progress.total_files.load(Ordering::Relaxed);
                    e.info.current = (!current.is_empty()).then_some(current);
                    e.info.speed = speed;
                    e.info.eta_ms = eta;
                });
                match info {
                    Some(i) if !i.state.is_finished() => state.emit(TRANSFER_EVENT, &i),
                    _ => return,
                }
                if ticks.is_multiple_of(SAVE_EVERY) {
                    let done_now = progress.drain_completed();
                    state.persist_items(&id, &done_now).await;
                    state.persist(&id).await;
                }
            }
        })
    }

    async fn auto_retry_enabled(&self) -> bool {
        self.settings_snapshot().await.transfers_auto_retry
    }

    /// Restores saved transfers after unlocking; unfinished ones become
    /// «interrupted» (the application was closed meanwhile).
    pub(crate) async fn load_saved_transfers(&self) {
        let Ok(h) = self.require_unlocked().await else {
            return;
        };
        let rows = match h
            .store
            .call(|c| repo::transfers::recent(c, KEEP_FINISHED as u32))
            .await
        {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(code = ?e.code, "could not load saved transfers");
                return;
            }
        };
        for row in rows.iter().rev() {
            let known = self
                .transfers
                .entries
                .lock()
                .expect("transfers")
                .contains_key(&row.id);
            if known {
                continue;
            }
            if let Some((info, sources)) = from_row(row) {
                let changed = info.state.as_str_changed(&row.status);
                self.transfers.insert(
                    info.clone(),
                    CancellationToken::new(),
                    sources.clone(),
                    vec![],
                );
                if changed {
                    self.write_or_buffer(PendingWrite::Transfer(to_row(&info, &sources)))
                        .await;
                }
            }
        }
    }

    pub async fn transfer_resolve_conflict(
        &self,
        transfer_id: &str,
        conflict_id: &str,
        decision: ConflictDecision,
        apply_to_all: bool,
    ) -> AppResult<()> {
        self.require_unlocked().await?;
        let tx = {
            let mut map = self.transfers.entries.lock().expect("transfers");
            let e = map
                .get_mut(transfer_id)
                .ok_or_else(|| AppError::new(ErrorCode::TransferNotFound))?;
            if e.info.conflict.as_ref().map(|c| c.id.as_str()) != Some(conflict_id) {
                return Err(AppError::new(ErrorCode::ConflictNotFound));
            }
            e.pending.take()
        };
        tx.ok_or_else(|| AppError::new(ErrorCode::ConflictNotFound))?
            .send((decision, apply_to_all))
            .map_err(|_| AppError::new(ErrorCode::ConflictNotFound))
    }

    pub async fn transfer_cancel(&self, id: &str) -> AppResult<()> {
        self.require_unlocked().await?;
        let mut map = self.transfers.entries.lock().expect("transfers");
        let e = map
            .get_mut(id)
            .ok_or_else(|| AppError::new(ErrorCode::TransferNotFound))?;
        e.cancel.cancel();
        if let Some(tx) = e.pending.take() {
            let _ = tx.send((ConflictDecision::Cancel, false));
        }
        Ok(())
    }

    pub async fn transfer_cancel_all(&self) -> AppResult<()> {
        self.require_unlocked().await?;
        self.transfers.cancel_all();
        Ok(())
    }

    /// Runs again what did not finish: the failed and cancelled items, or,
    /// for an interrupted transfer, everything not yet copied.
    pub async fn transfer_retry(self: &Arc<Self>, id: &str) -> AppResult<TransferInfo> {
        self.require_unlocked().await?;
        let results = self.transfer_results(id).await?;
        let (info, sources) = {
            let map = self.transfers.entries.lock().expect("transfers");
            let e = map
                .get(id)
                .ok_or_else(|| AppError::new(ErrorCode::TransferNotFound))?;
            if !e.info.state.is_finished() {
                return Err(AppError::new(ErrorCode::InvalidInput));
            }
            (e.info.clone(), e.sources.clone())
        };
        let scope = if info.state == TransferState::Interrupted {
            Scope {
                only: None,
                skip: Some(
                    results
                        .iter()
                        .filter(|r| r.status == ItemStatus::Done)
                        .map(|r| r.relative.clone())
                        .collect(),
                ),
            }
        } else {
            let only: HashSet<String> = results
                .iter()
                .filter(|r| matches!(r.status, ItemStatus::Failed | ItemStatus::Cancelled))
                .map(|r| r.relative.clone())
                .collect();
            // A transfer that failed as a whole (no item results) runs again entirely.
            Scope {
                only: (!only.is_empty()).then_some(only),
                skip: None,
            }
        };
        self.enqueue(
            &info.connection_id,
            None,
            info.direction,
            sources,
            info.destination,
            scope,
            Some(id.to_owned()),
            EnqueueOptions {
                protocol: info.protocol_fixed.then_some(info.protocol),
                conflict_policy: info.conflict_policy,
                bulk_id: info.bulk_id.clone(),
                create_destination: info.create_destination,
            },
        )
        .await
    }

    /// Per-item results (RF-FT-13), from memory or from the database.
    pub async fn transfer_results(&self, id: &str) -> AppResult<Vec<ItemResult>> {
        let h = self.require_unlocked().await?;
        let in_memory = {
            let map = self.transfers.entries.lock().expect("transfers");
            let e = map
                .get(id)
                .ok_or_else(|| AppError::new(ErrorCode::TransferNotFound))?;
            e.results.clone()
        };
        if !in_memory.is_empty() {
            return Ok(in_memory);
        }
        let tid = id.to_owned();
        let rows = h
            .store
            .call(move |c| repo::transfers::items(c, &tid))
            .await?;
        Ok(rows.into_iter().filter_map(item_from_row).collect())
    }

    /// Removes finished transfers from the list (`None`: all finished).
    pub async fn transfer_dismiss(&self, id: Option<String>) -> AppResult<()> {
        self.require_unlocked().await?;
        let removed: Vec<String> = {
            let mut map = self.transfers.entries.lock().expect("transfers");
            let mut order = self.transfers.order.lock().expect("transfer order");
            let mut removed = vec![];
            order.retain(|x| {
                let finished = map.get(x).is_some_and(|e| e.info.state.is_finished());
                let remove = finished && id.as_ref().is_none_or(|i| i == x);
                if remove {
                    map.remove(x);
                    removed.push(x.clone());
                }
                !remove
            });
            removed
        };
        for r in removed {
            self.write_or_buffer(PendingWrite::TransferDelete(r)).await;
        }
        Ok(())
    }

    pub async fn transfers_list(&self) -> AppResult<Vec<TransferInfo>> {
        self.require_unlocked().await?;
        Ok(self.transfers.list())
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    pub(crate) fn row(
        info: &crate::model::TransferInfo,
        sources: &[String],
    ) -> sshm_storage::repo::transfers::TransferRow {
        super::to_row(info, sources)
    }
}

trait StateText {
    fn as_str_changed(&self, saved: &str) -> bool;
}

impl StateText for TransferState {
    fn as_str_changed(&self, saved: &str) -> bool {
        enum_text(self) != saved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(rel: &str, kind: EntryKind, status: ItemStatus, reason: Option<&str>) -> ItemResult {
        ItemResult {
            relative: rel.into(),
            kind,
            status,
            reason: reason.map(Into::into),
            bytes: 0,
        }
    }

    #[test]
    fn final_states() {
        use EntryKind::*;
        use ItemStatus::*;
        let st = |v: Vec<ItemResult>| final_state(&counts(&v), false);
        assert_eq!(
            st(vec![r("d", Dir, Done, None), r("f", File, Done, None)]),
            TransferState::Completed
        );
        assert_eq!(
            st(vec![r("a", File, Done, None), r("b", File, Skipped, None)]),
            TransferState::Completed
        );
        assert_eq!(
            st(vec![
                r("a", File, Done, None),
                r("l", Symlink, Excluded, None)
            ]),
            TransferState::Partial
        );
        assert_eq!(
            st(vec![r("a", File, Done, None), r("b", File, Failed, None)]),
            TransferState::Partial
        );
        assert_eq!(st(vec![r("a", File, Failed, None)]), TransferState::Failed);
        assert_eq!(
            st(vec![
                r("a", File, Done, None),
                r("b", File, Cancelled, None)
            ]),
            TransferState::Cancelled
        );
        assert_eq!(
            final_state(&TransferCounts::default(), true),
            TransferState::Cancelled
        );
        let c = counts(&[r("d", Dir, Done, None), r("f", File, Done, None)]);
        assert_eq!(c.done, 1, "folders are not counted as files");
    }

    #[test]
    fn retries_merge_results_and_find_lost_items() {
        let lost = FsError::Connection.code_str();
        let mut all = vec![
            r("a", EntryKind::File, ItemStatus::Done, None),
            r("b", EntryKind::File, ItemStatus::Failed, Some(&lost)),
            r(
                "c",
                EntryKind::File,
                ItemStatus::Failed,
                Some("FS_PERMISSION_DENIED"),
            ),
        ];
        assert_eq!(lost_items(&all), HashSet::from(["b".to_owned()]));
        merge(
            &mut all,
            vec![r("b", EntryKind::File, ItemStatus::Done, None)],
        );
        assert_eq!(all.len(), 3);
        assert!(lost_items(&all).is_empty());
        assert_eq!(final_state(&counts(&all), false), TransferState::Partial);
    }

    #[test]
    fn saved_transfers_come_back_interrupted() {
        let info = TransferInfo {
            id: "t".into(),
            session_id: "s".into(),
            connection_id: "c".into(),
            label: "srv".into(),
            direction: Direction::Upload,
            protocol: TransferProtocol::Scp,
            names: vec!["a".into()],
            source_dir: "/x".into(),
            destination: "/y".into(),
            state: TransferState::Running,
            conflict: None,
            total_bytes: 10,
            done_bytes: 4,
            total_files: 2,
            done_files: 1,
            current: Some("a".into()),
            speed: Some(1),
            eta_ms: Some(1),
            created_at: 5,
            finished_at: None,
            counts: TransferCounts::default(),
            error: None,
            retry_of: None,
            attempt: 2,
            max_attempts: 4,
            next_retry_at: None,
            bulk_id: Some("b1".into()),
            conflict_policy: ConflictPolicy::Rename,
            protocol_fixed: true,
            create_destination: true,
        };
        let row = to_row(&info, &["/x/a".into()]);
        assert_eq!(row.status, "running");
        let (back, sources) = from_row(&row).unwrap();
        assert_eq!(back.state, TransferState::Interrupted);
        assert_eq!(back.protocol, TransferProtocol::Scp);
        assert_eq!(back.bulk_id.as_deref(), Some("b1"));
        assert_eq!(back.conflict_policy, ConflictPolicy::Rename);
        assert!(back.protocol_fixed);
        assert_eq!(sources, ["/x/a"]);
        assert_eq!(back.done_bytes, 4);
        let done = TransferInfo {
            state: TransferState::Completed,
            ..info
        };
        assert_eq!(
            from_row(&to_row(&done, &[])).unwrap().0.state,
            TransferState::Completed
        );
    }

    #[test]
    fn meter_gives_speed_and_eta() {
        let mut m = Meter {
            last: None,
            speed: None,
        };
        assert_eq!(m.sample(0, 1000), (None, None));
        std::thread::sleep(Duration::from_millis(100));
        let (speed, eta) = m.sample(100, 1000);
        assert!(speed.unwrap() > 500 && eta.unwrap() > 0);
        let mut m = Meter {
            last: None,
            speed: None,
        };
        m.sample(0, 0);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(m.sample(100, 0).1, None, "no ETA without a total");
    }
}
