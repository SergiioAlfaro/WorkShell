//! Bulk operations (Phase 9, ADR-49): one command, upload or download on
//! several servers.
//!
//! - Nothing runs on selection: every run starts from an explicit command
//!   with the exact list of servers, after a confirmation in the UI; risky
//!   runs (destructive or privileged command, sensitive group, `root` user)
//!   also need the number of servers typed by the user, checked here.
//! - Every server is independent: its own session (host-key verification
//!   and authentication as usual), its own result. The run never reports
//!   a global success: the UI shows the count per state.
//! - Commands run as the connection's user on a separate exec channel; no
//!   `sudo` is ever added. Concurrency is limited (1–16) and runs can be
//!   cancelled (SIGTERM + channel close on each server still running).
//! - Runs live in memory only. The activity log gets counts, never the
//!   command text or its output; the command text goes to the encrypted
//!   command history only if that history is enabled and the text does not
//!   look like it carries a secret.
//! - Transfers are ordinary queue transfers tagged with the run id, with a
//!   fixed conflict policy and protocol.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sshm_core::activity::{ActivityCategory, ActivityEvent, Outcome, Severity};
use sshm_core::model::{Connection, TransferProtocol};
use sshm_core::{AppError, AppResult, ErrorCode, ids, time};
use sshm_ssh::client::OutputStream;
use sshm_storage::repo;
use sshm_transfer::model::Direction;
use sshm_transfer::names::{normalize_absolute, parent};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::model::{
    BULK_EVENT, BULK_OUTPUT_EVENT, BulkCommandCheck, BulkCommandInput, BulkDownloadInput, BulkItem,
    BulkItemState, BulkKind, BulkOutputEvent, BulkRun, BulkUploadInput, ConflictPolicy,
    TransferState,
};
use crate::services::sessions::label_of;
use crate::services::transfers::EnqueueOptions;
use crate::state::AppState;

pub const MAX_TARGETS: usize = 500;
pub const MAX_CONCURRENCY: u32 = 16;
pub const MAX_COMMAND_CHARS: usize = 8192;
pub const MAX_TIMEOUT_SECS: u32 = 24 * 3600;
/// Output kept per stream and server.
pub const MAX_OUTPUT: usize = 256 * 1024;
const FLUSH_EVERY: Duration = Duration::from_millis(200);
/// Finished runs kept in memory.
const KEEP_FINISHED: usize = 20;

// ----- command rules (shared with the UI) ----------------------------------

#[derive(serde::Deserialize)]
struct Rules {
    destructive: Vec<String>,
    privileged: Vec<String>,
    secret: Vec<String>,
}

fn rules() -> &'static Rules {
    static RULES: std::sync::OnceLock<Rules> = std::sync::OnceLock::new();
    RULES.get_or_init(|| {
        serde_json::from_str(include_str!("../../../src/shared/bulk/command-rules.json"))
            .expect("command-rules.json is valid")
    })
}

/// Same normalisation as `src/features/bulk/rules.ts`.
fn normalize(command: &str) -> String {
    let lowered: String = command
        .to_lowercase()
        .chars()
        .map(|c| {
            if ";|&()`'\"\n\r\t".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    format!(
        " {} ",
        lowered.split_whitespace().collect::<Vec<_>>().join(" ")
    )
}

pub fn check_command(command: &str) -> BulkCommandCheck {
    let n = normalize(command);
    let r = rules();
    let any = |list: &[String]| list.iter().any(|p| n.contains(p.as_str()));
    BulkCommandCheck {
        destructive: any(&r.destructive),
        privileged: any(&r.privileged),
        secret: any(&r.secret),
    }
}

// ----- in-memory runs ---------------------------------------------------------

struct RunEntry {
    run: BulkRun,
    cancel: CancellationToken,
    /// Output not yet sent to the UI, by item index.
    pending: HashMap<usize, (Vec<u8>, Vec<u8>)>,
}

#[derive(Default)]
pub struct BulkRuns {
    runs: Mutex<HashMap<String, RunEntry>>,
}

impl BulkRuns {
    fn with<T>(&self, id: &str, f: impl FnOnce(&mut RunEntry) -> T) -> Option<T> {
        self.runs.lock().expect("bulk").get_mut(id).map(f)
    }

    fn snapshot(&self, id: &str) -> Option<BulkRun> {
        self.with(id, |e| e.run.clone())
    }

    /// Cancels every command run (on lock and reset).
    pub(crate) fn cancel_commands(&self) {
        for e in self.runs.lock().expect("bulk").values() {
            if e.run.kind == BulkKind::Command {
                e.cancel.cancel();
            }
        }
    }

    pub(crate) fn clear(&self) {
        let mut map = self.runs.lock().expect("bulk");
        for e in map.values() {
            e.cancel.cancel();
        }
        map.clear();
    }

    fn prune(&self) {
        let mut map = self.runs.lock().expect("bulk");
        let mut finished: Vec<(i64, String)> = map
            .values()
            .filter_map(|e| e.run.finished_at.map(|t| (t, e.run.id.clone())))
            .collect();
        if finished.len() > KEEP_FINISHED {
            finished.sort();
            for (_, id) in &finished[..finished.len() - KEEP_FINISHED] {
                map.remove(id);
            }
        }
    }
}

/// Decodes as much UTF-8 as is complete; an incomplete character at the
/// end stays in the buffer for the next chunk.
fn drain_utf8(buf: &mut Vec<u8>, last: bool) -> String {
    let cut = match std::str::from_utf8(buf) {
        Ok(_) => buf.len(),
        Err(e) if e.error_len().is_none() && !last => e.valid_up_to(),
        Err(_) => buf.len(),
    };
    let rest = buf.split_off(cut);
    let text = String::from_utf8_lossy(buf).into_owned();
    *buf = rest;
    text
}

/// Folder name for a server's downloads: letters, digits, `-`, `_`, `.`.
pub fn safe_folder_name(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    s = s.trim_matches(|c| c == '.' || c == '_').to_owned();
    if s.is_empty() {
        s = "server".into();
    }
    s.chars().take(80).collect()
}

fn new_item(c: &Connection) -> BulkItem {
    BulkItem {
        connection_id: c.id.clone(),
        label: label_of(c),
        state: BulkItemState::Pending,
        exit_code: None,
        exit_signal: None,
        stdout: String::new(),
        stderr: String::new(),
        stdout_truncated: false,
        stderr_truncated: false,
        timed_out: false,
        error: None,
        started_at: None,
        finished_at: None,
        transfer_ids: vec![],
        destination: None,
    }
}

fn holder(run: &str, index: usize) -> String {
    format!("bulk:{run}:{index}")
}

struct Target {
    connection: Connection,
    sensitive: bool,
}

impl AppState {
    /// Loads and checks the selected servers (exact list, no duplicates).
    async fn bulk_targets(&self, ids: &[String]) -> AppResult<Vec<Target>> {
        let h = self.require_unlocked().await?;
        if ids.is_empty() {
            return Err(AppError::invalid("connectionIds", "empty"));
        }
        if ids.len() > MAX_TARGETS {
            return Err(AppError::invalid("connectionIds", "too_many"));
        }
        let mut seen = HashSet::new();
        let mut out = vec![];
        for id in ids {
            if !seen.insert(id.clone()) {
                return Err(AppError::invalid("connectionIds", "duplicate"));
            }
            let lookup = id.clone();
            let c = h
                .store
                .call(move |db| repo::connections::get(db, &lookup))
                .await?
                .ok_or_else(|| AppError::new(ErrorCode::ConnectionNotFound))?
                .connection;
            let sensitive = match c.group_id.clone() {
                Some(gid) => h
                    .store
                    .call(move |db| repo::groups::get(db, &gid))
                    .await?
                    .is_some_and(|g| g.is_sensitive),
                None => false,
            };
            out.push(Target {
                connection: c,
                sensitive,
            });
        }
        Ok(out)
    }

    /// The typed server count, when the run is risky.
    fn check_confirmation(risky: bool, targets: usize, typed: Option<u32>) -> AppResult<()> {
        if risky && typed != u32::try_from(targets).ok() {
            return Err(AppError::invalid("confirmCount", "mismatch"));
        }
        Ok(())
    }

    fn emit_run(&self, id: &str) {
        if let Some(run) = self.bulk.snapshot(id) {
            self.emit(BULK_EVENT, &run);
        }
    }

    pub async fn bulk_command_check(&self, command: String) -> AppResult<BulkCommandCheck> {
        self.require_unlocked().await?;
        Ok(check_command(&command))
    }

    // ----- commands ---------------------------------------------------------

    pub async fn bulk_command_start(
        self: &Arc<Self>,
        input: BulkCommandInput,
    ) -> AppResult<BulkRun> {
        let command = input.command.trim_end().to_owned();
        if command.trim().is_empty() {
            return Err(AppError::invalid("command", "empty"));
        }
        if command.chars().count() > MAX_COMMAND_CHARS || command.contains('\0') {
            return Err(AppError::invalid("command", "too_long"));
        }
        if !(1..=MAX_CONCURRENCY).contains(&input.concurrency) {
            return Err(AppError::invalid("concurrency", "out_of_range"));
        }
        if !(1..=MAX_TIMEOUT_SECS).contains(&input.timeout_secs) {
            return Err(AppError::invalid("timeoutSecs", "out_of_range"));
        }
        let targets = self.bulk_targets(&input.connection_ids).await?;
        let check = check_command(&command);
        let risky = check.destructive
            || check.privileged
            || targets
                .iter()
                .any(|t| t.sensitive || t.connection.username == "root");
        Self::check_confirmation(risky, targets.len(), input.confirm_count)?;

        let id = ids::new_id();
        let run = BulkRun {
            id: id.clone(),
            kind: BulkKind::Command,
            command: Some(command.clone()),
            sources: vec![],
            protocol: None,
            conflict_policy: None,
            concurrency: input.concurrency,
            timeout_secs: input.timeout_secs,
            created_at: time::now_ms(),
            finished_at: None,
            cancelled: false,
            retry_of: input.retry_of.clone(),
            items: targets.iter().map(|t| new_item(&t.connection)).collect(),
        };
        let cancel = CancellationToken::new();
        self.bulk.runs.lock().expect("bulk").insert(
            id.clone(),
            RunEntry {
                run: run.clone(),
                cancel: cancel.clone(),
                pending: HashMap::new(),
            },
        );
        self.bulk.prune();
        self.emit(BULK_EVENT, &run);
        self.record(
            ActivityEvent::new(
                ActivityCategory::BulkOperation,
                "bulk_command_started",
                Severity::Info,
                Outcome::Success,
            )
            .detail("servers", targets.len())
            .detail("concurrency", input.concurrency)
            .detail("destructive", check.destructive)
            .detail("privileged", check.privileged)
            .detail("retry", input.retry_of.is_some()),
        )
        .await;
        // The command text: encrypted history only (if enabled), and never
        // when it looks like it carries a secret or starts with a space
        // (the shell convention for «do not record», as in terminals).
        if !check.secret && !command.starts_with(' ') {
            for t in &targets {
                self.record_command(
                    t.connection.id.clone(),
                    label_of(&t.connection),
                    format!("bulk:{id}"),
                    command.clone(),
                )
                .await;
            }
        }

        let state = self.clone();
        let connections: Vec<Connection> = targets.into_iter().map(|t| t.connection).collect();
        tokio::spawn(async move {
            state
                .run_commands(&id, connections, command, input, cancel)
                .await;
        });
        Ok(run)
    }

    async fn run_commands(
        self: &Arc<Self>,
        id: &str,
        connections: Vec<Connection>,
        command: String,
        input: BulkCommandInput,
        cancel: CancellationToken,
    ) {
        let started = time::now_ms();
        let gate = Arc::new(Semaphore::new(input.concurrency as usize));
        let timeout = Duration::from_secs(u64::from(input.timeout_secs));
        let flusher = {
            let state = self.clone();
            let id = id.to_owned();
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(FLUSH_EVERY).await;
                    state.flush_output(&id, false);
                }
            })
        };
        let mut tasks = vec![];
        for (index, c) in connections.into_iter().enumerate() {
            let state = self.clone();
            let gate = gate.clone();
            let cancel = cancel.clone();
            let command = command.clone();
            let id = id.to_owned();
            tasks.push(tokio::spawn(async move {
                let permit = tokio::select! {
                    p = gate.acquire_owned() => p.ok(),
                    () = cancel.cancelled() => None,
                };
                if permit.is_none() {
                    state.finish_item(&id, index, BulkItemState::Cancelled, None);
                    return;
                }
                state
                    .run_one_command(&id, index, &c, &command, timeout, &cancel)
                    .await;
            }));
        }
        for t in tasks {
            let _ = t.await;
        }
        flusher.abort();
        self.flush_output(id, true);
        let run = self.bulk.with(id, |e| {
            e.run.finished_at = Some(time::now_ms());
            e.run.cancelled = e.cancel.is_cancelled();
            e.run.clone()
        });
        let Some(run) = run else { return };
        self.emit(BULK_EVENT, &run);
        let count = |s: BulkItemState| run.items.iter().filter(|i| i.state == s).count();
        let (completed, failed, cancelled) = (
            count(BulkItemState::Completed),
            count(BulkItemState::Failed),
            count(BulkItemState::Cancelled),
        );
        let (sev, outcome) = if failed > 0 {
            (Severity::Warning, Outcome::Failure)
        } else if cancelled > 0 {
            (Severity::Info, Outcome::Cancelled)
        } else {
            (Severity::Info, Outcome::Success)
        };
        let mut ev = ActivityEvent::new(
            ActivityCategory::BulkOperation,
            "bulk_command_finished",
            sev,
            outcome,
        )
        .detail("servers", run.items.len())
        .detail("completed", completed)
        .detail("failed", failed)
        .detail("cancelled", cancelled);
        ev.duration_ms = Some(time::now_ms() - started);
        self.record(ev).await;
        self.bulk.prune();
    }

    fn set_item(&self, id: &str, index: usize, f: impl FnOnce(&mut BulkItem)) {
        let changed = self
            .bulk
            .with(id, |e| e.run.items.get_mut(index).map(f).is_some())
            .unwrap_or(false);
        if changed {
            self.emit_run(id);
        }
    }

    fn finish_item(&self, id: &str, index: usize, state: BulkItemState, error: Option<AppError>) {
        self.set_item(id, index, |i| {
            i.state = state;
            i.error = error;
            i.finished_at = Some(time::now_ms());
        });
    }

    /// Sends buffered output to the UI and appends it to the items.
    fn flush_output(&self, id: &str, last: bool) {
        let chunks: Vec<BulkOutputEvent> = self
            .bulk
            .with(id, |e| {
                let mut out = vec![];
                for (index, (o, er)) in &mut e.pending {
                    let Some(item) = e.run.items.get_mut(*index) else {
                        continue;
                    };
                    for (buf, stream) in [(o, "stdout"), (er, "stderr")] {
                        if buf.is_empty() {
                            continue;
                        }
                        let text = drain_utf8(buf, last);
                        if text.is_empty() {
                            continue;
                        }
                        let target = if stream == "stdout" {
                            &mut item.stdout
                        } else {
                            &mut item.stderr
                        };
                        let offset =
                            u32::try_from(target.encode_utf16().count()).unwrap_or(u32::MAX);
                        target.push_str(&text);
                        out.push(BulkOutputEvent {
                            run_id: e.run.id.clone(),
                            connection_id: item.connection_id.clone(),
                            stream: stream.into(),
                            offset,
                            data: text,
                        });
                    }
                }
                e.pending
                    .retain(|_, (o, er)| !o.is_empty() || !er.is_empty());
                out
            })
            .unwrap_or_default();
        for c in chunks {
            self.emit(BULK_OUTPUT_EVENT, &c);
        }
    }

    async fn run_one_command(
        self: &Arc<Self>,
        id: &str,
        index: usize,
        c: &Connection,
        command: &str,
        timeout: Duration,
        cancel: &CancellationToken,
    ) {
        self.set_item(id, index, |i| {
            i.state = BulkItemState::Connecting;
            i.started_at = Some(time::now_ms());
        });
        let who = holder(id, index);
        let session = self.session_for(&c.id, &who, cancel).await;
        let (sid, ssh) = match session {
            Ok(s) => s,
            Err(e) => {
                let state = if cancel.is_cancelled() {
                    BulkItemState::Cancelled
                } else {
                    BulkItemState::Failed
                };
                let err = (state == BulkItemState::Failed).then_some(e);
                self.finish_item(id, index, state, err);
                return;
            }
        };
        self.set_item(id, index, |i| i.state = BulkItemState::Running);
        let runs = &self.bulk;
        let mut sink = |stream: OutputStream, data: &[u8]| {
            runs.with(id, |e| {
                let p = e.pending.entry(index).or_default();
                match stream {
                    OutputStream::Stdout => p.0.extend_from_slice(data),
                    OutputStream::Stderr => p.1.extend_from_slice(data),
                }
            });
        };
        let result = ssh
            .exec_capture(command, timeout, cancel, MAX_OUTPUT, &mut sink)
            .await;
        self.session_release(&sid, &who).await;
        self.flush_output(id, true);
        let (state, error) = match &result {
            Ok(cap) if cap.cancelled => (BulkItemState::Cancelled, None),
            Ok(cap) if cap.timed_out => (
                BulkItemState::Failed,
                Some(AppError::new(ErrorCode::SshTimeout)),
            ),
            Ok(cap) if cap.exit_status == Some(0) => (BulkItemState::Completed, None),
            Ok(cap) if cap.exit_status.is_some() || cap.exit_signal.is_some() => {
                (BulkItemState::Failed, None)
            }
            // No exit status: the connection or the channel went away.
            Ok(_) => (
                BulkItemState::Failed,
                Some(AppError::new(ErrorCode::SshConnectionLost)),
            ),
            Err(e) => {
                let err: AppError = sshm_ssh_error(e);
                (BulkItemState::Failed, Some(err))
            }
        };
        self.set_item(id, index, |i| {
            if let Ok(cap) = &result {
                i.exit_code = cap.exit_status;
                i.exit_signal = cap.exit_signal.clone();
                i.stdout_truncated = cap.stdout_truncated;
                i.stderr_truncated = cap.stderr_truncated;
                i.timed_out = cap.timed_out;
            }
        });
        let exit = result.as_ref().ok().and_then(|c| c.exit_status);
        self.finish_item(id, index, state, error);
        let mut ev = self.event_for(
            c,
            ActivityCategory::BulkOperation,
            "bulk_command_server",
            if state == BulkItemState::Failed {
                Severity::Warning
            } else {
                Severity::Info
            },
            match state {
                BulkItemState::Completed => Outcome::Success,
                BulkItemState::Cancelled => Outcome::Cancelled,
                _ => Outcome::Failure,
            },
        );
        ev.session_id = Some(sid);
        if let Some(code) = exit {
            ev = ev.detail("exitCode", code);
        }
        self.record(ev.detail("run", id)).await;
    }

    pub async fn bulk_cancel(&self, id: &str) -> AppResult<()> {
        self.require_unlocked().await?;
        let found = self.bulk.with(id, |e| {
            e.cancel.cancel();
            (
                e.run.kind,
                e.run
                    .items
                    .iter()
                    .flat_map(|i| i.transfer_ids.clone())
                    .collect::<Vec<_>>(),
            )
        });
        let Some((kind, transfers)) = found else {
            return Err(AppError::new(ErrorCode::BulkNotFound));
        };
        if kind != BulkKind::Command {
            for t in transfers {
                let _ = self.transfer_cancel(&t).await;
            }
            self.bulk.with(id, |e| {
                e.run.cancelled = true;
                for i in &mut e.run.items {
                    if !i.state.is_finished() && i.transfer_ids.is_empty() {
                        i.state = BulkItemState::Cancelled;
                    }
                }
            });
            self.emit_run(id);
        }
        Ok(())
    }

    pub async fn bulk_runs_list(&self) -> AppResult<Vec<BulkRun>> {
        self.require_unlocked().await?;
        let mut runs: Vec<BulkRun> = self
            .bulk
            .runs
            .lock()
            .expect("bulk")
            .values()
            .map(|e| e.run.clone())
            .collect();
        runs.sort_by_key(|r| std::cmp::Reverse(r.created_at));
        Ok(runs)
    }

    /// Forgets a finished run (its transfers stay in the queue).
    pub async fn bulk_run_dismiss(&self, id: &str) -> AppResult<()> {
        self.require_unlocked().await?;
        let mut map = self.bulk.runs.lock().expect("bulk");
        match map.get(id) {
            None => Err(AppError::new(ErrorCode::BulkNotFound)),
            Some(e) if e.run.kind == BulkKind::Command && e.run.finished_at.is_none() => {
                Err(AppError::invalid("id", "running"))
            }
            Some(_) => {
                map.remove(id);
                Ok(())
            }
        }
    }

    // ----- transfers --------------------------------------------------------

    fn transfer_run(
        &self,
        kind: BulkKind,
        targets: &[Target],
        sources: Vec<String>,
        protocol: TransferProtocol,
        policy: ConflictPolicy,
    ) -> BulkRun {
        BulkRun {
            id: ids::new_id(),
            kind,
            command: None,
            sources,
            protocol: Some(protocol),
            conflict_policy: Some(policy),
            concurrency: 0,
            timeout_secs: 0,
            created_at: time::now_ms(),
            finished_at: None,
            cancelled: false,
            retry_of: None,
            items: targets.iter().map(|t| new_item(&t.connection)).collect(),
        }
    }

    fn insert_run(&self, run: &BulkRun) {
        self.bulk.runs.lock().expect("bulk").insert(
            run.id.clone(),
            RunEntry {
                run: run.clone(),
                cancel: CancellationToken::new(),
                pending: HashMap::new(),
            },
        );
        self.bulk.prune();
        self.emit(BULK_EVENT, run);
    }

    /// Sources grouped by their folder (a transfer takes one folder).
    fn by_parent(sources: &[String]) -> AppResult<Vec<Vec<String>>> {
        let mut groups: Vec<(String, Vec<String>)> = vec![];
        for s in sources {
            let p = normalize_absolute(s).map_err(|_| AppError::invalid("sources", "invalid"))?;
            if p == "/" {
                return Err(AppError::invalid("sources", "invalid"));
            }
            let dir = parent(&p);
            match groups.iter_mut().find(|(d, _)| *d == dir) {
                Some((_, v)) => {
                    if !v.contains(&p) {
                        v.push(p);
                    }
                }
                None => groups.push((dir, vec![p])),
            }
        }
        Ok(groups.into_iter().map(|(_, v)| v).collect())
    }

    fn transfer_risky(targets: &[Target]) -> bool {
        targets
            .iter()
            .any(|t| t.sensitive || t.connection.username == "root")
    }

    #[allow(clippy::too_many_arguments)]
    async fn queue_item(
        self: &Arc<Self>,
        run_id: &str,
        index: usize,
        connection_id: &str,
        direction: Direction,
        groups: &[Vec<String>],
        destination: &str,
        protocol: TransferProtocol,
        policy: ConflictPolicy,
    ) {
        let mut error = None;
        for sources in groups {
            let opts = EnqueueOptions {
                protocol: Some(protocol),
                conflict_policy: policy,
                bulk_id: Some(run_id.to_owned()),
                create_destination: direction == Direction::Upload,
            };
            match self
                .enqueue_bulk(
                    connection_id,
                    direction,
                    sources.clone(),
                    destination.to_owned(),
                    opts,
                )
                .await
            {
                Ok(t) => self.set_item(run_id, index, |i| {
                    i.transfer_ids.push(t.id);
                    i.state = BulkItemState::Running;
                }),
                Err(e) => {
                    error = Some(e);
                    break;
                }
            }
        }
        if let Some(e) = error {
            self.finish_item(run_id, index, BulkItemState::Failed, Some(e));
        }
    }

    pub async fn bulk_upload_start(self: &Arc<Self>, input: BulkUploadInput) -> AppResult<BulkRun> {
        let targets = self.bulk_targets(&input.connection_ids).await?;
        if input.sources.is_empty() || input.sources.len() > 10_000 {
            return Err(AppError::invalid("sources", "empty"));
        }
        let groups = Self::by_parent(&input.sources)?;
        for s in groups.iter().flatten() {
            if std::fs::symlink_metadata(s).is_err() {
                return Err(AppError::new(ErrorCode::FsNotFound));
            }
        }
        let overrides = input.overrides.clone().unwrap_or_default();
        let mut destinations = vec![];
        for t in &targets {
            let d = overrides
                .get(&t.connection.id)
                .filter(|d| !d.trim().is_empty())
                .unwrap_or(&input.destination);
            let d =
                normalize_absolute(d).map_err(|_| AppError::invalid("destination", "invalid"))?;
            destinations.push(d);
        }
        Self::check_confirmation(
            Self::transfer_risky(&targets),
            targets.len(),
            input.confirm_count,
        )?;
        let mut run = self.transfer_run(
            BulkKind::Upload,
            &targets,
            groups.iter().flatten().cloned().collect(),
            input.protocol,
            input.conflict_policy,
        );
        for (i, d) in run.items.iter_mut().zip(&destinations) {
            i.destination = Some(d.clone());
        }
        self.insert_run(&run);
        self.record_transfer_run(&run, "bulk_upload_started").await;
        for (index, t) in targets.iter().enumerate() {
            self.queue_item(
                &run.id,
                index,
                &t.connection.id,
                Direction::Upload,
                &groups,
                &destinations[index],
                input.protocol,
                input.conflict_policy,
            )
            .await;
        }
        Ok(self.bulk.snapshot(&run.id).unwrap_or(run))
    }

    pub async fn bulk_download_start(
        self: &Arc<Self>,
        input: BulkDownloadInput,
    ) -> AppResult<BulkRun> {
        let targets = self.bulk_targets(&input.connection_ids).await?;
        if input.sources.is_empty() || input.sources.len() > 10_000 {
            return Err(AppError::invalid("sources", "empty"));
        }
        let groups = Self::by_parent(&input.sources)?;
        let base = normalize_absolute(&input.local_base)
            .map_err(|_| AppError::invalid("localBase", "invalid"))?;
        if !std::path::Path::new(&base).is_dir() {
            return Err(AppError::invalid("localBase", "not_found"));
        }
        Self::check_confirmation(
            Self::transfer_risky(&targets),
            targets.len(),
            input.confirm_count,
        )?;
        // One folder per server, never shared: «web», «web-2»…
        let mut used = HashSet::new();
        let mut folders = vec![];
        for t in &targets {
            let name = safe_folder_name(&t.connection.name);
            let mut candidate = name.clone();
            let mut n = 2;
            while !used.insert(candidate.to_lowercase()) {
                candidate = format!("{name}-{n}");
                n += 1;
            }
            folders.push(format!("{base}/{candidate}").replace("//", "/"));
        }
        let mut run = self.transfer_run(
            BulkKind::Download,
            &targets,
            groups.iter().flatten().cloned().collect(),
            input.protocol,
            input.conflict_policy,
        );
        for (i, d) in run.items.iter_mut().zip(&folders) {
            i.destination = Some(d.clone());
        }
        self.insert_run(&run);
        self.record_transfer_run(&run, "bulk_download_started")
            .await;
        for (index, t) in targets.iter().enumerate() {
            if let Err(e) = std::fs::create_dir_all(&folders[index]) {
                self.finish_item(
                    &run.id,
                    index,
                    BulkItemState::Failed,
                    Some(AppError::internal("bulk download folder", e)),
                );
                continue;
            }
            self.queue_item(
                &run.id,
                index,
                &t.connection.id,
                Direction::Download,
                &groups,
                &folders[index],
                input.protocol,
                input.conflict_policy,
            )
            .await;
        }
        Ok(self.bulk.snapshot(&run.id).unwrap_or(run))
    }

    async fn record_transfer_run(&self, run: &BulkRun, action: &str) {
        self.record(
            ActivityEvent::new(
                ActivityCategory::BulkOperation,
                action,
                Severity::Info,
                Outcome::Success,
            )
            .detail("servers", run.items.len())
            .detail("items", run.sources.len())
            .detail(
                "protocol",
                serde_json::to_value(run.protocol).unwrap_or_default(),
            )
            .detail(
                "conflictPolicy",
                serde_json::to_value(run.conflict_policy).unwrap_or_default(),
            ),
        )
        .await;
    }

    /// Retries what failed in a transfer run: failed transfers are retried
    /// (failed items only); servers whose transfer could not even be
    /// queued are queued again. Command runs are repeated with
    /// `bulk_command_start` (a new confirmation).
    pub async fn bulk_retry_transfers(self: &Arc<Self>, id: &str) -> AppResult<BulkRun> {
        self.require_unlocked().await?;
        let run = self
            .bulk
            .snapshot(id)
            .ok_or_else(|| AppError::new(ErrorCode::BulkNotFound))?;
        if run.kind == BulkKind::Command {
            return Err(AppError::invalid("id", "command_run"));
        }
        let transfers: HashMap<String, TransferState> = self
            .transfers
            .list()
            .into_iter()
            .map(|t| (t.id, t.state))
            .collect();
        let direction = if run.kind == BulkKind::Upload {
            Direction::Upload
        } else {
            Direction::Download
        };
        let groups = Self::by_parent(&run.sources)?;
        let protocol = run.protocol.unwrap_or_default();
        let policy = run.conflict_policy.unwrap_or_default();
        self.bulk.with(id, |e| e.run.cancelled = false);
        for (index, item) in run.items.iter().enumerate() {
            if item.transfer_ids.is_empty() {
                if item.state == BulkItemState::Failed || item.state == BulkItemState::Cancelled {
                    self.set_item(id, index, |i| {
                        i.state = BulkItemState::Pending;
                        i.error = None;
                        i.finished_at = None;
                    });
                    let dest = item.destination.clone().unwrap_or_default();
                    if direction == Direction::Download
                        && let Err(e) = std::fs::create_dir_all(&dest)
                    {
                        self.finish_item(
                            id,
                            index,
                            BulkItemState::Failed,
                            Some(AppError::internal("bulk download folder", e)),
                        );
                        continue;
                    }
                    self.queue_item(
                        id,
                        index,
                        &item.connection_id,
                        direction,
                        &groups,
                        &dest,
                        protocol,
                        policy,
                    )
                    .await;
                }
                continue;
            }
            for (slot, tid) in item.transfer_ids.iter().enumerate() {
                let retry = matches!(
                    transfers.get(tid),
                    Some(
                        TransferState::Failed
                            | TransferState::Partial
                            | TransferState::Cancelled
                            | TransferState::Interrupted
                    )
                );
                if !retry {
                    continue;
                }
                match self.transfer_retry(tid).await {
                    Ok(t) => self.set_item(id, index, |i| {
                        i.transfer_ids[slot] = t.id;
                        i.state = BulkItemState::Running;
                        i.error = None;
                    }),
                    Err(e) => self.finish_item(id, index, BulkItemState::Failed, Some(e)),
                }
            }
        }
        self.bulk
            .snapshot(id)
            .ok_or_else(|| AppError::new(ErrorCode::BulkNotFound))
    }
}

fn sshm_ssh_error(e: &sshm_ssh::client::SshError) -> AppError {
    // `From` takes the error by value; SshError is not Clone.
    match e {
        sshm_ssh::client::SshError::Timeout => AppError::new(ErrorCode::SshTimeout),
        sshm_ssh::client::SshError::Protocol(_) => AppError::new(ErrorCode::SshProtocol),
        _ => AppError::new(ErrorCode::SshConnectionLost),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Case {
        command: String,
        destructive: bool,
        privileged: bool,
        secret: bool,
    }

    #[test]
    fn shared_rule_cases_match() {
        #[derive(serde::Deserialize)]
        struct File {
            cases: Vec<Case>,
        }
        let f: File =
            serde_json::from_str(include_str!("../../../src/shared/bulk/command-rules.json"))
                .unwrap();
        assert!(f.cases.len() >= 10);
        for c in f.cases {
            let got = check_command(&c.command);
            assert_eq!(
                (got.destructive, got.privileged, got.secret),
                (c.destructive, c.privileged, c.secret),
                "{}",
                c.command
            );
        }
    }

    #[test]
    fn utf8_split_across_chunks_is_kept() {
        let mut buf = "año ".as_bytes().to_vec();
        buf.extend_from_slice(&"ñ".as_bytes()[..1]);
        assert_eq!(drain_utf8(&mut buf, false), "año ");
        assert_eq!(buf.len(), 1);
        buf.extend_from_slice(&"ñ".as_bytes()[1..]);
        assert_eq!(drain_utf8(&mut buf, false), "ñ");
        assert!(buf.is_empty());
        // The last flush never keeps bytes back.
        let mut bad = vec![0xC3];
        assert_eq!(drain_utf8(&mut bad, true), "\u{FFFD}");
        assert!(bad.is_empty());
    }

    #[test]
    fn download_folder_names_are_safe() {
        assert_eq!(safe_folder_name("web 01"), "web_01");
        assert_eq!(safe_folder_name("../etc"), "etc");
        assert_eq!(safe_folder_name("a/b\\c"), "a_b_c");
        assert_eq!(safe_folder_name("..."), "server");
        assert_eq!(safe_folder_name("Producción"), "Producción");
    }

    #[test]
    fn sources_are_grouped_by_folder() {
        let g = AppState::by_parent(&["/a/x".into(), "/b/y".into(), "/a/z".into(), "/a/x".into()])
            .unwrap();
        assert_eq!(
            g,
            vec![
                vec!["/a/x".to_owned(), "/a/z".into()],
                vec!["/b/y".to_owned()]
            ]
        );
        assert!(AppState::by_parent(&["/".into()]).is_err());
        assert!(AppState::by_parent(&["relative".into()]).is_err());
    }

    #[test]
    fn risky_runs_need_the_typed_count() {
        assert!(AppState::check_confirmation(false, 3, None).is_ok());
        assert!(AppState::check_confirmation(true, 3, None).is_err());
        assert!(AppState::check_confirmation(true, 3, Some(2)).is_err());
        assert!(AppState::check_confirmation(true, 3, Some(3)).is_ok());
    }
}
