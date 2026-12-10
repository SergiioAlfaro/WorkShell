//! Activity events: the user-facing history of what the application did.
//!
//! Events are sanitised on construction: any detail key that looks like it
//! could carry a secret is dropped before the event leaves this module.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{ids, time};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ActivityCategory {
    Connection,
    Authentication,
    HostKey,
    Transfer,
    FileOperation,
    Security,
    Application,
    Error,
    /// Bulk commands and transfers (Phase 9).
    BulkOperation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Outcome {
    Success,
    Failure,
    Cancelled,
}

/// A stored activity event.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ActivityEvent {
    pub id: String,
    #[ts(type = "number")]
    pub occurred_at: i64,
    pub category: ActivityCategory,
    pub action: String,
    pub severity: Severity,
    pub outcome: Outcome,
    pub connection_id: Option<String>,
    pub connection_label: Option<String>,
    pub session_id: Option<String>,
    pub transfer_id: Option<String>,
    #[ts(type = "number | null")]
    pub duration_ms: Option<i64>,
    #[ts(type = "Record<string, unknown>")]
    pub details: serde_json::Map<String, serde_json::Value>,
}

/// Keys that must never appear in event details.
const FORBIDDEN_KEY_FRAGMENTS: &[&str] = &[
    "password",
    "passphrase",
    "secret",
    "token",
    "private",
    "dek",
    "kek",
    "key_material",
    "credential",
];

/// True if a detail key could carry a secret (also applied on export).
pub fn is_forbidden(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    FORBIDDEN_KEY_FRAGMENTS.iter().any(|f| k.contains(f))
}

impl ActivityEvent {
    pub fn new(
        category: ActivityCategory,
        action: &str,
        severity: Severity,
        outcome: Outcome,
    ) -> Self {
        Self {
            id: ids::new_id(),
            occurred_at: time::now_ms(),
            category,
            action: action.to_owned(),
            severity,
            outcome,
            connection_id: None,
            connection_label: None,
            session_id: None,
            transfer_id: None,
            duration_ms: None,
            details: serde_json::Map::new(),
        }
    }

    /// Adds a detail. Keys that could carry secrets are silently dropped
    /// (and a debug assertion fires so the mistake is caught in tests).
    pub fn detail(mut self, key: &str, value: impl Into<serde_json::Value>) -> Self {
        if is_forbidden(key) {
            debug_assert!(false, "forbidden activity detail key: {key}");
            tracing::warn!(key, "dropped forbidden activity detail");
            return self;
        }
        self.details.insert(key.to_owned(), value.into());
        self
    }

    pub fn at(mut self, occurred_at: i64) -> Self {
        self.occurred_at = occurred_at;
        self
    }
}

// ----- History queries (RF-HIST-02..05) ------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ActivitySortColumn {
    #[default]
    OccurredAt,
    Category,
    Action,
    Server,
    Outcome,
    Duration,
}

/// Filters, order and page of the History view.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ActivityQuery {
    /// Words to look for (server, action, details); all must match.
    pub text: String,
    /// Empty: every category.
    pub categories: Vec<ActivityCategory>,
    /// Empty: every outcome.
    pub outcomes: Vec<Outcome>,
    /// Exact server label as stored with the event.
    pub server: Option<String>,
    /// Inclusive range, ms since the epoch.
    #[ts(type = "number | null")]
    pub from: Option<i64>,
    #[ts(type = "number | null")]
    pub to: Option<i64>,
    pub sort: ActivitySortColumn,
    pub ascending: bool,
    pub offset: u32,
    /// 1–500 (0 means the default of 100).
    pub limit: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ActivityPage {
    /// Events matching the filters (all pages).
    pub total: u32,
    pub events: Vec<ActivityEvent>,
}

/// What «clear history» removes (RF-HIST-04).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum ClearScope {
    All,
    OlderThan {
        #[ts(type = "number")]
        before: i64,
    },
    Server {
        label: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_details_are_kept() {
        let e = ActivityEvent::new(
            ActivityCategory::Security,
            "vault_unlocked",
            Severity::Info,
            Outcome::Success,
        )
        .detail("failed_attempts", 2);
        assert_eq!(e.details["failed_attempts"], 2);
    }

    #[test]
    #[cfg(not(debug_assertions))]
    fn forbidden_details_are_dropped() {
        let e = ActivityEvent::new(
            ActivityCategory::Security,
            "x",
            Severity::Info,
            Outcome::Success,
        )
        .detail("ssh_password", "hunter2");
        assert!(e.details.is_empty());
    }

    #[test]
    fn forbidden_key_detection() {
        assert!(is_forbidden("Password"));
        assert!(is_forbidden("key_passphrase"));
        assert!(!is_forbidden("failed_attempts"));
    }
}
