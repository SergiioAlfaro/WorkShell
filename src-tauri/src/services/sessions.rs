//! SSH sessions: open, watch, close, test (ARCHITECTURE §4.1–4.2).
//!
//! Every session has an id; every operation names it, so an action can never
//! reach another server by accident (RNF-21).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use secrecy::SecretString;
use sshm_core::activity::{ActivityCategory, ActivityEvent, Outcome, Severity};
use sshm_core::model::{AuthMethod, Connection, SessionPurpose, SessionRecord};
use sshm_core::{AppError, AppResult, ErrorCode, ids, time};
use sshm_ssh::client::{self, AuthKind, ConnectSpec, HostKeyOutcome, SshSession};
use sshm_storage::repo;
use sshm_vault::EncryptedSecret;

use crate::model::{ProgressEvent, SESSION_EVENT, SessionInfo, SessionState, TestReport};
use crate::services::prompts::AppInteraction;
use crate::state::{AppState, UnlockedHandle};

const MAX_JUMP_DEPTH: usize = 5;
const WATCH_INTERVAL: Duration = Duration::from_secs(2);

struct Entry {
    info: SessionInfo,
    ssh: Option<Arc<SshSession>>,
    history_id: String,
    /// Terminals, file browsers and transfers using the session.
    holders: HashSet<String>,
    /// Opened for those users (not with «Connect»): closes with the last one.
    auto_close: bool,
    /// Cancels the connection while it is still being established
    /// (port knocking, TCP, host key, authentication).
    cancel: CancellationToken,
}

#[derive(Default)]
pub struct SessionManager {
    entries: Mutex<HashMap<String, Entry>>,
    /// Manual port-knocking tests in progress, by test id.
    knock_tests: Mutex<HashMap<String, CancellationToken>>,
    /// Recent opening failures by session id (time, error).
    failures: Mutex<HashMap<String, (i64, AppError)>>,
    /// Times (ms) of recent authentication failures, per connection.
    auth_failures: Mutex<HashMap<String, Vec<i64>>>,
}

/// SECURITY §4: after this many failures within the window, ask first.
pub(crate) const AUTH_FAILURES_BEFORE_CONFIRM: usize = 3;
pub(crate) const AUTH_FAILURE_WINDOW_MS: i64 = 5 * 60 * 1000;

impl SessionManager {
    /// Recent failures for the connection (older ones are forgotten).
    pub(crate) fn recent_auth_failures(&self, connection_id: &str, now: i64) -> usize {
        let mut m = self.auth_failures.lock().expect("auth failures");
        let v = m.entry(connection_id.to_string()).or_default();
        v.retain(|t| now - *t < AUTH_FAILURE_WINDOW_MS);
        let n = v.len();
        if n == 0 {
            m.remove(connection_id);
        }
        n
    }
    pub(crate) fn note_auth_failure(&self, connection_id: &str, now: i64) {
        self.auth_failures
            .lock()
            .expect("auth failures")
            .entry(connection_id.to_string())
            .or_default()
            .push(now);
    }
    pub(crate) fn clear_auth_failures(&self, connection_id: &str) {
        self.auth_failures
            .lock()
            .expect("auth failures")
            .remove(connection_id);
    }

    pub fn list(&self) -> Vec<SessionInfo> {
        let mut v: Vec<_> = self
            .entries
            .lock()
            .expect("sessions")
            .values()
            .map(|e| e.info.clone())
            .collect();
        v.sort_by_key(|s| s.started_at);
        v
    }

    pub fn connected_count(&self) -> u32 {
        self.entries
            .lock()
            .expect("sessions")
            .values()
            .filter(|e| e.info.state == SessionState::Connected)
            .count() as u32
    }

    /// Registers a user of a connected session and returns it.
    pub(crate) fn retain(
        &self,
        id: &str,
        holder: &str,
        auto_close: bool,
    ) -> AppResult<(SessionInfo, Arc<SshSession>)> {
        let mut map = self.entries.lock().expect("sessions");
        let e = map
            .get_mut(id)
            .ok_or_else(|| AppError::new(ErrorCode::SessionNotFound))?;
        let ssh = match (&e.ssh, e.info.state) {
            (Some(s), SessionState::Connected) if !s.is_closed() => s.clone(),
            _ => return Err(AppError::new(ErrorCode::SessionNotConnected)),
        };
        e.holders.insert(holder.to_owned());
        e.auto_close |= auto_close;
        Ok((e.info.clone(), ssh))
    }

    /// Removes a user; true if the session should now be closed.
    fn release_holder(&self, id: &str, holder: &str) -> bool {
        let mut map = self.entries.lock().expect("sessions");
        let Some(e) = map.get_mut(id) else {
            return false;
        };
        e.holders.remove(holder);
        e.auto_close && e.holders.is_empty() && e.info.state == SessionState::Connected
    }

    /// Why a session that failed to open failed (kept briefly so callers
    /// polling its state can report the real error).
    pub(crate) fn last_failure(&self, id: &str) -> Option<AppError> {
        let mut map = self.failures.lock().expect("failures");
        let now = time::now_ms();
        map.retain(|_, (t, _)| now - *t < 60_000);
        map.get(id).map(|(_, e)| e.clone())
    }

    fn update(&self, id: &str, f: impl FnOnce(&mut Entry)) -> Option<SessionInfo> {
        let mut map = self.entries.lock().expect("sessions");
        let e = map.get_mut(id)?;
        f(e);
        Some(e.info.clone())
    }
}

pub(crate) fn to_auth_method(k: AuthKind) -> AuthMethod {
    match k {
        AuthKind::Agent => AuthMethod::Agent,
        AuthKind::PublicKey => AuthMethod::PublicKey,
        AuthKind::Password => AuthMethod::Password,
        AuthKind::KeyboardInteractive => AuthMethod::KeyboardInteractive,
    }
}

fn to_auth_kind(m: AuthMethod) -> AuthKind {
    match m {
        AuthMethod::Agent => AuthKind::Agent,
        AuthMethod::PublicKey => AuthKind::PublicKey,
        AuthMethod::Password => AuthKind::Password,
        AuthMethod::KeyboardInteractive => AuthKind::KeyboardInteractive,
    }
}

pub(crate) fn label_of(c: &Connection) -> String {
    format!("{} ({}@{}:{})", c.name, c.username, c.host, c.port)
}

/// Activity category and severity for a failed connection.
fn failure_class(code: ErrorCode) -> (ActivityCategory, Severity) {
    match code {
        ErrorCode::SshHostKeyChanged | ErrorCode::SshHostKeyRevoked => {
            (ActivityCategory::HostKey, Severity::Error)
        }
        ErrorCode::SshHostKeyRejected => (ActivityCategory::HostKey, Severity::Warning),
        ErrorCode::AuthFailed | ErrorCode::SshKeyFile => {
            (ActivityCategory::Authentication, Severity::Warning)
        }
        ErrorCode::AuthCancelled => (ActivityCategory::Authentication, Severity::Info),
        _ => (ActivityCategory::Connection, Severity::Error),
    }
}

fn code_str(code: ErrorCode) -> String {
    serde_json::to_value(code)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

impl AppState {
    /// Decrypts a stored secret (vault-encrypted inside the encrypted DB).
    pub(crate) async fn read_secret(
        &self,
        h: &UnlockedHandle,
        id: Option<String>,
        kind: &'static str,
    ) -> AppResult<Option<SecretString>> {
        let Some(id) = id else { return Ok(None) };
        let sid = id.clone();
        let Some(stored) = h.store.call(move |c| repo::secrets::get(c, &sid)).await? else {
            return Ok(None);
        };
        let enc = EncryptedSecret {
            nonce: stored.nonce,
            ciphertext: stored.ciphertext,
        };
        let plain = h
            .keys
            .secrets()
            .decrypt(&id, kind, &enc)
            .ok_or_else(|| AppError::new(ErrorCode::VaultIntegrity))?;
        let text = String::from_utf8(plain.to_vec())
            .map_err(|_| AppError::new(ErrorCode::VaultIntegrity))?;
        Ok(Some(SecretString::from(text)))
    }

    /// Builds the connection spec, following the jump chain.
    pub(crate) async fn build_spec(
        &self,
        h: &UnlockedHandle,
        connection_id: &str,
    ) -> AppResult<(ConnectSpec, Connection)> {
        let mut chain = vec![];
        let mut seen = HashSet::new();
        let mut next = Some(connection_id.to_owned());
        while let Some(id) = next {
            if !seen.insert(id.clone()) || chain.len() > MAX_JUMP_DEPTH {
                return Err(AppError::new(ErrorCode::JumpCycle));
            }
            let lookup = id.clone();
            let row = h
                .store
                .call(move |c| repo::connections::get(c, &lookup))
                .await?
                .ok_or_else(|| AppError::new(ErrorCode::ConnectionNotFound))?;
            next = row.connection.jump_connection_id.clone();
            chain.push(row);
        }
        let target = chain[0].connection.clone();
        let mut spec: Option<ConnectSpec> = None;
        for row in chain.into_iter().rev() {
            let c = &row.connection;
            // Knocks are sent from this computer, so they only apply to the
            // hop this computer connects to directly (ADR-48).
            let knock = if spec.is_none() {
                c.port_knocking
                    .as_ref()
                    .and_then(sshm_ssh::knock::KnockPlan::from_config)
            } else {
                None
            };
            spec = Some(ConnectSpec {
                label: c.name.clone(),
                host: c.host.clone(),
                port: c.port,
                user: c.username.clone(),
                auth_order: c.auth_methods.iter().copied().map(to_auth_kind).collect(),
                key_path: c.key_path.clone().map(Into::into),
                password: self
                    .read_secret(h, row.password_secret_id.clone(), "ssh_password")
                    .await?,
                passphrase: self
                    .read_secret(h, row.passphrase_secret_id.clone(), "key_passphrase")
                    .await?,
                agent_socket: self.agent_socket.clone(),
                connect_timeout: Duration::from_secs(u64::from(c.options.connect_timeout_secs)),
                keepalive_interval: Duration::from_secs(u64::from(c.options.keepalive_secs)),
                compression: c.options.compression,
                legacy_algorithms: c.options.legacy_algorithms,
                jump: spec.map(Box::new),
                knock,
            });
        }
        Ok((spec.expect("chain has at least the target"), target))
    }

    async fn group_sensitive(&self, h: &UnlockedHandle, c: &Connection) -> AppResult<bool> {
        let Some(gid) = c.group_id.clone() else {
            return Ok(false);
        };
        Ok(h.store
            .call(move |db| repo::groups::get(db, &gid))
            .await?
            .is_some_and(|g| g.is_sensitive))
    }

    fn interaction(
        &self,
        attempt_id: &str,
        target: &Connection,
        sensitive: bool,
    ) -> Arc<AppInteraction> {
        Arc::new(AppInteraction {
            broker: self.prompts.clone(),
            sink: self.sink(),
            attempt_id: attempt_id.to_owned(),
            connection_name: target.name.clone(),
            group_sensitive: sensitive,
            steps: Arc::new(Mutex::new(vec![])),
            knock: Arc::new(Mutex::new(None)),
        })
    }

    /// Starts connecting and returns immediately; progress and the result
    /// arrive as `sshm://session` events.
    pub async fn session_open(
        self: &Arc<Self>,
        connection_id: &str,
        confirm_retry: bool,
    ) -> AppResult<SessionInfo> {
        self.session_open_as(connection_id, confirm_retry, false)
            .await
    }

    pub(crate) async fn session_open_as(
        self: &Arc<Self>,
        connection_id: &str,
        confirm_retry: bool,
        background: bool,
    ) -> AppResult<SessionInfo> {
        let h = self.require_unlocked().await?;
        let (spec, target) = self.build_spec(&h, connection_id).await?;
        let failures = self
            .sessions
            .recent_auth_failures(&target.id, time::now_ms());
        if failures >= AUTH_FAILURES_BEFORE_CONFIRM && !confirm_retry {
            return Err(AppError::new(ErrorCode::AuthRetryConfirm).with_details(
                serde_json::json!({ "failures": failures, "minutes": AUTH_FAILURE_WINDOW_MS / 60_000 }),
            ));
        }
        let sensitive = self.group_sensitive(&h, &target).await?;
        let id = ids::new_id();
        let now = time::now_ms();
        let info = SessionInfo {
            id: id.clone(),
            connection_id: target.id.clone(),
            label: label_of(&target),
            state: SessionState::Connecting,
            started_at: now,
            connected_at: None,
            auth_method: None,
            host_key_fingerprint: None,
            error: None,
            background,
        };
        let history_id = ids::new_id();
        let cancel = CancellationToken::new();
        self.sessions.entries.lock().expect("sessions").insert(
            id.clone(),
            Entry {
                info: info.clone(),
                ssh: None,
                history_id: history_id.clone(),
                holders: HashSet::new(),
                auto_close: false,
                cancel: cancel.clone(),
            },
        );
        self.emit(SESSION_EVENT, &info);

        let ui = self.interaction(&id, &target, sensitive);
        let state = self.clone();
        tokio::spawn(async move {
            let result = tokio::select! {
                r = client::connect(spec, state.known_hosts.clone(), ui.clone()) => r,
                () = cancel.cancelled() => Err(client::SshError::Cancelled),
            };
            state.record_knock(&target, &ui, "connect").await;
            state
                .finish_open(&id, &target, history_id, now, result)
                .await;
        });
        Ok(info)
    }

    async fn finish_open(
        self: &Arc<Self>,
        id: &str,
        target: &Connection,
        history_id: String,
        started_at: i64,
        result: Result<SshSession, client::SshError>,
    ) {
        if result.is_ok() {
            self.sessions.clear_auth_failures(&target.id);
        }
        match result {
            Ok(ssh) => {
                let ssh = Arc::new(ssh);
                let method = to_auth_method(ssh.auth_method);
                let host_key_outcome = ssh.host_key_outcome;
                let fp = ssh.host_key_fingerprint.clone();
                let Some(info) = self.sessions.update(id, |e| {
                    e.ssh = Some(ssh.clone());
                    e.info.state = SessionState::Connected;
                    e.info.connected_at = Some(time::now_ms());
                    e.info.auth_method = Some(method);
                    e.info.host_key_fingerprint = Some(fp.clone());
                }) else {
                    // Closed by the user while connecting.
                    Arc::try_unwrap(ssh).ok().map(|s| tokio::spawn(s.close()));
                    return;
                };
                self.emit(SESSION_EVENT, &info);
                self.record_history(SessionRecord {
                    id: history_id,
                    connection_id: Some(target.id.clone()),
                    connection_label: label_of(target),
                    purpose: SessionPurpose::Session,
                    started_at,
                    ended_at: None,
                    outcome: "connected".into(),
                    auth_method: Some(method),
                })
                .await;
                if let Ok(h) = self.require_unlocked().await {
                    let cid = target.id.clone();
                    let _ = h
                        .store
                        .call(move |c| repo::connections::touch_connected(c, &cid, time::now_ms()))
                        .await;
                }
                if host_key_outcome != HostKeyOutcome::AlreadyKnown {
                    let saved = host_key_outcome == HostKeyOutcome::AcceptedAndSaved;
                    self.record(
                        self.event_for(
                            target,
                            ActivityCategory::HostKey,
                            "host_key_accepted",
                            Severity::Info,
                            Outcome::Success,
                        )
                        .detail("fingerprint", fp)
                        .detail("saved", saved),
                    )
                    .await;
                }
                let mut ev = self.event_for(
                    target,
                    ActivityCategory::Connection,
                    "connected",
                    Severity::Info,
                    Outcome::Success,
                );
                ev.session_id = Some(id.to_owned());
                self.record(ev.detail(
                    "auth_method",
                    serde_json::to_value(method).unwrap_or_default(),
                ))
                .await;
                tracing::info!(session = id, "ssh session connected");
                self.spawn_watch(id.to_owned());
            }
            Err(e) => {
                let err: AppError = e.into();
                if err.code == ErrorCode::AuthFailed {
                    self.sessions.note_auth_failure(&target.id, time::now_ms());
                }
                let info = self.sessions.update(id, |e| {
                    e.info.state = SessionState::Failed;
                    e.info.error = Some(err.clone());
                });
                self.sessions.entries.lock().expect("sessions").remove(id);
                self.sessions
                    .failures
                    .lock()
                    .expect("failures")
                    .insert(id.to_owned(), (time::now_ms(), err.clone()));
                if let Some(info) = info {
                    self.emit(SESSION_EVENT, &info);
                }
                self.record_history(SessionRecord {
                    id: history_id,
                    connection_id: Some(target.id.clone()),
                    connection_label: label_of(target),
                    purpose: SessionPurpose::Session,
                    started_at,
                    ended_at: Some(time::now_ms()),
                    outcome: code_str(err.code),
                    auth_method: None,
                })
                .await;
                let (cat, sev) = failure_class(err.code);
                let action = match err.code {
                    ErrorCode::SshHostKeyChanged => "host_key_changed",
                    ErrorCode::SshHostKeyRevoked => "host_key_revoked",
                    ErrorCode::SshHostKeyRejected => "host_key_rejected",
                    ErrorCode::AuthFailed => "auth_failed",
                    ErrorCode::AuthCancelled => "auth_cancelled",
                    _ => "connect_failed",
                };
                let outcome = if err.code == ErrorCode::AuthCancelled {
                    Outcome::Cancelled
                } else {
                    Outcome::Failure
                };
                let mut ev = self
                    .event_for(target, cat, action, sev, outcome)
                    .detail("code", code_str(err.code));
                if let Some(d) = err.details.as_ref().and_then(|d| d.as_object()) {
                    for k in ["presented", "keyType", "jumpHost"] {
                        if let Some(v) = d.get(k) {
                            ev = ev.detail(k, v.clone());
                        }
                    }
                }
                self.record(ev).await;
                tracing::warn!(session = id, code = ?err.code, "ssh session failed");
            }
        }
    }

    pub(crate) fn event_for(
        &self,
        c: &Connection,
        cat: ActivityCategory,
        action: &str,
        sev: Severity,
        outcome: Outcome,
    ) -> ActivityEvent {
        let mut e = ActivityEvent::new(cat, action, sev, outcome);
        e.connection_id = Some(c.id.clone());
        e.connection_label = Some(label_of(c));
        e
    }

    /// Detects connections that drop without the user asking.
    fn spawn_watch(self: &Arc<Self>, id: String) {
        let state = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(WATCH_INTERVAL).await;
                let closed = {
                    let map = state.sessions.entries.lock().expect("sessions");
                    match map.get(&id) {
                        None => return, // closed by the user
                        Some(e) => e.ssh.as_ref().is_some_and(|s| s.is_closed()),
                    }
                };
                if closed {
                    state.mark_dropped(&id).await;
                    return;
                }
            }
        });
    }

    async fn mark_dropped(&self, id: &str) {
        let mut history = None;
        let info = self.sessions.update(id, |e| {
            e.info.state = SessionState::Disconnected;
            e.ssh = None;
            history = Some(e.history_id.clone());
        });
        let Some(info) = info else { return };
        self.emit(SESSION_EVENT, &info);
        if let Some(hid) = history {
            self.end_history(hid, &info, "dropped").await;
        }
        let mut ev = ActivityEvent::new(
            ActivityCategory::Connection,
            "connection_dropped",
            Severity::Warning,
            Outcome::Failure,
        );
        ev.connection_id = Some(info.connection_id.clone());
        ev.connection_label = Some(info.label.clone());
        ev.session_id = Some(info.id.clone());
        ev.duration_ms = info.connected_at.map(|t| time::now_ms() - t);
        self.record(ev).await;
        tracing::warn!(session = id, "ssh session dropped");
    }

    async fn end_history(&self, history_id: String, info: &SessionInfo, outcome: &str) {
        self.record_history(SessionRecord {
            id: history_id,
            connection_id: Some(info.connection_id.clone()),
            connection_label: info.label.clone(),
            purpose: SessionPurpose::Session,
            started_at: info.started_at,
            ended_at: Some(time::now_ms()),
            outcome: outcome.into(),
            auth_method: info.auth_method,
        })
        .await;
    }

    /// Releases a user of a session; a session opened for its users closes
    /// with the last one.
    pub(crate) async fn session_release(&self, id: &str, holder: &str) {
        if self.sessions.release_holder(id, holder) {
            let _ = self.close_session(id).await;
        }
    }

    /// Closes (or dismisses a disconnected) session.
    pub async fn session_close(&self, id: &str) -> AppResult<()> {
        self.require_unlocked().await?;
        self.close_session(id).await
    }

    pub(crate) async fn close_session(&self, id: &str) -> AppResult<()> {
        let entry = self.sessions.entries.lock().expect("sessions").remove(id);
        let Some(mut entry) = entry else {
            return Err(AppError::new(ErrorCode::SessionNotFound));
        };
        // Stops a connection still in progress (knocks included).
        entry.cancel.cancel();
        let was = entry.info.state;
        entry.info.state = SessionState::Closed;
        self.emit(SESSION_EVENT, &entry.info);
        if let Some(ssh) = entry.ssh.take() {
            // Terminals may still hold it: disconnect explicitly so their
            // channels end now instead of when the last holder drops it.
            ssh.disconnect().await;
        }
        if was == SessionState::Connected {
            self.end_history(entry.history_id.clone(), &entry.info, "closed")
                .await;
            let mut ev = ActivityEvent::new(
                ActivityCategory::Connection,
                "disconnected",
                Severity::Info,
                Outcome::Success,
            );
            ev.connection_id = Some(entry.info.connection_id.clone());
            ev.connection_label = Some(entry.info.label.clone());
            ev.session_id = Some(entry.info.id.clone());
            ev.duration_ms = entry.info.connected_at.map(|t| time::now_ms() - t);
            self.record(ev).await;
        }
        Ok(())
    }

    pub(crate) async fn close_all_sessions(&self) {
        let ids: Vec<String> = self
            .sessions
            .entries
            .lock()
            .expect("sessions")
            .keys()
            .cloned()
            .collect();
        for id in ids {
            let _ = self.close_session(&id).await;
        }
    }

    pub async fn sessions_list(&self) -> AppResult<Vec<SessionInfo>> {
        self.require_unlocked().await?;
        Ok(self.sessions.list())
    }

    /// Connects, checks SFTP and SCP, disconnects. Prompts work as usual.
    pub async fn connection_test(
        &self,
        connection_id: &str,
        attempt_id: &str,
    ) -> AppResult<TestReport> {
        let h = self.require_unlocked().await?;
        let (spec, target) = self.build_spec(&h, connection_id).await?;
        let sensitive = self.group_sensitive(&h, &target).await?;
        let ui = self.interaction(attempt_id, &target, sensitive);
        let steps = ui.steps.clone();
        let started = time::now_ms();
        let result = client::connect(spec, self.known_hosts.clone(), ui.clone()).await;
        self.record_knock(&target, &ui, "test").await;
        let push = |step: &str, status: &str| {
            let ev = ProgressEvent {
                attempt_id: attempt_id.to_owned(),
                hop: target.name.clone(),
                step: step.into(),
                status: status.into(),
                attempt: None,
            };
            steps.lock().expect("steps").push(ev.clone());
            self.emit(crate::model::PROGRESS_EVENT, ev);
        };
        let mut report = TestReport {
            steps: vec![],
            success: false,
            sftp_available: None,
            scp_available: None,
            host_key_fingerprint: None,
            auth_method: None,
            error: None,
            duration_ms: 0,
        };
        let outcome = match result {
            Ok(ssh) => {
                push("sftp", "running");
                let sftp = ssh.sftp_available(Duration::from_secs(10)).await;
                push("sftp", if sftp { "ok" } else { "unavailable" });
                push("scp", "running");
                let scp = matches!(
                    ssh.exec_status("command -v scp >/dev/null 2>&1", Duration::from_secs(10))
                        .await,
                    Ok(Some(0))
                );
                push("scp", if scp { "ok" } else { "unavailable" });
                report.success = true;
                report.sftp_available = Some(sftp);
                report.scp_available = Some(scp);
                report.host_key_fingerprint = Some(ssh.host_key_fingerprint.clone());
                report.auth_method = Some(to_auth_method(ssh.auth_method));
                ssh.close().await;
                "ok".to_owned()
            }
            Err(e) => {
                let err: AppError = e.into();
                let code = code_str(err.code);
                report.error = Some(err);
                code
            }
        };
        report.steps = steps.lock().expect("steps").clone();
        report.duration_ms = time::now_ms() - started;
        self.record_history(SessionRecord {
            id: ids::new_id(),
            connection_id: Some(target.id.clone()),
            connection_label: label_of(&target),
            purpose: SessionPurpose::Test,
            started_at: started,
            ended_at: Some(time::now_ms()),
            outcome: outcome.clone(),
            auth_method: report.auth_method,
        })
        .await;
        let (sev, out) = if report.success {
            (Severity::Info, Outcome::Success)
        } else {
            (Severity::Warning, Outcome::Failure)
        };
        self.record(
            self.event_for(
                &target,
                ActivityCategory::Connection,
                "connection_tested",
                sev,
                out,
            )
            .detail("result", outcome),
        )
        .await;
        Ok(report)
    }

    /// Activity entry for port knocking: counts and timings, never ports.
    pub(crate) async fn record_knock(
        &self,
        target: &Connection,
        ui: &AppInteraction,
        origin: &str,
    ) {
        let Some((hop, k)) = ui.knock.lock().expect("knock").take() else {
            return;
        };
        let (action, sev, out) = if k.ok {
            ("port_knock_succeeded", Severity::Info, Outcome::Success)
        } else {
            ("port_knock_failed", Severity::Warning, Outcome::Failure)
        };
        let mut ev = self
            .event_for(target, ActivityCategory::Connection, action, sev, out)
            .detail("steps", k.steps)
            .detail("attempts", k.attempts)
            .detail("origin", origin);
        if hop != target.name {
            ev = ev.detail("jumpHost", hop);
        }
        ev.duration_ms = i64::try_from(k.elapsed_ms).ok();
        self.record(ev).await;
    }

    /// Manual test of a knock sequence (connection form). Sends the
    /// sequence, then checks that the SSH port accepts a TCP connection.
    /// Opens no SSH session: success means «the port opened», not «SSH
    /// works». Progress arrives as `sshm://progress` events for `test_id`.
    pub async fn knock_test(
        &self,
        test_id: &str,
        input: crate::model::KnockTestInput,
    ) -> AppResult<crate::model::KnockTestReport> {
        self.require_unlocked().await?;
        let mut knocking = input.knocking;
        knocking.enabled = true;
        knocking.validate()?;
        let host = input.host.trim().to_owned();
        if host.is_empty() || input.port == 0 {
            return Err(AppError::invalid("host", "required"));
        }
        let plan = sshm_ssh::knock::KnockPlan::from_config(&knocking)
            .ok_or_else(|| AppError::invalid("knockSteps", "empty"))?;
        let cancel = CancellationToken::new();
        self.sessions
            .knock_tests
            .lock()
            .expect("knock tests")
            .insert(test_id.to_owned(), cancel.clone());
        let started = time::now_ms();
        let observer = KnockTestObserver {
            state: self,
            test_id,
            hop: &host,
        };
        let result = async {
            let addr = tokio::select! {
                r = tokio::net::lookup_host((host.as_str(), input.port)) => r
                    .ok()
                    .and_then(|mut a| a.next())
                    .ok_or(sshm_ssh::knock::KnockError::Send(std::io::ErrorKind::NotFound)),
                () = cancel.cancelled() => Err(sshm_ssh::knock::KnockError::Cancelled),
            }?;
            sshm_ssh::knock::knock_and_connect(addr, &plan, &observer, &cancel).await
        }
        .await;
        self.sessions
            .knock_tests
            .lock()
            .expect("knock tests")
            .remove(test_id);
        let duration_ms = time::now_ms() - started;
        let (report, action, sev, out) = match result {
            Ok((socket, r)) => {
                drop(socket);
                (
                    crate::model::KnockTestReport {
                        result: crate::model::KnockTestResult::PortOpen,
                        attempts: r.attempts,
                        duration_ms,
                    },
                    "port_knock_tested",
                    Severity::Info,
                    Outcome::Success,
                )
            }
            Err(e) => {
                use sshm_ssh::knock::KnockError as K;
                let (res, attempts, out) = match e {
                    K::PortClosed { attempts } => (
                        crate::model::KnockTestResult::PortClosed,
                        attempts,
                        Outcome::Failure,
                    ),
                    K::Send(std::io::ErrorKind::NotFound) => (
                        crate::model::KnockTestResult::HostNotFound,
                        0,
                        Outcome::Failure,
                    ),
                    K::Send(_) => (
                        crate::model::KnockTestResult::SendFailed,
                        0,
                        Outcome::Failure,
                    ),
                    K::Cancelled => (
                        crate::model::KnockTestResult::Cancelled,
                        0,
                        Outcome::Cancelled,
                    ),
                };
                (
                    crate::model::KnockTestReport {
                        result: res,
                        attempts,
                        duration_ms,
                    },
                    "port_knock_tested",
                    Severity::Info,
                    out,
                )
            }
        };
        let mut ev = ActivityEvent::new(ActivityCategory::Connection, action, sev, out)
            .detail("steps", knocking.steps.len())
            .detail("attempts", report.attempts)
            .detail(
                "result",
                serde_json::to_value(report.result).unwrap_or_default(),
            );
        ev.duration_ms = Some(duration_ms);
        if let Some(name) = input.connection_label.filter(|n| !n.trim().is_empty()) {
            ev.connection_label = Some(name);
        }
        self.record(ev).await;
        Ok(report)
    }

    pub async fn knock_test_cancel(&self, test_id: &str) -> AppResult<()> {
        self.require_unlocked().await?;
        if let Some(c) = self
            .sessions
            .knock_tests
            .lock()
            .expect("knock tests")
            .remove(test_id)
        {
            c.cancel();
        }
        Ok(())
    }
}

struct KnockTestObserver<'a> {
    state: &'a AppState,
    test_id: &'a str,
    hop: &'a str,
}

impl sshm_ssh::knock::KnockObserver for KnockTestObserver<'_> {
    fn attempt(&self, attempt: u32, of: u32) {
        self.state.emit(
            crate::model::PROGRESS_EVENT,
            ProgressEvent {
                attempt_id: self.test_id.to_owned(),
                hop: self.hop.to_owned(),
                step: "knock".into(),
                status: "running".into(),
                attempt: Some([attempt, of]),
            },
        );
    }
}
