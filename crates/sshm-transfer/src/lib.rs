//! File browsing and transfers (ARCHITECTURE §4, ADR-03): local file
//! operations, SFTP operations and the transfer engine.

pub mod engine;
pub mod error;
pub mod local;
pub mod model;
pub mod names;
pub mod remote;
pub mod scp;

pub use engine::{ConflictResolver, Job, Progress};
pub use error::{FsError, FsResult};
pub use remote::RemoteFs;
pub use tokio_util::sync::CancellationToken;
