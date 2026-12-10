//! Types exchanged with the frontend. TypeScript definitions are generated
//! from these (ADR-14) into `src/shared/ipc/bindings`.

use serde::{Deserialize, Serialize};
use sshm_core::activity::ActivityEvent;
use sshm_core::{AppError, AppResult};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum VaultStateName {
    Uninitialized,
    Locked,
    Unlocked,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VaultStatus {
    pub state: VaultStateName,
    /// Remaining unlock delay after repeated failures.
    #[ts(type = "number | null")]
    pub retry_after_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, Default)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Theme {
    Light,
    Dark,
    #[default]
    System,
}

/// Languages in the required order. Only those marked available in the
/// frontend can be selected until Phase 7.
pub const SUPPORTED_LANGUAGES: &[&str] = &["en", "es", "ca", "gl", "eu", "fr", "it", "pt"];

/// Preferences readable before unlocking (to render the unlock screen).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Prefs {
    pub theme: Theme,
    /// `null` until the user picks one: the frontend then uses the system language.
    pub language: Option<String>,
    pub sidebar_collapsed: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            language: None,
            sidebar_collapsed: false,
        }
    }
}

impl Prefs {
    pub fn validate(&self) -> AppResult<()> {
        if let Some(lang) = &self.language
            && !SUPPORTED_LANGUAGES.contains(&lang.as_str())
        {
            return Err(AppError::invalid("language", "unsupported"));
        }
        Ok(())
    }
}

/// Settings stored in the encrypted database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct AppSettings {
    /// Minutes of inactivity before locking; 0 disables auto-lock.
    pub auto_lock_minutes: u32,
    /// Keep SSH sessions alive while locked (Q-03: yes by default).
    pub keep_sessions_on_lock: bool,
    /// Days of activity history to keep; 0 keeps everything.
    pub history_retention_days: u32,
    /// Transfers running at the same time (1–8).
    pub transfers_max_parallel: u32,
    /// Retry up to 3 times after a lost connection.
    pub transfers_auto_retry: bool,
    /// Seconds between monitor samples (2–60, RF-MON-02).
    pub monitor_interval_seconds: u32,
    /// Record typed command lines (approximate, encrypted; RF-TERM-10).
    pub command_history_enabled: bool,
    /// Days of command history to keep (1–365).
    pub command_history_retention_days: u32,
    /// Terminal preferences (RF-TERM-09, RF-CFG-03).
    pub terminal_font: TerminalFont,
    pub terminal_font_size: u32,
    pub terminal_scrollback: u32,
    pub terminal_cursor: CursorStyle,
    pub terminal_cursor_blink: bool,
    pub terminal_theme: TerminalTheme,
    /// Desktop notifications (RF-CFG-07), shown when the window is not
    /// focused.
    pub notify_transfers: bool,
    pub notify_disconnects: bool,
    /// Dashboard cards in order, each shown or hidden (RF-DASH-02).
    pub dashboard_layout: Vec<DashboardCardPref>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TerminalFont {
    /// JetBrains Mono, shipped with the application.
    JetbrainsMono,
    /// The system's monospace font.
    SystemMonospace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CursorStyle {
    Block,
    Bar,
    Underline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TerminalTheme {
    /// Follows the application theme.
    Auto,
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DashboardCard {
    Status,
    QuickActions,
    Stats,
    ActiveSessions,
    Favorites,
    RecentConnections,
    Transfers,
    RecentErrors,
    RecentActivity,
}

impl DashboardCard {
    pub const ALL: [DashboardCard; 9] = [
        DashboardCard::Status,
        DashboardCard::QuickActions,
        DashboardCard::Stats,
        DashboardCard::ActiveSessions,
        DashboardCard::Favorites,
        DashboardCard::RecentConnections,
        DashboardCard::Transfers,
        DashboardCard::RecentErrors,
        DashboardCard::RecentActivity,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DashboardCardPref {
    pub card: DashboardCard,
    pub visible: bool,
}

/// Every card once, in the given order, then any missing ones (visible).
pub fn normalize_layout(layout: &[DashboardCardPref]) -> Vec<DashboardCardPref> {
    let mut out: Vec<DashboardCardPref> = vec![];
    for p in layout {
        if !out.iter().any(|o| o.card == p.card) {
            out.push(*p);
        }
    }
    for c in DashboardCard::ALL {
        if !out.iter().any(|o| o.card == c) {
            out.push(DashboardCardPref {
                card: c,
                visible: true,
            });
        }
    }
    out
}

pub const SCROLLBACK_CHOICES: &[u32] = &[1000, 5000, 10_000, 50_000];

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            auto_lock_minutes: 10,
            keep_sessions_on_lock: true,
            history_retention_days: 180,
            transfers_max_parallel: 3,
            transfers_auto_retry: true,
            monitor_interval_seconds: 5,
            command_history_enabled: false,
            command_history_retention_days: 30,
            terminal_font: TerminalFont::JetbrainsMono,
            terminal_font_size: 14,
            terminal_scrollback: 5000,
            terminal_cursor: CursorStyle::Block,
            terminal_cursor_blink: true,
            terminal_theme: TerminalTheme::Auto,
            notify_transfers: true,
            notify_disconnects: true,
            dashboard_layout: normalize_layout(&[]),
        }
    }
}

pub const AUTO_LOCK_CHOICES: &[u32] = &[0, 1, 5, 10, 15, 30, 60, 120];

impl AppSettings {
    pub fn validate(&self) -> AppResult<()> {
        if !AUTO_LOCK_CHOICES.contains(&self.auto_lock_minutes) {
            return Err(AppError::invalid("autoLockMinutes", "out_of_range"));
        }
        if self.history_retention_days != 0 && !(30..=3650).contains(&self.history_retention_days) {
            return Err(AppError::invalid("historyRetentionDays", "out_of_range"));
        }
        if !(1..=8).contains(&self.transfers_max_parallel) {
            return Err(AppError::invalid("transfersMaxParallel", "out_of_range"));
        }
        if !(crate::services::monitor::MONITOR_INTERVAL_MIN
            ..=crate::services::monitor::MONITOR_INTERVAL_MAX)
            .contains(&self.monitor_interval_seconds)
        {
            return Err(AppError::invalid("monitorIntervalSeconds", "out_of_range"));
        }
        if !(1..=365).contains(&self.command_history_retention_days) {
            return Err(AppError::invalid(
                "commandHistoryRetentionDays",
                "out_of_range",
            ));
        }
        Ok(())
    }

    pub(crate) fn to_entries(&self) -> Vec<(&'static str, serde_json::Value)> {
        vec![
            ("security.autoLockMinutes", self.auto_lock_minutes.into()),
            (
                "security.keepSessionsOnLock",
                self.keep_sessions_on_lock.into(),
            ),
            ("history.retentionDays", self.history_retention_days.into()),
            ("transfers.maxParallel", self.transfers_max_parallel.into()),
            ("transfers.autoRetry", self.transfers_auto_retry.into()),
            (
                "monitor.intervalSeconds",
                self.monitor_interval_seconds.into(),
            ),
            (
                "history.commandsEnabled",
                self.command_history_enabled.into(),
            ),
            (
                "history.commandsRetentionDays",
                self.command_history_retention_days.into(),
            ),
            ("terminal.font", json(&self.terminal_font)),
            ("terminal.fontSize", self.terminal_font_size.into()),
            ("terminal.scrollback", self.terminal_scrollback.into()),
            ("terminal.cursor", json(&self.terminal_cursor)),
            ("terminal.cursorBlink", self.terminal_cursor_blink.into()),
            ("terminal.theme", json(&self.terminal_theme)),
            ("notifications.transfers", self.notify_transfers.into()),
            ("notifications.disconnects", self.notify_disconnects.into()),
            ("dashboard.layout", json(&self.dashboard_layout)),
        ]
    }

    pub(crate) fn from_map(map: &serde_json::Map<String, serde_json::Value>) -> Self {
        let d = Self::default();
        let num = |k: &str, def: u32| {
            map.get(k)
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or(def)
        };
        let flag = |k: &str, def: bool| map.get(k).and_then(|v| v.as_bool()).unwrap_or(def);
        Self {
            auto_lock_minutes: num("security.autoLockMinutes", d.auto_lock_minutes),
            keep_sessions_on_lock: map
                .get("security.keepSessionsOnLock")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.keep_sessions_on_lock),
            history_retention_days: num("history.retentionDays", d.history_retention_days),
            transfers_max_parallel: num("transfers.maxParallel", d.transfers_max_parallel)
                .clamp(1, 8),
            transfers_auto_retry: map
                .get("transfers.autoRetry")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.transfers_auto_retry),
            monitor_interval_seconds: num("monitor.intervalSeconds", d.monitor_interval_seconds)
                .clamp(2, 60),
            command_history_enabled: map
                .get("history.commandsEnabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.command_history_enabled),
            command_history_retention_days: num(
                "history.commandsRetentionDays",
                d.command_history_retention_days,
            )
            .clamp(1, 365),
            terminal_font: parse(map, "terminal.font").unwrap_or(d.terminal_font),
            terminal_font_size: num("terminal.fontSize", d.terminal_font_size).clamp(10, 28),
            terminal_scrollback: Some(num("terminal.scrollback", d.terminal_scrollback))
                .filter(|v| SCROLLBACK_CHOICES.contains(v))
                .unwrap_or(d.terminal_scrollback),
            terminal_cursor: parse(map, "terminal.cursor").unwrap_or(d.terminal_cursor),
            terminal_cursor_blink: flag("terminal.cursorBlink", d.terminal_cursor_blink),
            terminal_theme: parse(map, "terminal.theme").unwrap_or(d.terminal_theme),
            notify_transfers: flag("notifications.transfers", d.notify_transfers),
            notify_disconnects: flag("notifications.disconnects", d.notify_disconnects),
            dashboard_layout: normalize_layout(
                &parse::<Vec<DashboardCardPref>>(map, "dashboard.layout").unwrap_or_default(),
            ),
        }
    }
}

fn json<T: Serialize>(v: &T) -> serde_json::Value {
    serde_json::to_value(v).unwrap_or(serde_json::Value::Null)
}

fn parse<T: serde::de::DeserializeOwned>(
    map: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<T> {
    map.get(key)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DashboardSummary {
    pub favorites: Vec<sshm_core::model::Connection>,
    pub recent_connections: Vec<sshm_core::model::Connection>,
    pub servers_total: u32,
    pub favorites_total: u32,
    pub active_sessions: u32,
    pub transfers_running: u32,
    pub recent_activity: Vec<ActivityEvent>,
    pub recent_errors: Vec<ActivityEvent>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub supported_languages: Vec<String>,
    pub auto_lock_choices: Vec<u32>,
}

#[derive(Debug, Clone, Copy, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LockReason {
    Manual,
    Inactivity,
    Reset,
}

/// Payload of the `sshm://locked` event.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LockedEvent {
    pub reason: LockReason,
}

pub const LOCKED_EVENT: &str = "sshm://locked";

// ----- Phase 3: connections and sessions --------------------------------

use sshm_core::model::{AuthMethod, Connection};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SessionState {
    Connecting,
    Connected,
    /// Lost without the user asking (network, server restart, keepalive).
    Disconnected,
    Failed,
    Closed,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SessionInfo {
    pub id: String,
    pub connection_id: String,
    pub label: String,
    pub state: SessionState,
    #[ts(type = "number")]
    pub started_at: i64,
    #[ts(type = "number | null")]
    pub connected_at: Option<i64>,
    pub auth_method: Option<AuthMethod>,
    pub host_key_fingerprint: Option<String>,
    pub error: Option<AppError>,
    /// Opened by a transfer or a bulk operation, not by «Connect»: the UI
    /// reports its result there instead of with a toast.
    pub background: bool,
}

pub const SESSION_EVENT: &str = "sshm://session";
pub const PROMPT_EVENT: &str = "sshm://prompt";
pub const PROMPT_CLOSED_EVENT: &str = "sshm://prompt-closed";
pub const PROGRESS_EVENT: &str = "sshm://connect-progress";

/// A question for the user raised during a connection.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PromptEvent {
    pub id: String,
    /// Session id or test attempt id that raised it.
    pub attempt_id: String,
    /// Connection the user is connecting to (the final target).
    pub connection_name: String,
    pub group_sensitive: bool,
    #[ts(
        type = "{ kind: \"hostKey\", hopLabel: string, host: string, port: number, keyType: string, fingerprint: string, otherTypesKnown: boolean } | { kind: \"password\", hopLabel: string, user: string, host: string, retry: boolean } | { kind: \"passphrase\", hopLabel: string, keyPath: string, retry: boolean } | { kind: \"keyboardInteractive\", hopLabel: string, user: string, host: string, name: string, instructions: string, prompts: { text: string, echo: boolean }[] }"
    )]
    pub prompt: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PromptClosedEvent {
    pub id: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProgressEvent {
    pub attempt_id: String,
    pub hop: String,
    #[ts(
        type = "\"resolve\" | \"knock\" | \"tcp\" | \"jump\" | \"host_key\" | \"auth\" | \"sftp\" | \"scp\""
    )]
    pub step: String,
    #[ts(type = "\"running\" | \"ok\" | \"failed\" | \"unavailable\"")]
    pub status: String,
    /// Port knocking only: attempt number and total (never the ports).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub attempt: Option<[u32; 2]>,
}

/// Manual port-knocking test from the connection form. The host and
/// sequence come from the form so an unsaved connection can be tested.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KnockTestInput {
    pub host: String,
    pub port: u16,
    pub knocking: sshm_core::model::PortKnocking,
    /// Shown in the activity log (never the ports).
    #[ts(optional)]
    pub connection_label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum KnockTestResult {
    /// The SSH port accepted a TCP connection after the sequence. It does
    /// not prove that SSH itself works.
    PortOpen,
    PortClosed,
    HostNotFound,
    SendFailed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KnockTestReport {
    pub result: KnockTestResult,
    pub attempts: u32,
    pub duration_ms: i64,
}

/// Result of port knocking during one connection attempt (ADR-48).
/// Never holds the sequence itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnockOutcome {
    pub ok: bool,
    pub attempts: u32,
    pub steps: usize,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TestReport {
    pub steps: Vec<ProgressEvent>,
    pub success: bool,
    pub sftp_available: Option<bool>,
    pub scp_available: Option<bool>,
    pub host_key_fingerprint: Option<String>,
    pub auth_method: Option<AuthMethod>,
    pub error: Option<AppError>,
    #[ts(type = "number")]
    pub duration_ms: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KnownHostEntry {
    #[ts(type = "\"system\" | \"user\" | \"app\"")]
    pub source: String,
    pub path: String,
    pub line: u32,
    pub host: String,
    pub hashed: bool,
    pub marker: bool,
    pub key_type: String,
    pub fingerprint: String,
    pub removable: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AgentStatus {
    pub available: bool,
    pub identities: u32,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImportCandidateView {
    pub candidate: ImportCandidate,
    /// An existing connection already points to the same user@host:port.
    pub already_exists: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImportPreviewView {
    pub config_path: String,
    pub found: bool,
    pub candidates: Vec<ImportCandidateView>,
    pub warnings: Vec<ImportWarning>,
    pub files_read: Vec<String>,
}

/// Mirror of `sshm_ssh::config_import::ImportCandidate` for TypeScript.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImportCandidate {
    pub alias: String,
    pub host_name: String,
    pub port: u16,
    pub user: Option<String>,
    pub identity_file: Option<String>,
    pub proxy_jump: Option<String>,
    pub keepalive_seconds: Option<u32>,
    pub connect_timeout_seconds: Option<u32>,
    pub compression: bool,
    pub forward_agent: bool,
    pub defined_at: String,
    pub warnings: Vec<ImportWarning>,
}

/// `ImportWarning` shape for TypeScript (mirrors sshm-ssh).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[ts(export)]
pub enum ImportWarning {
    Unsupported { directive: String, location: String },
    MatchIgnored { location: String },
    ProxyUnsupported { value: String },
    ExtraIdentityFiles { count: u32 },
    UnexpandedToken { value: String },
    InvalidValue { directive: String, value: String },
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImportSkipped {
    pub alias: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImportResult {
    pub created: Vec<Connection>,
    pub skipped: Vec<ImportSkipped>,
    /// Aliases whose ProxyJump could not be linked to a saved connection.
    pub unresolved_jumps: Vec<String>,
}

// ----- terminals (Phase 4) -------------------------------------------------

pub const TERMINAL_EVENT: &str = "sshm://terminal";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TerminalState {
    /// The remote shell is running.
    Running,
    /// The remote shell ended (see `exit_code` / `exit_signal`).
    Exited,
    /// The connection ended without the shell exiting.
    Disconnected,
    /// Closed by the user; the id is no longer valid.
    Closed,
}

/// A remote shell on a PTY, bound to one session (and so one server).
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TerminalInfo {
    pub id: String,
    pub session_id: String,
    pub connection_id: String,
    /// `name (user@host:port)` of the server: always shown in the header.
    pub label: String,
    /// Tab name chosen by the user (`None`: the server name is used).
    pub title: Option<String>,
    pub state: TerminalState,
    pub exit_code: Option<u32>,
    pub exit_signal: Option<String>,
    #[ts(type = "number")]
    pub opened_at: i64,
    pub cols: u32,
    pub rows: u32,
}

/// Answer to `terminal_attach`: output arrives on the channel as raw bytes,
/// starting with a replay of the buffered output.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TerminalAttach {
    /// Echo it in `terminal_ack` so acknowledgements of an older attachment
    /// are ignored.
    pub generation: u32,
    /// Bytes replayed first (the buffered output).
    #[ts(type = "number")]
    pub replay_bytes: u64,
    /// True if older output was discarded (the replay starts mid-stream).
    pub truncated: bool,
}

// ----- files and transfers (Phase 5a) ----------------------------------------

pub const TRANSFER_EVENT: &str = "sshm://transfer";

/// The remote panel is ready on a session.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RemoteOpened {
    pub session_id: String,
    /// `scp`: the server has no SFTP; files cannot be listed (SCP-only mode).
    pub protocol: sshm_core::model::TransferProtocol,
    pub connection_id: String,
    pub label: String,
    /// Login directory.
    pub home: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TransferState {
    Queued,
    Running,
    /// Waiting for a conflict decision (see `conflict`).
    WaitingConflict,
    /// The connection was lost: waiting to try again (`nextRetryAt`).
    Retrying,
    Completed,
    /// Finished with skipped-by-error, failed or excluded items.
    Partial,
    Failed,
    Cancelled,
    /// The application closed while it was running (RF-FT-14).
    Interrupted,
}

impl TransferState {
    pub fn is_finished(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Partial | Self::Failed | Self::Cancelled | Self::Interrupted
        )
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PendingConflict {
    pub id: String,
    pub conflict: sshm_transfer::model::Conflict,
}

/// Item counts of a finished transfer.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TransferCounts {
    pub done: u32,
    pub skipped: u32,
    pub excluded: u32,
    pub failed: u32,
    pub cancelled: u32,
}

/// One transfer of the queue (one selection, one direction, one server).
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TransferInfo {
    pub id: String,
    pub session_id: String,
    pub connection_id: String,
    /// Server label, shown with every transfer (UI_UX §3.7).
    pub label: String,
    pub direction: sshm_transfer::model::Direction,
    pub protocol: sshm_core::model::TransferProtocol,
    /// Names of the selected items.
    pub names: Vec<String>,
    pub source_dir: String,
    pub destination: String,
    pub state: TransferState,
    pub conflict: Option<PendingConflict>,
    #[ts(type = "number")]
    pub total_bytes: u64,
    #[ts(type = "number")]
    pub done_bytes: u64,
    pub total_files: u32,
    pub done_files: u32,
    /// Item being copied.
    pub current: Option<String>,
    /// Bytes per second (smoothed); `null` until measurable.
    #[ts(type = "number | null")]
    pub speed: Option<u64>,
    /// Estimated milliseconds left, when calculable.
    #[ts(type = "number | null")]
    pub eta_ms: Option<u64>,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number | null")]
    pub finished_at: Option<i64>,
    pub counts: TransferCounts,
    /// Error that stopped the whole transfer (planning, connection).
    pub error: Option<AppError>,
    /// This transfer retries failed items of another one.
    pub retry_of: Option<String>,
    /// Current attempt (automatic retries after a lost connection).
    pub attempt: u32,
    pub max_attempts: u32,
    #[ts(type = "number | null")]
    pub next_retry_at: Option<i64>,
    /// Part of a bulk transfer (Phase 9).
    pub bulk_id: Option<String>,
    /// Answer given to every name conflict without asking.
    pub conflict_policy: ConflictPolicy,
    /// The protocol was chosen explicitly: no automatic SFTP→SCP fallback.
    pub protocol_fixed: bool,
    /// Uploads of bulk operations: create the remote destination folder
    /// (`mkdir -p`) before copying.
    pub create_destination: bool,
}

/// How name conflicts are answered (bulk transfers fix one for all).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ConflictPolicy {
    /// Ask in a dialog for each conflict (single transfers).
    #[default]
    Ask,
    Overwrite,
    Skip,
    Rename,
}

// ----- bulk operations (Phase 9, ADR-49) -----------------------------------

/// Whole-run changes (state of an item, new run, end of a run).
pub const BULK_EVENT: &str = "sshm://bulk";
/// Command output chunks, flushed every 200 ms per run.
pub const BULK_OUTPUT_EVENT: &str = "sshm://bulk-output";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum BulkKind {
    Command,
    Upload,
    Download,
}

/// State of one server in a bulk run. For transfers the UI derives the
/// live state from the server's transfers; this one covers the steps
/// before they exist (validation, folder creation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum BulkItemState {
    Pending,
    Connecting,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl BulkItemState {
    pub fn is_finished(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkItem {
    pub connection_id: String,
    /// `name (user@host:port)`, as everywhere else.
    pub label: String,
    pub state: BulkItemState,
    pub exit_code: Option<u32>,
    pub exit_signal: Option<String>,
    pub stdout: String,
    pub stderr: String,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    pub timed_out: bool,
    pub error: Option<AppError>,
    #[ts(type = "number | null")]
    pub started_at: Option<i64>,
    #[ts(type = "number | null")]
    pub finished_at: Option<i64>,
    /// Transfers queued for this server (upload/download runs).
    pub transfer_ids: Vec<String>,
    /// Remote folder (upload) or local folder (download) for this server.
    pub destination: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkRun {
    pub id: String,
    pub kind: BulkKind,
    /// The exact command (command runs). Kept in memory only.
    pub command: Option<String>,
    /// Paths sent or fetched (transfer runs).
    pub sources: Vec<String>,
    pub protocol: Option<sshm_core::model::TransferProtocol>,
    pub conflict_policy: Option<ConflictPolicy>,
    pub concurrency: u32,
    pub timeout_secs: u32,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number | null")]
    pub finished_at: Option<i64>,
    pub cancelled: bool,
    /// The run whose failed servers this one repeats.
    pub retry_of: Option<String>,
    pub items: Vec<BulkItem>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkOutputEvent {
    pub run_id: String,
    pub connection_id: String,
    #[ts(type = "\"stdout\" | \"stderr\"")]
    pub stream: String,
    /// Length of the stream before this chunk, in UTF-16 units (what the
    /// UI's strings count): lets it skip text it already has from a run
    /// snapshot.
    pub offset: u32,
    pub data: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkCommandInput {
    pub connection_ids: Vec<String>,
    pub command: String,
    pub concurrency: u32,
    pub timeout_secs: u32,
    /// Number of servers typed by the user; required when the command
    /// looks destructive or privileged, or a target is sensitive or root.
    #[ts(optional)]
    pub confirm_count: Option<u32>,
    #[ts(optional)]
    pub retry_of: Option<String>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkUploadInput {
    pub connection_ids: Vec<String>,
    /// Local absolute paths (files or folders).
    pub sources: Vec<String>,
    /// Common remote destination folder.
    pub destination: String,
    /// Per-server remote destination, by connection id.
    #[ts(optional)]
    pub overrides: Option<std::collections::HashMap<String, String>>,
    pub protocol: sshm_core::model::TransferProtocol,
    pub conflict_policy: ConflictPolicy,
    #[ts(optional)]
    pub confirm_count: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkDownloadInput {
    pub connection_ids: Vec<String>,
    /// Remote absolute paths, the same on every server.
    pub sources: Vec<String>,
    /// Local folder; each server gets its own subfolder in it.
    pub local_base: String,
    pub protocol: sshm_core::model::TransferProtocol,
    pub conflict_policy: ConflictPolicy,
    #[ts(optional)]
    pub confirm_count: Option<u32>,
}

/// What the confirmation dialog must show before a bulk command runs.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkCommandCheck {
    pub destructive: bool,
    pub privileged: bool,
    /// Looks like it carries a secret: not stored in the command history.
    pub secret: bool,
}
