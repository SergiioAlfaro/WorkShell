//! What one monitor sample carries to the interface (RF-MON-01, RF-MON-05).
//!
//! Every metric is either a value read in this sample, "pending" (CPU needs
//! two readings) or "unavailable" with the list of sources that were tried
//! and why each failed. There is no "last known value": a metric that could
//! not be read in this sample is never shown as current.

use serde::Serialize;
use ts_rs::TS;

/// A fixed probe of the closed catalogue (RF-MON-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Source {
    ProcStat,
    ProcMeminfo,
    Free,
    DfPosix,
    Df,
    ProcUptime,
    Uptime,
    ProcLoadavg,
    OsRelease,
    UsrLibOsRelease,
    Uname,
}

impl Source {
    pub const ALL: [Source; 11] = [
        Source::ProcStat,
        Source::ProcMeminfo,
        Source::Free,
        Source::DfPosix,
        Source::Df,
        Source::ProcUptime,
        Source::Uptime,
        Source::ProcLoadavg,
        Source::OsRelease,
        Source::UsrLibOsRelease,
        Source::Uname,
    ];

    /// Identifier used in the section markers of the probe output.
    pub fn id(self) -> &'static str {
        match self {
            Source::ProcStat => "stat",
            Source::ProcMeminfo => "meminfo",
            Source::Free => "free",
            Source::DfPosix => "dfp",
            Source::Df => "df",
            Source::ProcUptime => "uptime",
            Source::Uptime => "uptimecmd",
            Source::ProcLoadavg => "loadavg",
            Source::OsRelease => "osrel",
            Source::UsrLibOsRelease => "osrel2",
            Source::Uname => "uname",
        }
    }

    pub fn from_id(id: &str) -> Option<Source> {
        Source::ALL.into_iter().find(|s| s.id() == id)
    }

    /// What the user sees: the file read or the command run.
    pub fn label(self) -> &'static str {
        match self {
            Source::ProcStat => "/proc/stat",
            Source::ProcMeminfo => "/proc/meminfo",
            Source::Free => "free -k",
            Source::DfPosix => "df -P -k",
            Source::Df => "df -k",
            Source::ProcUptime => "/proc/uptime",
            Source::Uptime => "uptime",
            Source::ProcLoadavg => "/proc/loadavg",
            Source::OsRelease => "/etc/os-release",
            Source::UsrLibOsRelease => "/usr/lib/os-release",
            Source::Uname => "uname",
        }
    }
}

/// Why one source gave no value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum Problem {
    /// The file does not exist or cannot be read.
    FileMissing,
    /// The command is not installed.
    CommandMissing,
    /// The command ran and failed.
    Failed { code: String },
    /// The output did not have the expected format.
    UnexpectedOutput,
    /// The section was missing from the output (the probe did not run).
    NoOutput,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Attempt {
    pub source: Source,
    pub label: String,
    pub problem: Problem,
}

/// Why a whole metric is unavailable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum Unavailable {
    /// Every source was tried; see each attempt.
    Sources { attempts: Vec<Attempt> },
    /// The server is not Linux (RNF-44).
    NotLinux { system: String },
    /// The server did not run the probe (no POSIX shell).
    UnsupportedServer,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
#[ts(export)]
pub enum Metric<T> {
    Available {
        value: T,
        source: Source,
    },
    /// The first CPU reading: usage needs a second one.
    Pending,
    Unavailable {
        reason: Unavailable,
    },
}

impl<T> Metric<T> {
    pub fn value(&self) -> Option<&T> {
        match self {
            Metric::Available { value, .. } => Some(value),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Cpu {
    /// Busy share of all CPUs since the previous sample, 0–100.
    pub usage_percent: f64,
    pub cores: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Memory {
    #[ts(type = "number")]
    pub total_bytes: u64,
    #[ts(type = "number")]
    pub available_bytes: u64,
    #[ts(type = "number")]
    pub used_bytes: u64,
    #[ts(type = "number | null")]
    pub swap_total_bytes: Option<u64>,
    #[ts(type = "number | null")]
    pub swap_used_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Disk {
    pub filesystem: String,
    pub mount_point: String,
    #[ts(type = "number")]
    pub total_bytes: u64,
    #[ts(type = "number")]
    pub used_bytes: u64,
    #[ts(type = "number")]
    pub available_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SystemInfo {
    /// `PRETTY_NAME` from os-release, if any.
    pub os: Option<String>,
    pub kernel: Option<String>,
    pub hostname: Option<String>,
    pub arch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Sample {
    /// When the probe output was received (ms since the epoch).
    #[ts(type = "number")]
    pub taken_at: i64,
    pub cpu: Metric<Cpu>,
    pub memory: Metric<Memory>,
    pub disks: Metric<Vec<Disk>>,
    #[ts(type = "Metric<number>")]
    pub uptime_seconds: Metric<u64>,
    pub load: Metric<[f64; 3]>,
    pub system: Metric<SystemInfo>,
}
