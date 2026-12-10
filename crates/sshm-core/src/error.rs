//! Centralised error type.
//!
//! The backend never sends user-facing text: it sends a stable [`ErrorCode`]
//! that the frontend translates. `details` may only contain sanitised,
//! non-secret values (numbers, enum names, field names).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Stable error codes. Never renumber or rename: the frontend and the
/// activity history depend on them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[ts(export)]
pub enum ErrorCode {
    // Vault / application lock
    VaultLocked,
    VaultNotInitialized,
    VaultAlreadyInitialized,
    VaultWrongPassword,
    VaultThrottled,
    VaultIntegrity,
    PasswordPolicy,
    PasswordMismatch,
    ResetConfirmationInvalid,
    // Storage
    StorageError,
    StorageCorrupt,
    // Input validation
    InvalidInput,
    ConfirmationRequired,
    // Connections and groups
    ConnectionNotFound,
    ConnectionInUseAsJump,
    JumpCycle,
    GroupNotFound,
    GroupNameTaken,
    // Sessions and prompts
    SessionNotFound,
    SessionNotConnected,
    PromptNotFound,
    // Terminal
    TerminalNotFound,
    TerminalInputBusy,
    TerminalOpenFailed,
    // Files and transfers
    FsNotFound,
    FsPermissionDenied,
    FsAlreadyExists,
    FsNotADirectory,
    FsNotEmpty,
    FsInvalidName,
    FsProtectedPath,
    FsNonUtf8Name,
    FsTrashUnavailable,
    SftpUnavailable,
    ScpUnavailable,
    ScpProtocol,
    SshConnectionLost,
    TransferNotFound,
    TransferCancelled,
    ConflictNotFound,
    ActivityNotFound,
    ExportFailed,
    // SSH
    SshDnsFailed,
    SshConnectionRefused,
    SshConnectFailed,
    SshTimeout,
    SshHostKeyRejected,
    SshHostKeyChanged,
    SshHostKeyRevoked,
    AuthFailed,
    AuthCancelled,
    /// Three failed authentications to this server in five minutes: the user
    /// confirms before trying again (SECURITY §4, avoids fail2ban bans).
    AuthRetryConfirm,
    SshKeyFile,
    /// Port knocking sent but the SSH port never opened, or the knocks could
    /// not be sent (ADR-48). No SSH connection was attempted.
    PortKnockFailed,
    /// The user cancelled a connection that was still being established.
    SessionCancelled,
    /// A bulk operation that no longer exists (Phase 9).
    BulkNotFound,
    SshProtocol,
    // Generic
    Io,
    Internal,
}

impl ErrorCode {
    pub fn category(self) -> ErrorCategory {
        use ErrorCode::*;
        match self {
            VaultLocked
            | VaultNotInitialized
            | VaultAlreadyInitialized
            | VaultWrongPassword
            | VaultThrottled
            | VaultIntegrity
            | PasswordPolicy
            | PasswordMismatch
            | ResetConfirmationInvalid => ErrorCategory::Security,
            StorageError | StorageCorrupt => ErrorCategory::Storage,
            InvalidInput | ConfirmationRequired => ErrorCategory::Validation,
            ConnectionNotFound
            | ConnectionInUseAsJump
            | JumpCycle
            | GroupNotFound
            | GroupNameTaken
            | SessionNotFound
            | SessionNotConnected
            | PromptNotFound
            | TerminalNotFound
            | TerminalInputBusy
            | FsAlreadyExists
            | FsInvalidName
            | FsProtectedPath
            | FsNonUtf8Name
            | TransferNotFound
            | TransferCancelled
            | ConflictNotFound
            | ActivityNotFound => ErrorCategory::Validation,
            ExportFailed => ErrorCategory::Internal,
            FsNotFound | FsPermissionDenied | FsNotADirectory | FsNotEmpty | FsTrashUnavailable => {
                ErrorCategory::Storage
            }
            SftpUnavailable | ScpUnavailable | ScpProtocol | SshConnectionLost => {
                ErrorCategory::Network
            }
            SshHostKeyRejected | SshHostKeyChanged | SshHostKeyRevoked | AuthFailed
            | AuthCancelled | AuthRetryConfirm => ErrorCategory::Security,
            SshDnsFailed | SshConnectionRefused | SshConnectFailed | SshTimeout | SshKeyFile
            | SshProtocol | TerminalOpenFailed | PortKnockFailed => ErrorCategory::Network,
            SessionCancelled => ErrorCategory::Network,
            BulkNotFound => ErrorCategory::Validation,
            Io | Internal => ErrorCategory::Internal,
        }
    }

    pub fn retryable(self) -> bool {
        matches!(
            self,
            ErrorCode::VaultThrottled
                | ErrorCode::Io
                | ErrorCode::SshDnsFailed
                | ErrorCode::SshConnectionRefused
                | ErrorCode::SshConnectFailed
                | ErrorCode::SshTimeout
                | ErrorCode::SshConnectionLost
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ErrorCategory {
    Security,
    Network,
    Storage,
    Validation,
    Internal,
}

/// Error returned by every backend operation and serialised over IPC.
#[derive(Debug, Clone, Serialize, TS, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
#[error("{code:?}")]
pub struct AppError {
    pub code: ErrorCode,
    pub category: ErrorCategory,
    pub retryable: bool,
    /// Milliseconds to wait before retrying, when relevant (throttling).
    #[ts(type = "number | null")]
    pub retry_after_ms: Option<u64>,
    /// Sanitised machine-readable details (never secrets).
    #[ts(type = "Record<string, unknown> | null")]
    pub details: Option<serde_json::Value>,
}

impl AppError {
    pub fn new(code: ErrorCode) -> Self {
        Self {
            code,
            category: code.category(),
            retryable: code.retryable(),
            retry_after_ms: None,
            details: None,
        }
    }

    pub fn with_retry_after(mut self, ms: u64) -> Self {
        self.retry_after_ms = Some(ms);
        self
    }

    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }

    /// Validation error pointing at a field name and a reason keyword.
    pub fn invalid(field: &str, reason: &str) -> Self {
        Self::new(ErrorCode::InvalidInput)
            .with_details(serde_json::json!({ "field": field, "reason": reason }))
    }

    /// Internal error. The cause is logged (it must not contain secrets)
    /// but never sent to the frontend.
    pub fn internal(context: &str, cause: impl std::fmt::Display) -> Self {
        tracing::error!(context, %cause, "internal error");
        Self::new(ErrorCode::Internal)
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        tracing::warn!(kind = ?e.kind(), "io error");
        AppError::new(ErrorCode::Io)
            .with_details(serde_json::json!({ "kind": format!("{:?}", e.kind()) }))
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialises_with_stable_code() {
        let e = AppError::new(ErrorCode::VaultThrottled).with_retry_after(2000);
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["code"], "VAULT_THROTTLED");
        assert_eq!(v["category"], "security");
        assert_eq!(v["retryable"], true);
        assert_eq!(v["retryAfterMs"], 2000);
    }

    #[test]
    fn io_error_does_not_leak_message() {
        let io = std::io::Error::other("/home/user/secret-path");
        let e: AppError = io.into();
        let s = serde_json::to_string(&e).unwrap();
        assert!(!s.contains("secret-path"));
    }
}
