use russh_sftp::client::error::Error as SftpError;
use russh_sftp::protocol::StatusCode;
use sshm_core::{AppError, ErrorCode};

/// File operation error, local or remote.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FsError {
    #[error("not found")]
    NotFound,
    #[error("permission denied")]
    PermissionDenied,
    #[error("already exists")]
    AlreadyExists,
    #[error("not a directory")]
    NotADirectory,
    #[error("directory not empty")]
    NotEmpty,
    #[error("invalid name")]
    InvalidName,
    /// The root or the home directory itself.
    #[error("protected path")]
    Protected,
    #[error("name is not valid UTF-8")]
    NonUtf8,
    #[error("trash unavailable")]
    TrashUnavailable,
    #[error("cancelled")]
    Cancelled,
    /// The connection or the SFTP channel is gone.
    #[error("connection lost")]
    Connection,
    /// The server has no `scp` program.
    #[error("scp unavailable")]
    ScpUnavailable,
    /// SFTP was required (bulk transfer) and the server does not offer it.
    #[error("sftp unavailable")]
    SftpUnavailable,
    /// The SCP peer broke the protocol (bad name, unexpected entry…).
    #[error("scp protocol: {0}")]
    Protocol(String),
    #[error("i/o error: {0}")]
    Io(String),
}

impl FsError {
    pub fn code(&self) -> ErrorCode {
        match self {
            FsError::NotFound => ErrorCode::FsNotFound,
            FsError::PermissionDenied => ErrorCode::FsPermissionDenied,
            FsError::AlreadyExists => ErrorCode::FsAlreadyExists,
            FsError::NotADirectory => ErrorCode::FsNotADirectory,
            FsError::NotEmpty => ErrorCode::FsNotEmpty,
            FsError::InvalidName => ErrorCode::FsInvalidName,
            FsError::Protected => ErrorCode::FsProtectedPath,
            FsError::NonUtf8 => ErrorCode::FsNonUtf8Name,
            FsError::TrashUnavailable => ErrorCode::FsTrashUnavailable,
            FsError::Cancelled => ErrorCode::TransferCancelled,
            FsError::Connection => ErrorCode::SshConnectionLost,
            FsError::ScpUnavailable => ErrorCode::ScpUnavailable,
            FsError::SftpUnavailable => ErrorCode::SftpUnavailable,
            FsError::Protocol(_) => ErrorCode::ScpProtocol,
            FsError::Io(_) => ErrorCode::Io,
        }
    }

    /// Stable string of the code (for per-item results).
    pub fn code_str(&self) -> String {
        serde_json::to_value(self.code())
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    }
}

impl From<FsError> for AppError {
    fn from(e: FsError) -> Self {
        if let FsError::Io(msg) | FsError::Protocol(msg) = &e {
            tracing::warn!(%msg, "file operation failed");
        }
        AppError::new(e.code())
    }
}

impl From<std::io::Error> for FsError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        match e.kind() {
            K::NotFound => FsError::NotFound,
            K::PermissionDenied => FsError::PermissionDenied,
            K::AlreadyExists => FsError::AlreadyExists,
            K::NotADirectory => FsError::NotADirectory,
            K::DirectoryNotEmpty => FsError::NotEmpty,
            K::InvalidFilename => FsError::InvalidName,
            _ => FsError::Io(e.to_string()),
        }
    }
}

impl From<SftpError> for FsError {
    fn from(e: SftpError) -> Self {
        match e {
            SftpError::Status(s) => match s.status_code {
                StatusCode::NoSuchFile => FsError::NotFound,
                StatusCode::PermissionDenied => FsError::PermissionDenied,
                StatusCode::ConnectionLost | StatusCode::NoConnection => FsError::Connection,
                _ => FsError::Io(format!("{:?}: {}", s.status_code, s.error_message)),
            },
            SftpError::Timeout => FsError::Connection,
            SftpError::IO(m) => FsError::Io(m),
            other => FsError::Io(other.to_string()),
        }
    }
}

pub type FsResult<T> = Result<T, FsError>;
