//! SSH engine (ADR-02): russh behind an internal interface, plus OpenSSH
//! `known_hosts` handling and `~/.ssh/config` import.

pub mod client;
pub mod config_import;
pub mod knock;
pub mod known_hosts;
pub mod shell;

use sshm_core::{AppError, ErrorCode};

impl From<client::SshError> for AppError {
    fn from(e: client::SshError) -> Self {
        use client::SshError as E;
        let code = match &e {
            E::Jump { source, .. } => {
                return AppError::from(clone_kind(source)).with_details(e.details());
            }
            E::Dns => ErrorCode::SshDnsFailed,
            E::Connect(std::io::ErrorKind::ConnectionRefused) => ErrorCode::SshConnectionRefused,
            E::Connect(_) => ErrorCode::SshConnectFailed,
            E::Timeout => ErrorCode::SshTimeout,
            E::HostKeyRejected => ErrorCode::SshHostKeyRejected,
            E::HostKeyChanged { .. } => ErrorCode::SshHostKeyChanged,
            E::HostKeyRevoked { .. } => ErrorCode::SshHostKeyRevoked,
            E::AuthFailed { .. } => ErrorCode::AuthFailed,
            E::AuthCancelled => ErrorCode::AuthCancelled,
            E::KeyFile { .. } => ErrorCode::SshKeyFile,
            E::KnockFailed { .. } | E::KnockSend(_) => ErrorCode::PortKnockFailed,
            E::Cancelled => ErrorCode::SessionCancelled,
            E::Protocol(msg) => {
                tracing::warn!(%msg, "ssh protocol error");
                ErrorCode::SshProtocol
            }
        };
        let details = e.details();
        let err = AppError::new(code);
        if details.is_null() {
            err
        } else {
            err.with_details(details)
        }
    }
}

/// Shallow copy used to map the inner error of a jump failure.
fn clone_kind(e: &client::SshError) -> client::SshError {
    use client::SshError as E;
    match e {
        E::Dns => E::Dns,
        E::Connect(k) => E::Connect(*k),
        E::KnockFailed { attempts } => E::KnockFailed {
            attempts: *attempts,
        },
        E::KnockSend(k) => E::KnockSend(*k),
        E::Cancelled => E::Cancelled,
        E::Timeout => E::Timeout,
        E::HostKeyRejected => E::HostKeyRejected,
        E::HostKeyChanged {
            presented,
            key_type,
            recorded,
        } => E::HostKeyChanged {
            presented: presented.clone(),
            key_type: key_type.clone(),
            recorded: recorded.clone(),
        },
        E::HostKeyRevoked { presented } => E::HostKeyRevoked {
            presented: presented.clone(),
        },
        E::AuthFailed {
            tried,
            agent_unavailable,
        } => E::AuthFailed {
            tried: tried.clone(),
            agent_unavailable: *agent_unavailable,
        },
        E::AuthCancelled => E::AuthCancelled,
        E::KeyFile { reason } => E::KeyFile { reason },
        E::Jump { source, .. } => clone_kind(source),
        E::Protocol(m) => E::Protocol(m.clone()),
    }
}

/// SSH agent client (for status checks outside a connection).
pub mod agent {
    pub use russh::keys::agent::client::AgentClient;
}
