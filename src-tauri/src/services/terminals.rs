//! Terminals: remote PTY shells streamed to xterm.js (ARCHITECTURE §6.2,
//! ADR-05, ADR-30).
//!
//! Each terminal runs two tasks:
//! - the **output task** reads the shell, keeps the latest output in a ring
//!   buffer (used to restore the screen after unlocking) and streams it to
//!   the attached frontend channel with credit-based flow control;
//! - the **input task** writes keystrokes and resizes, so a server that stops
//!   reading input can never block output (and the other way round).
//!
//! Flow control: at most [`WINDOW`] bytes are in flight to the WebView; the
//! frontend acknowledges what xterm.js has processed. When the frontend falls
//! more than [`RING_CAPACITY`] behind, reading from the server pauses. russh
//! acknowledges the SSH window on receipt, so a long pause also stalls the
//! other channels of the same connection: the ring is large enough that this
//! only happens with an attached terminal that is genuinely too slow.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use sshm_core::activity::{ActivityCategory, ActivityEvent, Outcome, Severity};
use sshm_core::{AppError, AppResult, ErrorCode, ids, time};
use sshm_ssh::client::{SshError, SshSession};
use sshm_ssh::shell::{ShellEvent, ShellReader, ShellSpec, ShellWriter, clamp_size};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use crate::model::{TERMINAL_EVENT, TerminalAttach, TerminalInfo, TerminalState};
use crate::services::command_line::LineTracker;
use crate::state::AppState;

/// Output kept per terminal for replay (restoring after unlock).
pub const RING_CAPACITY: usize = 2 * 1024 * 1024;
/// Bytes sent to the WebView and not yet acknowledged.
pub const WINDOW: u64 = 512 * 1024;
/// Largest message sent to the WebView.
pub const BATCH_MAX: usize = 64 * 1024;
/// Under load, output is grouped for at most this long.
pub const BATCH_DELAY: Duration = Duration::from_millis(16);
/// Input waiting for the server; beyond this, input is refused.
pub const INPUT_LIMIT: usize = 1024 * 1024;
/// Largest single input message (a paste).
pub const INPUT_MAX_MESSAGE: usize = 256 * 1024;

/// Receives output bytes (a Tauri channel in the app, a recorder in tests).
/// Returns false if the receiver is gone.
pub trait OutputSink: Send + Sync + 'static {
    fn send(&self, data: Vec<u8>) -> bool;
}

// ----- ring buffer ---------------------------------------------------------

/// Output with absolute stream positions: `start..end` is what is kept.
#[derive(Default)]
struct Ring {
    buf: VecDeque<u8>,
    start: u64,
}

impl Ring {
    fn end(&self) -> u64 {
        self.start + self.buf.len() as u64
    }

    fn push(&mut self, data: &[u8]) {
        self.buf.extend(data);
    }

    /// Drops the oldest output beyond `cap`, never past `keep_from`, and then
    /// up to the next line start so a replay does not begin mid-line.
    fn trim(&mut self, cap: usize, keep_from: Option<u64>) {
        if self.buf.len() <= cap {
            return;
        }
        let limit = keep_from.map_or(u64::MAX, |k| k.max(self.start));
        let mut drop = (self.buf.len() - cap) as u64;
        drop = drop.min(limit - self.start);
        if drop == 0 {
            return;
        }
        // Extend to just after the next newline (bounded search).
        let from = drop as usize;
        if let Some(pos) = self.buf.range(from..).take(4096).position(|&b| b == b'\n') {
            drop = (from + pos + 1) as u64;
            drop = drop.min(limit - self.start);
        }
        self.buf.drain(..drop as usize);
        self.start += drop;
    }

    fn slice(&self, from: u64, max: usize) -> Vec<u8> {
        let offset = from.saturating_sub(self.start) as usize;
        self.buf.range(offset..).take(max).copied().collect()
    }
}

// ----- per-terminal tasks --------------------------------------------------

struct Attachment {
    sink: Arc<dyn OutputSink>,
    generation: u32,
    sent: u64,
    acked: u64,
}

enum Cmd {
    Attach {
        sink: Arc<dyn OutputSink>,
        reply: oneshot::Sender<TerminalAttach>,
    },
    Detach,
    Ack {
        generation: u32,
        bytes: u64,
    },
    Close,
}

enum WriteOp {
    Data(Bytes),
    Resize(u32, u32),
    Close,
}

struct OutputTask {
    state: Arc<AppState>,
    info: Arc<Mutex<TerminalInfo>>,
    ring: Ring,
    att: Option<Attachment>,
    next_generation: u32,
    deadline: Option<Instant>,
    /// Kept while the shell is alive; dropped when it ends so the session
    /// can be freed.
    ssh: Option<Arc<SshSession>>,
    /// Command history (only fed while recording is on).
    tracker: Arc<Mutex<LineTracker>>,
}

impl OutputTask {
    fn in_flight(&self) -> u64 {
        self.att.as_ref().map_or(0, |a| a.sent - a.acked)
    }

    /// Sends as much buffered output as the window allows.
    fn pump(&mut self) {
        self.deadline = None;
        let end = self.ring.end();
        let Some(a) = self.att.as_mut() else { return };
        while a.sent < end && a.sent - a.acked < WINDOW {
            let room = (WINDOW - (a.sent - a.acked)) as usize;
            let chunk = self.ring.slice(a.sent, BATCH_MAX.min(room));
            if chunk.is_empty() {
                break;
            }
            let n = chunk.len() as u64;
            if !a.sink.send(chunk) {
                self.att = None; // the WebView went away
                return;
            }
            a.sent += n;
        }
    }

    fn on_data(&mut self, data: &[u8]) {
        if self.state.commands_enabled() {
            let lines = self
                .tracker
                .lock()
                .expect("line tracker")
                .on_output(data, std::time::Instant::now());
            if !lines.is_empty() {
                let info = self.info.lock().expect("terminal info").clone();
                let st = self.state.clone();
                tokio::spawn(async move {
                    for line in lines {
                        st.record_command(
                            info.connection_id.clone(),
                            info.label.clone(),
                            info.session_id.clone(),
                            line,
                        )
                        .await;
                    }
                });
            }
        }
        self.ring.push(data);
        let keep = self.att.as_ref().map(|a| a.sent);
        self.ring.trim(RING_CAPACITY, keep);
        let Some(a) = &self.att else { return };
        let pending = (self.ring.end() - a.sent) as usize;
        if self.in_flight() == 0 || pending >= BATCH_MAX {
            // Idle (typing: lowest latency) or a full batch is ready.
            self.pump();
        } else if self.deadline.is_none() {
            self.deadline = Some(Instant::now() + BATCH_DELAY);
        }
    }

    fn attach(&mut self, sink: Arc<dyn OutputSink>) -> TerminalAttach {
        self.next_generation = self.next_generation.wrapping_add(1);
        let start = self.ring.start;
        self.att = Some(Attachment {
            sink,
            generation: self.next_generation,
            sent: start,
            acked: start,
        });
        let reply = TerminalAttach {
            generation: self.next_generation,
            replay_bytes: self.ring.end() - start,
            truncated: start > 0,
        };
        self.pump();
        reply
    }

    fn ack(&mut self, generation: u32, bytes: u64) {
        if let Some(a) = self.att.as_mut().filter(|a| a.generation == generation) {
            a.acked = (a.acked + bytes).min(a.sent);
            self.pump();
        }
    }

    /// Reading pauses when an attached frontend is a full ring behind.
    fn can_read(&self) -> bool {
        self.att
            .as_ref()
            .is_none_or(|a| self.ring.end() - a.acked < RING_CAPACITY as u64)
    }

    fn set_info(&self, f: impl FnOnce(&mut TerminalInfo)) {
        let info = {
            let mut i = self.info.lock().expect("terminal info");
            f(&mut i);
            i.clone()
        };
        self.state.emit(TERMINAL_EVENT, &info);
    }

    async fn run(mut self, mut reader: ShellReader, mut cmds: mpsc::UnboundedReceiver<Cmd>) {
        let mut reader = Some(&mut reader);
        loop {
            let reading = reader.is_some() && self.can_read();
            let deadline = self.deadline;
            tokio::select! {
                biased;
                cmd = cmds.recv() => match cmd {
                    None | Some(Cmd::Close) => break,
                    Some(Cmd::Attach { sink, reply }) => {
                        let _ = reply.send(self.attach(sink));
                    }
                    Some(Cmd::Detach) => self.att = None,
                    Some(Cmd::Ack { generation, bytes }) => self.ack(generation, bytes),
                },
                ev = async { reader.as_mut().expect("reading").next().await }, if reading => {
                    match ev {
                        ShellEvent::Data(d) => self.on_data(&d),
                        ShellEvent::Exit(code) => {
                            self.info.lock().expect("terminal info").exit_code = Some(code);
                        }
                        ShellEvent::ExitSignal(sig) => {
                            self.info.lock().expect("terminal info").exit_signal = Some(sig);
                        }
                        ShellEvent::Closed => {
                            reader = None;
                            self.pump();
                            self.ssh = None;
                            self.ended().await;
                        }
                    }
                }
                _ = sleep_until(deadline), if deadline.is_some() => self.pump(),
            }
        }
    }

    async fn ended(&self) {
        let mut exited = false;
        self.set_info(|i| {
            exited = i.exit_code.is_some() || i.exit_signal.is_some();
            i.state = if exited {
                TerminalState::Exited
            } else {
                TerminalState::Disconnected
            };
        });
        let info = self.info.lock().expect("terminal info").clone();
        let mut ev = ActivityEvent::new(
            ActivityCategory::Connection,
            if exited {
                "terminal_exited"
            } else {
                "terminal_disconnected"
            },
            if exited {
                Severity::Info
            } else {
                Severity::Warning
            },
            if exited {
                Outcome::Success
            } else {
                Outcome::Failure
            },
        );
        ev.connection_id = Some(info.connection_id.clone());
        ev.connection_label = Some(info.label.clone());
        ev.session_id = Some(info.session_id.clone());
        ev.duration_ms = Some(time::now_ms() - info.opened_at);
        if let Some(c) = info.exit_code {
            ev = ev.detail("exit_code", c);
        }
        self.state.record(ev).await;
    }
}

async fn sleep_until(deadline: Option<Instant>) {
    match deadline {
        Some(d) => tokio::time::sleep_until(d).await,
        None => std::future::pending().await,
    }
}

async fn input_task(
    writer: ShellWriter,
    mut ops: mpsc::Receiver<WriteOp>,
    queued: Arc<AtomicUsize>,
) {
    while let Some(op) = ops.recv().await {
        match op {
            WriteOp::Data(d) => {
                let n = d.len();
                let ok = writer.write(d).await.is_ok();
                queued.fetch_sub(n, Ordering::SeqCst);
                if !ok {
                    break;
                }
            }
            WriteOp::Resize(c, r) => {
                let _ = writer.resize(c, r).await;
            }
            WriteOp::Close => {
                writer.close().await;
                break;
            }
        }
    }
    // Drain so the counter does not stay inflated.
    ops.close();
    while let Ok(op) = ops.try_recv() {
        if let WriteOp::Data(d) = op {
            queued.fetch_sub(d.len(), Ordering::SeqCst);
        }
    }
}

// ----- manager -------------------------------------------------------------

struct Entry {
    info: Arc<Mutex<TerminalInfo>>,
    cmds: mpsc::UnboundedSender<Cmd>,
    writes: mpsc::Sender<WriteOp>,
    queued: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
    tracker: Arc<Mutex<LineTracker>>,
}

#[derive(Default)]
pub struct TerminalManager {
    entries: Mutex<HashMap<String, Entry>>,
}

impl TerminalManager {
    pub fn list(&self) -> Vec<TerminalInfo> {
        let mut v: Vec<_> = self
            .entries
            .lock()
            .expect("terminals")
            .values()
            .map(|e| e.info.lock().expect("terminal info").clone())
            .collect();
        v.sort_by_key(|t| t.opened_at);
        v
    }

    fn with<T>(&self, id: &str, f: impl FnOnce(&Entry) -> T) -> AppResult<T> {
        let map = self.entries.lock().expect("terminals");
        map.get(id)
            .map(f)
            .ok_or_else(|| AppError::new(ErrorCode::TerminalNotFound))
    }

    /// Stops streaming to the WebView (lock): output keeps being buffered.
    pub fn detach_all(&self) {
        for e in self.entries.lock().expect("terminals").values() {
            let _ = e.cmds.send(Cmd::Detach);
        }
    }
}

/// Locale variables passed to the server (like `SendEnv LANG LC_*` in
/// Debian's ssh_config); `COLORTERM` advertises truecolor support.
fn shell_env() -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = std::env::vars()
        .filter(|(k, v)| (k == "LANG" || k.starts_with("LC_")) && !v.is_empty())
        .filter(|(_, v)| v.len() < 64 && v.chars().all(|c| c.is_ascii_graphic()))
        .collect();
    env.sort();
    env.push(("COLORTERM".into(), "truecolor".into()));
    env
}

fn open_error(e: SshError) -> AppError {
    match e {
        SshError::Timeout => AppError::new(ErrorCode::SshTimeout),
        _ => AppError::new(ErrorCode::TerminalOpenFailed),
    }
}

impl AppState {
    /// Opens a shell on a connected session.
    pub async fn terminal_open(
        self: &Arc<Self>,
        session_id: &str,
        cols: u32,
        rows: u32,
        adopt_session: bool,
    ) -> AppResult<TerminalInfo> {
        self.require_unlocked().await?;
        let terminal_id = ids::new_id();
        let (session, ssh) = self
            .sessions
            .retain(session_id, &terminal_id, adopt_session)?;
        let (cols, rows) = clamp_size(cols, rows);
        let spec = ShellSpec {
            cols,
            rows,
            env: shell_env(),
        };
        let (reader, writer) = match ssh.open_shell(&spec).await {
            Ok(rw) => rw,
            Err(e) => {
                self.session_release(&session.id, &terminal_id).await;
                return Err(open_error(e));
            }
        };

        let info = TerminalInfo {
            id: terminal_id,
            session_id: session.id.clone(),
            connection_id: session.connection_id.clone(),
            label: session.label.clone(),
            title: None,
            state: TerminalState::Running,
            exit_code: None,
            exit_signal: None,
            opened_at: time::now_ms(),
            cols,
            rows,
        };
        let shared = Arc::new(Mutex::new(info.clone()));
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (write_tx, write_rx) = mpsc::channel(1024);
        let queued = Arc::new(AtomicUsize::new(0));
        let tracker = Arc::new(Mutex::new(LineTracker::default()));
        tokio::spawn(input_task(writer, write_rx, queued.clone()));
        let task = OutputTask {
            state: self.clone(),
            info: shared.clone(),
            ring: Ring::default(),
            att: None,
            next_generation: 0,
            deadline: None,
            ssh: Some(ssh),
            tracker: tracker.clone(),
        };
        let task = tokio::spawn(task.run(reader, cmd_rx));
        self.terminals.entries.lock().expect("terminals").insert(
            info.id.clone(),
            Entry {
                info: shared,
                cmds: cmd_tx,
                writes: write_tx,
                queued,
                task,
                tracker,
            },
        );
        self.emit(TERMINAL_EVENT, &info);
        let mut ev = ActivityEvent::new(
            ActivityCategory::Connection,
            "terminal_opened",
            Severity::Info,
            Outcome::Success,
        );
        ev.connection_id = Some(info.connection_id.clone());
        ev.connection_label = Some(info.label.clone());
        ev.session_id = Some(info.session_id.clone());
        self.record(ev).await;
        tracing::info!(terminal = %info.id, session = %info.session_id, "terminal opened");
        Ok(info)
    }

    /// Starts (or restarts) streaming output to `sink`, replaying the
    /// buffered output first. A previous attachment stops receiving.
    pub async fn terminal_attach(
        &self,
        id: &str,
        sink: Arc<dyn OutputSink>,
    ) -> AppResult<TerminalAttach> {
        self.require_unlocked().await?;
        let (tx, rx) = oneshot::channel();
        self.terminals
            .with(id, |e| e.cmds.send(Cmd::Attach { sink, reply: tx }).is_ok())?;
        rx.await
            .map_err(|_| AppError::new(ErrorCode::TerminalNotFound))
    }

    pub async fn terminal_ack(&self, id: &str, generation: u32, bytes: u64) -> AppResult<()> {
        self.require_unlocked().await?;
        self.terminals.with(id, |e| {
            let _ = e.cmds.send(Cmd::Ack { generation, bytes });
        })
    }

    pub async fn terminal_input(&self, id: &str, data: Vec<u8>) -> AppResult<()> {
        self.require_unlocked().await?;
        if data.len() > INPUT_MAX_MESSAGE {
            return Err(AppError::new(ErrorCode::InvalidInput));
        }
        let (tx, queued, running, tracker) = self.terminals.with(id, |e| {
            (
                e.writes.clone(),
                e.queued.clone(),
                e.info.lock().expect("terminal info").state == TerminalState::Running,
                e.tracker.clone(),
            )
        })?;
        if !running || data.is_empty() {
            return Ok(()); // keystrokes on an ended shell go nowhere
        }
        let n = data.len();
        if queued.fetch_add(n, Ordering::SeqCst) + n > INPUT_LIMIT {
            queued.fetch_sub(n, Ordering::SeqCst);
            return Err(AppError::new(ErrorCode::TerminalInputBusy));
        }
        let mut tracker = tracker.lock().expect("line tracker");
        if self.commands_enabled() {
            tracker.on_input(&data, std::time::Instant::now());
        } else {
            tracker.reset();
        }
        drop(tracker);
        if tx.try_send(WriteOp::Data(data.into())).is_err() {
            queued.fetch_sub(n, Ordering::SeqCst);
            return Err(AppError::new(ErrorCode::TerminalInputBusy));
        }
        self.touch();
        Ok(())
    }

    pub async fn terminal_resize(&self, id: &str, cols: u32, rows: u32) -> AppResult<()> {
        self.require_unlocked().await?;
        let (cols, rows) = clamp_size(cols, rows);
        let tx = self.terminals.with(id, |e| {
            let mut i = e.info.lock().expect("terminal info");
            if i.cols == cols && i.rows == rows {
                return None;
            }
            i.cols = cols;
            i.rows = rows;
            Some(e.writes.clone())
        })?;
        if let Some(tx) = tx {
            // Resizes are tiny; wait for room rather than dropping one.
            let _ = tx.send(WriteOp::Resize(cols, rows)).await;
        }
        Ok(())
    }

    pub async fn terminal_close(&self, id: &str) -> AppResult<()> {
        self.require_unlocked().await?;
        self.close_terminal(id).await
    }

    pub(crate) async fn close_terminal(&self, id: &str) -> AppResult<()> {
        let entry = self
            .terminals
            .entries
            .lock()
            .expect("terminals")
            .remove(id)
            .ok_or_else(|| AppError::new(ErrorCode::TerminalNotFound))?;
        let _ = entry.writes.try_send(WriteOp::Close);
        let _ = entry.cmds.send(Cmd::Close);
        let _ = tokio::time::timeout(Duration::from_secs(2), entry.task).await;
        let info = {
            let mut i = entry.info.lock().expect("terminal info");
            let was = i.state;
            i.state = TerminalState::Closed;
            (i.clone(), was)
        };
        self.emit(TERMINAL_EVENT, &info.0);
        if info.1 == TerminalState::Running {
            let mut ev = ActivityEvent::new(
                ActivityCategory::Connection,
                "terminal_closed",
                Severity::Info,
                Outcome::Success,
            );
            ev.connection_id = Some(info.0.connection_id.clone());
            ev.connection_label = Some(info.0.label.clone());
            ev.session_id = Some(info.0.session_id.clone());
            ev.duration_ms = Some(time::now_ms() - info.0.opened_at);
            self.record(ev).await;
        }
        self.session_release(&info.0.session_id, &info.0.id).await;
        Ok(())
    }

    /// Renames the tab (`None` or empty: back to the server name).
    pub async fn terminal_rename(
        &self,
        id: &str,
        title: Option<String>,
    ) -> AppResult<TerminalInfo> {
        self.require_unlocked().await?;
        let title = title.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
        if let Some(t) = &title
            && (t.chars().count() > 64 || t.chars().any(char::is_control))
        {
            return Err(AppError::new(ErrorCode::InvalidInput));
        }
        let info = self.terminals.with(id, |e| {
            let mut i = e.info.lock().expect("terminal info");
            i.title = title;
            i.clone()
        })?;
        self.emit(TERMINAL_EVENT, &info);
        Ok(info)
    }

    pub async fn terminals_list(&self) -> AppResult<Vec<TerminalInfo>> {
        self.require_unlocked().await?;
        Ok(self.terminals.list())
    }

    pub(crate) async fn close_all_terminals(&self) {
        let ids: Vec<String> = self
            .terminals
            .entries
            .lock()
            .expect("terminals")
            .keys()
            .cloned()
            .collect();
        for id in ids {
            let _ = self.close_terminal(&id).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_trims_to_capacity_at_line_start() {
        let mut r = Ring::default();
        r.push(b"aaaa\nbbbb\ncccc\n");
        r.trim(8, None);
        // 15 bytes, cap 8: drop 7 → extend to after the newline at index 9.
        assert_eq!(r.start, 10);
        assert_eq!(r.slice(r.start, 100), b"cccc\n");
        assert_eq!(r.end(), 15);
    }

    #[test]
    fn ring_never_drops_unsent_output() {
        let mut r = Ring::default();
        r.push(&[b'x'; 100]);
        r.trim(10, Some(20));
        assert_eq!(r.start, 20, "kept from the first unsent byte");
        r.trim(10, Some(95));
        assert_eq!(r.start, 90, "capacity reached first");
    }

    #[test]
    fn ring_slice_is_positional() {
        let mut r = Ring::default();
        r.push(b"0123456789");
        r.trim(5, None);
        assert_eq!(r.start, 5);
        assert_eq!(r.slice(7, 2), b"78");
        assert_eq!(r.slice(0, 3), b"567", "before start reads from start");
    }

    #[test]
    fn env_is_sanitised() {
        for (k, v) in shell_env() {
            assert!(k == "LANG" || k.starts_with("LC_") || k == "COLORTERM");
            assert!(!v.contains(char::is_whitespace));
        }
    }
}
