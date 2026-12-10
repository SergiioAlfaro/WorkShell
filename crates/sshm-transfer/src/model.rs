//! Types shared with the frontend (exported to TypeScript).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
    /// Sockets, devices, FIFOs: listed but never transferred.
    Other,
}

/// One row of a directory listing (local or remote).
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileEntry {
    /// Display name. Names that are not valid UTF-8 are shown with
    /// replacement characters and flagged with `nameLossy`.
    pub name: String,
    /// Absolute path (POSIX separators).
    pub path: String,
    pub kind: EntryKind,
    /// For symlinks: the kind of the target (`None` if dangling).
    pub target_kind: Option<EntryKind>,
    #[ts(type = "number")]
    pub size: u64,
    /// Modification time in ms since the epoch.
    #[ts(type = "number | null")]
    pub modified: Option<i64>,
    /// Unix permission bits (`0o777` mask).
    pub mode: Option<u32>,
    pub hidden: bool,
    /// The name is not valid UTF-8: shown, but operations on it are refused.
    pub name_lossy: bool,
}

/// A directory listing.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Listing {
    /// Canonical path of the directory.
    pub path: String,
    pub entries: Vec<FileEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Direction {
    Upload,
    Download,
}

/// What to do when the destination already exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ConflictDecision {
    Overwrite,
    Skip,
    /// Uses the suggested free name (`name (1).ext`).
    Rename,
    /// Stops the whole transfer.
    Cancel,
}

/// Details shown in the conflict dialog.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Conflict {
    /// Path relative to the destination directory.
    pub relative: String,
    pub destination: String,
    pub source_kind: EntryKind,
    pub existing_kind: EntryKind,
    #[ts(type = "number")]
    pub source_size: u64,
    #[ts(type = "number | null")]
    pub source_modified: Option<i64>,
    #[ts(type = "number")]
    pub existing_size: u64,
    #[ts(type = "number | null")]
    pub existing_modified: Option<i64>,
    /// Name used if the user chooses «Rename».
    pub suggested_name: String,
    /// False when the kinds differ (a folder never replaces a file or vice versa).
    pub can_overwrite: bool,
    /// Further conflicts already known in this transfer (for «apply to all»).
    pub remaining: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ItemStatus {
    Done,
    /// Skipped by a conflict decision.
    Skipped,
    /// Not transferred on purpose: symlink, device, unreadable name…
    Excluded,
    Failed,
    Cancelled,
}

/// Outcome of one file or folder of a transfer (RF-FT-13).
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ItemResult {
    pub relative: String,
    pub kind: EntryKind,
    pub status: ItemStatus,
    /// Error code (`FS_PERMISSION_DENIED`…) or exclusion reason (`symlink`…).
    pub reason: Option<String>,
    #[ts(type = "number")]
    pub bytes: u64,
}
