//! Domain types and utilities shared by every WorkShell crate (the `sshm-`
//! prefix is the project's historical internal name, kept on purpose).
//!
//! This crate has no knowledge of Tauri, SQLite or SSH: it only defines
//! the vocabulary (errors, activity events, identifiers, paths) that the
//! other crates speak.

pub mod activity;
pub mod error;
pub mod fsutil;
pub mod ids;
pub mod migration;
pub mod model;
pub mod paths;
pub mod time;

pub use error::{AppError, AppResult, ErrorCode};
