//! Connection, host verification and authentication on top of russh.
//!
//! Everything the user has to decide (unknown host key, missing password,
//! keyboard-interactive prompts) goes through [`Interaction`], so the same
//! code serves the application and the tests.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::agent::AgentIdentity;
use russh::keys::agent::client::AgentClient;
use russh::keys::{PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate};
use russh::{ChannelMsg, Preferred};
use secrecy::{ExposeSecret, SecretString};
use serde::Serialize;
use sshm_core::time;

use crate::known_hosts::{self, KnownHosts, Source, Verdict};

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Prompts are answered within this time or treated as refused.
pub const PROMPT_TIMEOUT: Duration = Duration::from_secs(180);
const MAX_PASSPHRASE_ATTEMPTS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthKind {
    Agent,
    PublicKey,
    Password,
    KeyboardInteractive,
}

/// Everything needed to open one SSH connection (possibly through a jump host).
#[derive(Debug, Clone)]
pub struct ConnectSpec {
    /// Human label of this hop (connection name), shown in prompts.
    pub label: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub auth_order: Vec<AuthKind>,
    pub key_path: Option<PathBuf>,
    /// Saved secrets, if any. Missing ones are asked through [`Interaction`].
    pub password: Option<SecretString>,
    pub passphrase: Option<SecretString>,
    pub agent_socket: Option<PathBuf>,
    pub connect_timeout: Duration,
    pub keepalive_interval: Duration,
    pub compression: bool,
    pub legacy_algorithms: bool,
    pub jump: Option<Box<ConnectSpec>>,
    /// Port knocking before connecting to this hop (only on a direct hop;
    /// a hop reached through a jump host cannot be knocked from here).
    pub knock: Option<crate::knock::KnockPlan>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Resolve,
    Knock,
    Tcp,
    Jump,
    HostKey,
    Auth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Running,
    Ok,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostKeyPrompt {
    pub hop_label: String,
    pub host: String,
    pub port: u16,
    pub key_type: String,
    pub fingerprint: String,
    /// The host is known with other key types (OpenSSH asks in this case too).
    pub other_types_known: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "decision"
)]
pub enum HostKeyDecision {
    Reject,
    AcceptOnce,
    AcceptAndSave { also_user_file: bool },
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum CredentialPrompt {
    Password {
        hop_label: String,
        user: String,
        host: String,
        retry: bool,
    },
    Passphrase {
        hop_label: String,
        key_path: String,
        retry: bool,
    },
    KeyboardInteractive {
        hop_label: String,
        user: String,
        host: String,
        name: String,
        instructions: String,
        prompts: Vec<KbdPrompt>,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KbdPrompt {
    pub text: String,
    pub echo: bool,
}

/// User interaction during a connection. Implementations must enforce
/// [`PROMPT_TIMEOUT`] themselves or rely on the one applied here.
pub trait Interaction: Send + Sync {
    fn host_key(&self, prompt: HostKeyPrompt) -> BoxFuture<HostKeyDecision>;
    /// `None` means the user cancelled.
    fn credential(&self, prompt: CredentialPrompt) -> BoxFuture<Option<Vec<SecretString>>>;
    fn progress(&self, _hop_label: &str, _step: Step, _status: StepStatus) {}
    /// Port knocking attempt `attempt` of `of` on this hop is starting.
    fn knock_attempt(&self, _hop_label: &str, _attempt: u32, _of: u32) {}
    /// Port knocking finished (for the activity log; never the ports).
    fn knock_result(
        &self,
        _hop_label: &str,
        _ok: bool,
        _attempts: u32,
        _steps: usize,
        _elapsed_ms: u64,
    ) {
    }
}

/// How the server identity was established.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HostKeyOutcome {
    AlreadyKnown,
    AcceptedOnce,
    AcceptedAndSaved,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordedKey {
    pub source: Source,
    pub path: String,
    pub line: usize,
    pub fingerprint: String,
    pub key_type: String,
}

#[derive(Debug, thiserror::Error)]
pub enum SshError {
    #[error("name resolution failed")]
    Dns,
    #[error("connection failed: {0}")]
    Connect(std::io::ErrorKind),
    #[error("timeout")]
    Timeout,
    #[error("host key rejected by user")]
    HostKeyRejected,
    #[error("host key changed")]
    HostKeyChanged {
        presented: String,
        key_type: String,
        recorded: Box<RecordedKey>,
    },
    #[error("host key revoked")]
    HostKeyRevoked { presented: String },
    #[error("authentication failed")]
    AuthFailed {
        tried: Vec<AuthKind>,
        agent_unavailable: bool,
    },
    #[error("authentication cancelled")]
    AuthCancelled,
    #[error("key file problem: {reason}")]
    KeyFile { reason: &'static str },
    #[error("jump host {label} failed")]
    Jump {
        label: String,
        source: Box<SshError>,
    },
    #[error("protocol error: {0}")]
    Protocol(String),
    /// Port knocking was sent but the SSH port never opened (no SSH attempt).
    #[error("port knocking: the SSH port did not open after {attempts} attempt(s)")]
    KnockFailed { attempts: u32 },
    /// The knock sequence could not leave this computer.
    #[error("port knocking could not be sent: {0:?}")]
    KnockSend(std::io::ErrorKind),
    #[error("cancelled")]
    Cancelled,
}

impl SshError {
    /// Stable code for the frontend and the history.
    pub fn code(&self) -> &'static str {
        match self {
            SshError::Dns => "SSH_DNS_FAILED",
            SshError::Connect(std::io::ErrorKind::ConnectionRefused) => "SSH_CONNECTION_REFUSED",
            SshError::Connect(_) => "SSH_CONNECT_FAILED",
            SshError::Timeout => "SSH_TIMEOUT",
            SshError::HostKeyRejected => "SSH_HOST_KEY_REJECTED",
            SshError::HostKeyChanged { .. } => "SSH_HOST_KEY_CHANGED",
            SshError::HostKeyRevoked { .. } => "SSH_HOST_KEY_REVOKED",
            SshError::AuthFailed { .. } => "AUTH_FAILED",
            SshError::AuthCancelled => "AUTH_CANCELLED",
            SshError::KeyFile { .. } => "SSH_KEY_FILE",
            SshError::Jump { source, .. } => source.code(),
            SshError::Protocol(_) => "SSH_PROTOCOL",
            SshError::KnockFailed { .. } | SshError::KnockSend(_) => "PORT_KNOCK_FAILED",
            SshError::Cancelled => "SESSION_CANCELLED",
        }
    }

    /// Sanitised details (no secrets).
    pub fn details(&self) -> serde_json::Value {
        match self {
            SshError::Connect(kind) => serde_json::json!({ "kind": format!("{kind:?}") }),
            SshError::HostKeyChanged {
                presented,
                key_type,
                recorded,
            } => {
                serde_json::json!({ "presented": presented, "keyType": key_type, "recorded": recorded })
            }
            SshError::HostKeyRevoked { presented } => serde_json::json!({ "presented": presented }),
            SshError::AuthFailed {
                tried,
                agent_unavailable,
            } => {
                serde_json::json!({ "tried": tried, "agentUnavailable": agent_unavailable })
            }
            SshError::KeyFile { reason } => serde_json::json!({ "reason": reason }),
            SshError::KnockFailed { attempts } => serde_json::json!({ "attempts": attempts }),
            SshError::KnockSend(kind) => serde_json::json!({ "kind": format!("{kind:?}") }),
            SshError::Jump { label, source } => {
                let mut d = source.details();
                if let Some(o) = d.as_object_mut() {
                    o.insert("jumpHost".into(), label.clone().into());
                } else {
                    d = serde_json::json!({ "jumpHost": label });
                }
                d
            }
            _ => serde_json::Value::Null,
        }
    }
}

// ----- russh handler -----------------------------------------------------

#[derive(Debug, Clone)]
enum HostCheck {
    Outcome(HostKeyOutcome),
    Rejected,
    Changed {
        presented: String,
        key_type: String,
        recorded: RecordedKey,
    },
    Revoked {
        presented: String,
    },
}

pub struct ClientHandler {
    known_hosts: Arc<KnownHosts>,
    host: String,
    port: u16,
    hop_label: String,
    ui: Arc<dyn Interaction>,
    check: Arc<Mutex<Option<HostCheck>>>,
    /// Set while the user is deciding, so the handshake timeout pauses.
    prompting: Arc<AtomicBool>,
    fingerprint: Arc<Mutex<Option<String>>>,
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = key else {
            // Host certificates are not advertised (Preferred default), so
            // a certificate here is unexpected: refuse.
            *self.check.lock().unwrap() = Some(HostCheck::Rejected);
            return Ok(false);
        };
        let fp = known_hosts::fingerprint(key);
        *self.fingerprint.lock().unwrap() = Some(fp.clone());
        let verdict = self.known_hosts.check(&self.host, self.port, key);
        let (result, accepted) = match verdict {
            Verdict::Known { .. } => (HostCheck::Outcome(HostKeyOutcome::AlreadyKnown), true),
            Verdict::Revoked { .. } => (HostCheck::Revoked { presented: fp }, false),
            Verdict::Changed { recorded } => (
                HostCheck::Changed {
                    presented: fp,
                    key_type: key.algorithm().to_string(),
                    recorded: RecordedKey {
                        source: recorded.source,
                        path: recorded.path.display().to_string(),
                        line: recorded.line,
                        fingerprint: known_hosts::fingerprint(&recorded.key),
                        key_type: recorded.key.algorithm().to_string(),
                    },
                },
                false,
            ),
            Verdict::Unknown { other_types_known } => {
                self.prompting.store(true, Ordering::SeqCst);
                let prompt = HostKeyPrompt {
                    hop_label: self.hop_label.clone(),
                    host: self.host.clone(),
                    port: self.port,
                    key_type: key.algorithm().to_string(),
                    fingerprint: fp,
                    other_types_known,
                };
                let decision = tokio::time::timeout(PROMPT_TIMEOUT, self.ui.host_key(prompt))
                    .await
                    .unwrap_or(HostKeyDecision::Reject);
                self.prompting.store(false, Ordering::SeqCst);
                match decision {
                    HostKeyDecision::Reject => (HostCheck::Rejected, false),
                    HostKeyDecision::AcceptOnce => {
                        (HostCheck::Outcome(HostKeyOutcome::AcceptedOnce), true)
                    }
                    HostKeyDecision::AcceptAndSave { also_user_file } => {
                        if let Err(e) =
                            self.known_hosts
                                .learn(&self.host, self.port, key, also_user_file)
                        {
                            tracing::warn!(error = %e, "could not record host key");
                        }
                        (HostCheck::Outcome(HostKeyOutcome::AcceptedAndSaved), true)
                    }
                }
            }
        };
        *self.check.lock().unwrap() = Some(result);
        Ok(accepted)
    }
}

// ----- session -----------------------------------------------------------

/// An authenticated SSH connection. Dropping it closes the connection (and
/// the jump connection, if any).
pub struct SshSession {
    handle: Handle<ClientHandler>,
    jump: Option<Box<SshSession>>,
    pub host_key_fingerprint: String,
    pub host_key_outcome: HostKeyOutcome,
    pub auth_method: AuthKind,
}

impl std::fmt::Debug for SshSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SshSession")
            .field("host_key", &self.host_key_fingerprint)
            .finish_non_exhaustive()
    }
}

impl SshSession {
    pub fn is_closed(&self) -> bool {
        self.handle.is_closed() || self.jump.as_ref().is_some_and(|j| j.is_closed())
    }

    /// Runs a fixed command and returns its exit status (`None` if the
    /// server closed the channel without one).
    pub async fn exec_status(
        &self,
        command: &str,
        timeout: Duration,
    ) -> Result<Option<u32>, SshError> {
        let fut = async {
            let mut ch = self.handle.channel_open_session().await.map_err(proto)?;
            ch.exec(true, command).await.map_err(proto)?;
            let mut status = None;
            while let Some(msg) = ch.wait().await {
                match msg {
                    ChannelMsg::ExitStatus { exit_status } => status = Some(exit_status),
                    ChannelMsg::Close => break,
                    _ => {}
                }
            }
            Ok(status)
        };
        tokio::time::timeout(timeout, fut)
            .await
            .map_err(|_| SshError::Timeout)?
    }

    /// Runs a command and returns its exit status and standard output
    /// (at most `max_output` bytes are kept).
    pub async fn exec_output(
        &self,
        command: &str,
        timeout: Duration,
        max_output: usize,
    ) -> Result<(Option<u32>, Vec<u8>), SshError> {
        let fut = async {
            let mut ch = self.handle.channel_open_session().await.map_err(proto)?;
            ch.exec(true, command).await.map_err(proto)?;
            let mut status = None;
            let mut out = vec![];
            while let Some(msg) = ch.wait().await {
                match msg {
                    ChannelMsg::Data { data } => {
                        let room = max_output.saturating_sub(out.len());
                        out.extend_from_slice(&data[..data.len().min(room)]);
                    }
                    ChannelMsg::ExitStatus { exit_status } => status = Some(exit_status),
                    ChannelMsg::Close => break,
                    _ => {}
                }
            }
            Ok((status, out))
        };
        tokio::time::timeout(timeout, fut)
            .await
            .map_err(|_| SshError::Timeout)?
    }

    /// Runs a command on its own channel, reporting stdout and stderr
    /// separately as they arrive (bulk commands, Phase 9).
    ///
    /// At most `max_per_stream` bytes of each stream are passed to
    /// `on_output`; the rest is counted as truncated. On timeout or cancel
    /// the remote process gets SIGTERM and the channel is closed: whether
    /// the process honours it is up to the server (documented limitation).
    pub async fn exec_capture(
        &self,
        command: &str,
        timeout: Duration,
        cancel: &tokio_util::sync::CancellationToken,
        max_per_stream: usize,
        on_output: &mut (dyn FnMut(OutputStream, &[u8]) + Send),
    ) -> Result<ExecCapture, SshError> {
        let mut ch = self.handle.channel_open_session().await.map_err(proto)?;
        ch.exec(true, command).await.map_err(proto)?;
        let mut cap = ExecCapture::default();
        let (mut out_len, mut err_len) = (0usize, 0usize);
        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);
        loop {
            let msg = tokio::select! {
                m = ch.wait() => m,
                () = &mut deadline => { cap.timed_out = true; None }
                () = cancel.cancelled() => { cap.cancelled = true; None }
            };
            let Some(msg) = msg else { break };
            match msg {
                ChannelMsg::Data { data } => {
                    let room = max_per_stream.saturating_sub(out_len);
                    let n = data.len().min(room);
                    if n > 0 {
                        on_output(OutputStream::Stdout, &data[..n]);
                    }
                    out_len += n;
                    cap.stdout_truncated |= n < data.len();
                }
                ChannelMsg::ExtendedData { data, ext: 1 } => {
                    let room = max_per_stream.saturating_sub(err_len);
                    let n = data.len().min(room);
                    if n > 0 {
                        on_output(OutputStream::Stderr, &data[..n]);
                    }
                    err_len += n;
                    cap.stderr_truncated |= n < data.len();
                }
                ChannelMsg::ExitStatus { exit_status } => cap.exit_status = Some(exit_status),
                ChannelMsg::ExitSignal { signal_name, .. } => {
                    cap.exit_signal = Some(format!("{signal_name:?}"));
                }
                ChannelMsg::Close => break,
                _ => {}
            }
        }
        if cap.timed_out || cap.cancelled {
            let _ = ch.signal(russh::Sig::TERM).await;
            let _ = ch.close().await;
        }
        Ok(cap)
    }

    /// Runs a command and returns its stdin/stdout as a byte stream (SCP).
    pub async fn exec_stream(
        &self,
        command: &str,
    ) -> Result<russh::ChannelStream<russh::client::Msg>, SshError> {
        let ch = self.handle.channel_open_session().await.map_err(proto)?;
        ch.exec(true, command).await.map_err(proto)?;
        Ok(ch.into_stream())
    }

    /// True if the SFTP subsystem starts and answers its handshake.
    pub async fn sftp_available(&self, timeout: Duration) -> bool {
        let fut = async {
            let ch = self.handle.channel_open_session().await.ok()?;
            ch.request_subsystem(true, "sftp").await.ok()?;
            russh_sftp::client::SftpSession::new(ch.into_stream())
                .await
                .ok()
        };
        matches!(tokio::time::timeout(timeout, fut).await, Ok(Some(_)))
    }

    /// Opens an SFTP client on a new channel.
    pub async fn sftp(&self) -> Result<russh_sftp::client::SftpSession, SshError> {
        let ch = self.handle.channel_open_session().await.map_err(proto)?;
        ch.request_subsystem(true, "sftp").await.map_err(proto)?;
        russh_sftp::client::SftpSession::new(ch.into_stream())
            .await
            .map_err(|e| SshError::Protocol(e.to_string()))
    }

    pub fn handle(&self) -> &Handle<ClientHandler> {
        &self.handle
    }

    /// Disconnects even while other holders (terminals) keep the value:
    /// their channels close and they see the end of the stream.
    pub async fn disconnect(&self) {
        let _ = self
            .handle
            .disconnect(russh::Disconnect::ByApplication, "", "en")
            .await;
        if let Some(j) = &self.jump {
            Box::pin(j.disconnect()).await;
        }
    }

    pub async fn close(self) {
        let _ = self
            .handle
            .disconnect(russh::Disconnect::ByApplication, "", "en")
            .await;
        if let Some(j) = self.jump {
            Box::pin(j.close()).await;
        }
    }
}

fn proto(e: impl std::fmt::Display) -> SshError {
    SshError::Protocol(e.to_string())
}

fn config(spec: &ConnectSpec) -> Arc<client::Config> {
    let mut preferred = if spec.compression {
        Preferred::COMPRESSED
    } else {
        Preferred::DEFAULT
    };
    if spec.legacy_algorithms {
        preferred = legacy(preferred);
    }
    let keepalive = (!spec.keepalive_interval.is_zero()).then_some(spec.keepalive_interval);
    Arc::new(client::Config {
        preferred,
        keepalive_interval: keepalive,
        keepalive_max: 2,
        inactivity_timeout: None,
        nodelay: true,
        ..Default::default()
    })
}

/// Adds SHA-1 based algorithms for old servers (explicit per-connection opt-in).
fn legacy(mut p: Preferred) -> Preferred {
    use russh::keys::Algorithm;
    use russh::{kex, mac};
    let mut kexes = p.kex.to_vec();
    let at = kexes.len().saturating_sub(4); // before the extension markers
    kexes.insert(at, kex::DH_G14_SHA1);
    kexes.insert(at + 1, kex::DH_G1_SHA1);
    p.kex = kexes.into();
    let mut keys = p.key.to_vec();
    keys.push(Algorithm::Rsa { hash: None });
    p.key = keys.into();
    let mut macs = p.mac.to_vec();
    macs.push(mac::HMAC_SHA1);
    p.mac = macs.into();
    p
}

/// Deadline that pauses while the user answers a prompt.
async fn with_handshake_deadline<T>(
    timeout: Duration,
    prompting: Arc<AtomicBool>,
    fut: impl Future<Output = T>,
) -> Result<T, SshError> {
    let start = AtomicI64::new(time::now_ms());
    let limit = timeout.as_millis() as i64;
    tokio::pin!(fut);
    loop {
        tokio::select! {
            r = &mut fut => return Ok(r),
            _ = tokio::time::sleep(Duration::from_millis(250)) => {
                if prompting.load(Ordering::SeqCst) {
                    start.store(time::now_ms(), Ordering::SeqCst);
                } else if time::now_ms() - start.load(Ordering::SeqCst) > limit {
                    return Err(SshError::Timeout);
                }
            }
        }
    }
}

/// Opens and authenticates a connection, recursively through its jump host.
pub fn connect(
    spec: ConnectSpec,
    known_hosts: Arc<KnownHosts>,
    ui: Arc<dyn Interaction>,
) -> BoxFuture<Result<SshSession, SshError>> {
    Box::pin(async move {
        let label = spec.label.clone();
        let check = Arc::new(Mutex::new(None));
        let prompting = Arc::new(AtomicBool::new(false));
        let fingerprint = Arc::new(Mutex::new(None));
        let handler = ClientHandler {
            known_hosts: known_hosts.clone(),
            host: spec.host.clone(),
            port: spec.port,
            hop_label: label.clone(),
            ui: ui.clone(),
            check: check.clone(),
            prompting: prompting.clone(),
            fingerprint: fingerprint.clone(),
        };
        let cfg = config(&spec);

        let (handshake, jump) = if let Some(jump_spec) = spec.jump.clone() {
            let jump_label = jump_spec.label.clone();
            ui.progress(&label, Step::Jump, StepStatus::Running);
            let jump = connect(*jump_spec, known_hosts.clone(), ui.clone())
                .await
                .map_err(|e| SshError::Jump {
                    label: jump_label.clone(),
                    source: Box::new(e),
                })?;
            let channel = jump
                .handle
                .channel_open_direct_tcpip(spec.host.clone(), u32::from(spec.port), "127.0.0.1", 0)
                .await
                .map_err(|e| {
                    ui.progress(&label, Step::Jump, StepStatus::Failed);
                    SshError::Jump {
                        label: jump_label,
                        source: Box::new(proto(e)),
                    }
                })?;
            ui.progress(&label, Step::Jump, StepStatus::Ok);
            ui.progress(&label, Step::HostKey, StepStatus::Running);
            let fut = client::connect_stream(cfg, channel.into_stream(), handler);
            (
                with_handshake_deadline(spec.connect_timeout, prompting, fut).await,
                Some(Box::new(jump)),
            )
        } else {
            ui.progress(&label, Step::Resolve, StepStatus::Running);
            let addrs: Vec<_> = tokio::time::timeout(
                spec.connect_timeout,
                tokio::net::lookup_host((spec.host.as_str(), spec.port)),
            )
            .await
            .map_err(|_| {
                ui.progress(&label, Step::Resolve, StepStatus::Failed);
                SshError::Timeout
            })?
            .map_err(|_| {
                ui.progress(&label, Step::Resolve, StepStatus::Failed);
                SshError::Dns
            })?
            .collect();
            if addrs.is_empty() {
                ui.progress(&label, Step::Resolve, StepStatus::Failed);
                return Err(SshError::Dns);
            }
            ui.progress(&label, Step::Resolve, StepStatus::Ok);
            let mut last = SshError::Dns;
            let mut socket = None;
            if let Some(plan) = &spec.knock {
                // One address for the knocks and for SSH: the firewall opens
                // the port for this source towards that destination.
                let target = std::net::SocketAddr::new(addrs[0].ip(), spec.port);
                ui.progress(&label, Step::Knock, StepStatus::Running);
                struct Obs<'a>(&'a dyn Interaction, &'a str);
                impl crate::knock::KnockObserver for Obs<'_> {
                    fn attempt(&self, a: u32, of: u32) {
                        self.0.knock_attempt(self.1, a, of);
                    }
                }
                let started = std::time::Instant::now();
                let cancel = tokio_util::sync::CancellationToken::new();
                match crate::knock::knock_and_connect(target, plan, &Obs(&*ui, &label), &cancel)
                    .await
                {
                    Ok((s, report)) => {
                        ui.knock_result(
                            &label,
                            true,
                            report.attempts,
                            plan.steps.len(),
                            report.elapsed.as_millis() as u64,
                        );
                        ui.progress(&label, Step::Knock, StepStatus::Ok);
                        ui.progress(&label, Step::Tcp, StepStatus::Running);
                        socket = Some(s);
                    }
                    Err(e) => {
                        let attempts = match e {
                            crate::knock::KnockError::PortClosed { attempts } => attempts,
                            _ => 0,
                        };
                        ui.knock_result(
                            &label,
                            false,
                            attempts,
                            plan.steps.len(),
                            started.elapsed().as_millis() as u64,
                        );
                        ui.progress(&label, Step::Knock, StepStatus::Failed);
                        return Err(match e {
                            crate::knock::KnockError::PortClosed { attempts } => {
                                SshError::KnockFailed { attempts }
                            }
                            crate::knock::KnockError::Send(kind) => SshError::KnockSend(kind),
                            crate::knock::KnockError::Cancelled => SshError::Cancelled,
                        });
                    }
                }
            } else {
                ui.progress(&label, Step::Tcp, StepStatus::Running);
            }
            for addr in addrs.into_iter().filter(|_| socket.is_none()) {
                match tokio::time::timeout(
                    spec.connect_timeout,
                    tokio::net::TcpStream::connect(addr),
                )
                .await
                {
                    Ok(Ok(s)) => {
                        socket = Some(s);
                        break;
                    }
                    Ok(Err(e)) => last = SshError::Connect(e.kind()),
                    Err(_) => last = SshError::Timeout,
                }
            }
            let Some(socket) = socket else {
                ui.progress(&label, Step::Tcp, StepStatus::Failed);
                return Err(last);
            };
            let _ = socket.set_nodelay(true);
            ui.progress(&label, Step::Tcp, StepStatus::Ok);
            ui.progress(&label, Step::HostKey, StepStatus::Running);
            let fut = client::connect_stream(cfg, socket, handler);
            (
                with_handshake_deadline(spec.connect_timeout, prompting, fut).await,
                None,
            )
        };

        let host_check = check.lock().unwrap().clone();
        let mut handle = match (handshake, host_check) {
            (Ok(Ok(h)), Some(HostCheck::Outcome(_))) => h,
            (_, Some(HostCheck::Rejected)) => {
                return fail_hostkey(&*ui, &label, SshError::HostKeyRejected);
            }
            (
                _,
                Some(HostCheck::Changed {
                    presented,
                    key_type,
                    recorded,
                }),
            ) => {
                return fail_hostkey(
                    &*ui,
                    &label,
                    SshError::HostKeyChanged {
                        presented,
                        key_type,
                        recorded: Box::new(recorded),
                    },
                );
            }
            (_, Some(HostCheck::Revoked { presented })) => {
                return fail_hostkey(&*ui, &label, SshError::HostKeyRevoked { presented });
            }
            (Err(e), _) => return fail_hostkey(&*ui, &label, e),
            (Ok(Err(e)), _) => return fail_hostkey(&*ui, &label, proto(e)),
            (Ok(Ok(_)), None) => {
                return fail_hostkey(&*ui, &label, SshError::Protocol("no host key check".into()));
            }
        };
        let outcome = match check.lock().unwrap().clone() {
            Some(HostCheck::Outcome(o)) => o,
            _ => HostKeyOutcome::AlreadyKnown,
        };
        ui.progress(&label, Step::HostKey, StepStatus::Ok);

        ui.progress(&label, Step::Auth, StepStatus::Running);
        match authenticate(&mut handle, &spec, &*ui).await {
            Ok(method) => {
                ui.progress(&label, Step::Auth, StepStatus::Ok);
                let fp = fingerprint.lock().unwrap().clone().unwrap_or_default();
                Ok(SshSession {
                    handle,
                    jump,
                    host_key_fingerprint: fp,
                    host_key_outcome: outcome,
                    auth_method: method,
                })
            }
            Err(e) => {
                ui.progress(&label, Step::Auth, StepStatus::Failed);
                let _ = handle
                    .disconnect(russh::Disconnect::ByApplication, "", "en")
                    .await;
                Err(e)
            }
        }
    })
}

fn fail_hostkey<T>(ui: &dyn Interaction, label: &str, e: SshError) -> Result<T, SshError> {
    ui.progress(label, Step::HostKey, StepStatus::Failed);
    Err(e)
}

async fn ask(ui: &dyn Interaction, prompt: CredentialPrompt) -> Option<Vec<SecretString>> {
    tokio::time::timeout(PROMPT_TIMEOUT, ui.credential(prompt))
        .await
        .ok()
        .flatten()
}

fn auth_ok(r: AuthResult) -> bool {
    matches!(r, AuthResult::Success)
}

async fn authenticate(
    handle: &mut Handle<ClientHandler>,
    spec: &ConnectSpec,
    ui: &dyn Interaction,
) -> Result<AuthKind, SshError> {
    let user = spec.user.clone();
    let mut tried = vec![];
    let mut agent_unavailable = false;
    for &kind in &spec.auth_order {
        tried.push(kind);
        match kind {
            AuthKind::Agent => {
                let agent = match &spec.agent_socket {
                    Some(p) => AgentClient::connect_uds(p).await.ok(),
                    None => None,
                };
                let Some(mut agent) = agent else {
                    agent_unavailable = true;
                    continue;
                };
                let ids = agent.request_identities().await.unwrap_or_default();
                for id in ids {
                    let AgentIdentity::PublicKey { key, .. } = id else {
                        continue;
                    };
                    let hash = rsa_hash(handle, &key).await;
                    if let Ok(r) = handle
                        .authenticate_publickey_with(user.clone(), key, hash, &mut agent)
                        .await
                        && auth_ok(r)
                    {
                        return Ok(kind);
                    }
                }
            }
            AuthKind::PublicKey => {
                let Some(path) = &spec.key_path else { continue };
                let key = load_key(path, spec, ui).await?;
                let hash = rsa_hash(handle, key.public_key()).await;
                let r = handle
                    .authenticate_publickey(
                        user.clone(),
                        PrivateKeyWithHashAlg::new(Arc::new(key), hash),
                    )
                    .await
                    .map_err(proto)?;
                if auth_ok(r) {
                    return Ok(kind);
                }
            }
            AuthKind::Password => {
                let mut candidates: Vec<(SecretString, bool)> = vec![];
                if let Some(p) = &spec.password {
                    candidates.push((p.clone(), false));
                }
                // One interactive attempt (also after a stale saved password).
                let mut asked = false;
                loop {
                    let (pw, _) = match candidates.pop() {
                        Some(c) => c,
                        None if !asked => {
                            asked = true;
                            let retry = spec.password.is_some();
                            let Some(mut v) = ask(
                                ui,
                                CredentialPrompt::Password {
                                    hop_label: spec.label.clone(),
                                    user: user.clone(),
                                    host: spec.host.clone(),
                                    retry,
                                },
                            )
                            .await
                            else {
                                return Err(SshError::AuthCancelled);
                            };
                            match v.pop() {
                                Some(p) => (p, true),
                                None => return Err(SshError::AuthCancelled),
                            }
                        }
                        None => break,
                    };
                    let r = handle
                        .authenticate_password(user.clone(), pw.expose_secret())
                        .await
                        .map_err(proto)?;
                    if auth_ok(r) {
                        return Ok(kind);
                    }
                }
            }
            AuthKind::KeyboardInteractive => {
                let mut saved_used = false;
                let mut resp = handle
                    .authenticate_keyboard_interactive_start(user.clone(), None::<String>)
                    .await
                    .map_err(proto)?;
                loop {
                    match resp {
                        KeyboardInteractiveAuthResponse::Success => return Ok(kind),
                        KeyboardInteractiveAuthResponse::Failure { .. } => break,
                        KeyboardInteractiveAuthResponse::InfoRequest {
                            name,
                            instructions,
                            prompts,
                        } => {
                            let answers: Vec<String> = if prompts.is_empty() {
                                vec![]
                            } else if prompts.len() == 1
                                && !prompts[0].echo
                                && !saved_used
                                && spec.password.is_some()
                            {
                                saved_used = true;
                                vec![spec.password.as_ref().unwrap().expose_secret().to_owned()]
                            } else {
                                let p = CredentialPrompt::KeyboardInteractive {
                                    hop_label: spec.label.clone(),
                                    user: user.clone(),
                                    host: spec.host.clone(),
                                    name,
                                    instructions,
                                    prompts: prompts
                                        .iter()
                                        .map(|p| KbdPrompt {
                                            text: p.prompt.clone(),
                                            echo: p.echo,
                                        })
                                        .collect(),
                                };
                                match ask(ui, p).await {
                                    Some(v) => {
                                        v.iter().map(|s| s.expose_secret().to_owned()).collect()
                                    }
                                    None => return Err(SshError::AuthCancelled),
                                }
                            };
                            resp = handle
                                .authenticate_keyboard_interactive_respond(answers)
                                .await
                                .map_err(proto)?;
                        }
                    }
                }
            }
        }
    }
    Err(SshError::AuthFailed {
        tried,
        agent_unavailable,
    })
}

async fn rsa_hash(handle: &Handle<ClientHandler>, key: &PublicKey) -> Option<russh::keys::HashAlg> {
    if key.algorithm().is_rsa() {
        handle
            .best_supported_rsa_hash()
            .await
            .ok()
            .flatten()
            .flatten()
    } else {
        None
    }
}

/// Reads the private key file without copying or modifying it. Encrypted
/// keys use the saved passphrase or ask (up to three times).
async fn load_key(
    path: &PathBuf,
    spec: &ConnectSpec,
    ui: &dyn Interaction,
) -> Result<russh::keys::PrivateKey, SshError> {
    let text = tokio::fs::read_to_string(path)
        .await
        .map_err(|e| SshError::KeyFile {
            reason: if e.kind() == std::io::ErrorKind::NotFound {
                "not_found"
            } else {
                "unreadable"
            },
        })?;
    let text = zeroize::Zeroizing::new(text);
    match russh::keys::decode_secret_key(&text, None) {
        Ok(k) => return Ok(k),
        Err(russh::keys::Error::KeyIsEncrypted) => {}
        Err(_) => return Err(SshError::KeyFile { reason: "invalid" }),
    }
    if let Some(p) = &spec.passphrase
        && let Ok(k) = russh::keys::decode_secret_key(&text, Some(p.expose_secret()))
    {
        return Ok(k);
    }
    for attempt in 0..MAX_PASSPHRASE_ATTEMPTS {
        let prompt = CredentialPrompt::Passphrase {
            hop_label: spec.label.clone(),
            key_path: path.display().to_string(),
            retry: attempt > 0 || spec.passphrase.is_some(),
        };
        let Some(mut v) = ask(ui, prompt).await else {
            return Err(SshError::AuthCancelled);
        };
        let Some(p) = v.pop() else {
            return Err(SshError::AuthCancelled);
        };
        if let Ok(k) = russh::keys::decode_secret_key(&text, Some(p.expose_secret())) {
            return Ok(k);
        }
    }
    Err(SshError::KeyFile {
        reason: "wrong_passphrase",
    })
}

#[cfg(test)]
mod json_tests {
    use super::*;

    /// The frontend speaks camelCase, including fields of enum variants.
    #[test]
    fn ipc_shapes_are_camel_case() {
        let d: HostKeyDecision =
            serde_json::from_str(r#"{"decision":"acceptAndSave","alsoUserFile":true}"#).unwrap();
        assert_eq!(
            d,
            HostKeyDecision::AcceptAndSave {
                also_user_file: true
            }
        );
        let d: HostKeyDecision = serde_json::from_str(r#"{"decision":"acceptOnce"}"#).unwrap();
        assert_eq!(d, HostKeyDecision::AcceptOnce);
        let p = CredentialPrompt::Passphrase {
            hop_label: "h".into(),
            key_path: "/k".into(),
            retry: false,
        };
        let v = serde_json::to_value(p).unwrap();
        assert_eq!(
            v,
            serde_json::json!({ "kind": "passphrase", "hopLabel": "h", "keyPath": "/k", "retry": false })
        );
        let p = CredentialPrompt::KeyboardInteractive {
            hop_label: "h".into(),
            user: "u".into(),
            host: "x".into(),
            name: String::new(),
            instructions: String::new(),
            prompts: vec![KbdPrompt {
                text: "Password:".into(),
                echo: false,
            }],
        };
        assert_eq!(serde_json::to_value(p).unwrap()["hopLabel"], "h");
    }
}

/// Which output stream a chunk came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputStream {
    Stdout,
    Stderr,
}

/// How a command run with [`SshSession::exec_capture`] ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExecCapture {
    pub exit_status: Option<u32>,
    pub exit_signal: Option<String>,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    pub timed_out: bool,
    pub cancelled: bool,
}
