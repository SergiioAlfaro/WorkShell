//! Encrypted local storage (SQLCipher) — see `fase1/DATABASE_DESIGN.md`.
//!
//! A single thread owns the connection; callers send closures to it and
//! await the result, so SQLite never blocks the async runtime.

mod database;
mod migrations;
pub mod repo;
mod store;

pub use database::{Database, StorageError};
pub use rusqlite::Connection;
pub use store::Store;
