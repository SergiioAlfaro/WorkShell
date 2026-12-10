//! History & Activity (RF-HIST): search, detail, clearing, retention and
//! export; plus the optional, encrypted command history (RF-TERM-10).

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use sshm_core::activity::{
    ActivityCategory, ActivityEvent, ActivityPage, ActivityQuery, ClearScope, Outcome, Severity,
    is_forbidden,
};
use sshm_core::{AppError, AppResult, ErrorCode, ids, time};
use sshm_storage::repo;
use sshm_storage::repo::commands::CommandRow;
use ts_rs::TS;

use crate::state::AppState;

/// Longest search text accepted.
const MAX_SEARCH: usize = 200;
/// Longest command line kept.
pub(crate) const MAX_COMMAND: usize = 4096;
/// Most command lines decrypted for one view or export.
const MAX_COMMANDS_READ: u32 = 5000;
/// Encryption kind of command lines (bound into the associated data).
const COMMAND_KIND: &str = "command";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ExportFormat {
    Csv,
    Json,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExportResult {
    pub path: String,
    pub events: u32,
    /// Command lines included (only when asked for explicitly).
    pub commands: u32,
}

/// One line of the command history, decrypted for the view.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CommandEntry {
    pub id: String,
    #[ts(type = "number")]
    pub recorded_at: i64,
    pub server: String,
    pub session_id: Option<String>,
    pub command: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CommandHistory {
    pub enabled: bool,
    /// Lines stored (all servers).
    pub stored: u32,
    pub entries: Vec<CommandEntry>,
}

fn validate(q: &ActivityQuery) -> AppResult<()> {
    if q.text.chars().count() > MAX_SEARCH {
        return Err(AppError::invalid("text", "too_long"));
    }
    if q.server.as_ref().is_some_and(|s| s.len() > 512) {
        return Err(AppError::invalid("server", "too_long"));
    }
    if let (Some(a), Some(b)) = (q.from, q.to)
        && a > b
    {
        return Err(AppError::invalid("from", "after_to"));
    }
    Ok(())
}

/// Details without any key that could carry a secret (defence in depth:
/// events are already sanitised when recorded).
fn safe_details(e: &ActivityEvent) -> serde_json::Map<String, serde_json::Value> {
    e.details
        .iter()
        .filter(|(k, _)| !is_forbidden(k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn iso(ms: i64) -> String {
    // RFC 3339 in UTC without a date library: civil-from-days.
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        sod / 3600,
        sod / 60 % 60,
        sod % 60
    )
}

/// A CSV field: quoted when needed, and neutralised if a spreadsheet would
/// read it as a formula (OWASP CSV injection).
fn csv_field(s: &str) -> String {
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_owned()
    };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

fn enum_text<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

const CSV_HEADER: &str = "occurred_at,category,action,severity,outcome,server,duration_ms,session_id,transfer_id,details\n";

fn csv_row(e: &ActivityEvent) -> String {
    let fields = [
        iso(e.occurred_at),
        enum_text(&e.category),
        e.action.clone(),
        enum_text(&e.severity),
        enum_text(&e.outcome),
        e.connection_label.clone().unwrap_or_default(),
        e.duration_ms.map(|d| d.to_string()).unwrap_or_default(),
        e.session_id.clone().unwrap_or_default(),
        e.transfer_id.clone().unwrap_or_default(),
        serde_json::Value::Object(safe_details(e)).to_string(),
    ];
    let mut line = fields
        .iter()
        .map(|f| csv_field(f))
        .collect::<Vec<_>>()
        .join(",");
    line.push('\n');
    line
}

fn json_event(e: &ActivityEvent) -> serde_json::Value {
    serde_json::json!({
        "occurredAt": iso(e.occurred_at),
        "category": e.category,
        "action": e.action,
        "severity": e.severity,
        "outcome": e.outcome,
        "server": e.connection_label,
        "durationMs": e.duration_ms,
        "sessionId": e.session_id,
        "transferId": e.transfer_id,
        "details": safe_details(e),
    })
}

/// Writes a new private (0600) file, replacing one the user chose to
/// overwrite.
fn write_private(path: &Path, data: &[u8]) -> AppResult<()> {
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| export_err(&e))?;
    f.write_all(data)
        .and_then(|_| f.sync_all())
        .map_err(|e| export_err(&e))
}

fn export_err(e: &std::io::Error) -> AppError {
    tracing::warn!(kind = ?e.kind(), "export failed");
    AppError::new(ErrorCode::ExportFailed)
}

impl AppState {
    pub async fn activity_query(&self, q: ActivityQuery) -> AppResult<ActivityPage> {
        let h = self.require_unlocked().await?;
        validate(&q)?;
        h.store.call(move |c| repo::activity::query(c, &q)).await
    }

    pub async fn activity_get(&self, id: &str) -> AppResult<ActivityEvent> {
        let h = self.require_unlocked().await?;
        if !ids::is_valid_id(id) {
            return Err(AppError::invalid("id", "invalid"));
        }
        let id = id.to_owned();
        h.store
            .call(move |c| repo::activity::get(c, &id))
            .await?
            .ok_or_else(|| AppError::new(ErrorCode::ActivityNotFound))
    }

    pub async fn activity_servers(&self) -> AppResult<Vec<String>> {
        let h = self.require_unlocked().await?;
        h.store.call(|c| repo::activity::servers(c)).await
    }

    /// Clears events (RF-HIST-04) and records that it happened.
    pub async fn activity_clear(&self, scope: ClearScope) -> AppResult<u32> {
        let h = self.require_unlocked().await?;
        if let ClearScope::Server { label } = &scope
            && (label.is_empty() || label.len() > 512)
        {
            return Err(AppError::invalid("label", "invalid"));
        }
        let kind = match &scope {
            ClearScope::All => "all",
            ClearScope::OlderThan { .. } => "older_than",
            ClearScope::Server { .. } => "server",
        };
        let s = scope.clone();
        let n = h.store.call(move |c| repo::activity::clear(c, &s)).await?;
        let mut ev = ActivityEvent::new(
            ActivityCategory::Security,
            "history_cleared",
            Severity::Info,
            Outcome::Success,
        )
        .detail("scope", kind)
        .detail("removed", n as u64);
        if let ClearScope::Server { label } = scope {
            ev.connection_label = Some(label);
        }
        self.record(ev).await;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    /// Writes the events matching `q` (and, only if asked, the command
    /// history) to `path` (RF-HIST-05).
    pub async fn activity_export_to(
        &self,
        path: PathBuf,
        format: ExportFormat,
        mut q: ActivityQuery,
        include_commands: bool,
    ) -> AppResult<ExportResult> {
        let h = self.require_unlocked().await?;
        validate(&q)?;
        if !path.is_absolute() {
            return Err(AppError::invalid("path", "not_absolute"));
        }
        q.offset = 0;
        let commands = if include_commands {
            self.command_entries(None, "").await?
        } else {
            vec![]
        };
        let (data, events) = h
            .store
            .call(move |c| {
                let mut out: Vec<u8> = vec![];
                let n = match format {
                    ExportFormat::Csv => {
                        out.extend_from_slice(CSV_HEADER.as_bytes());
                        repo::activity::for_each(c, &q, |e| {
                            out.extend_from_slice(csv_row(&e).as_bytes());
                            Ok(())
                        })?
                    }
                    ExportFormat::Json => {
                        let mut list = vec![];
                        let n = repo::activity::for_each(c, &q, |e| {
                            list.push(json_event(&e));
                            Ok(())
                        })?;
                        let doc = serde_json::json!({ "events": list });
                        out =
                            serde_json::to_vec(&doc).map_err(|e| AppError::internal("json", e))?;
                        n
                    }
                };
                Ok((out, n))
            })
            .await?;
        let data = match format {
            ExportFormat::Csv => {
                let mut data = data;
                for cmd in &commands {
                    let line = [
                        iso(cmd.recorded_at),
                        "command".into(),
                        "typed_command".into(),
                        "info".into(),
                        "success".into(),
                        cmd.server.clone(),
                        String::new(),
                        cmd.session_id.clone().unwrap_or_default(),
                        String::new(),
                        serde_json::json!({ "command": cmd.command, "approximate": true })
                            .to_string(),
                    ]
                    .iter()
                    .map(|f| csv_field(f))
                    .collect::<Vec<_>>()
                    .join(",");
                    data.extend_from_slice(line.as_bytes());
                    data.push(b'\n');
                }
                data
            }
            ExportFormat::Json => {
                let mut doc: serde_json::Value =
                    serde_json::from_slice(&data).map_err(|e| AppError::internal("json", e))?;
                doc["application"] = format!("WorkShell {}", env!("CARGO_PKG_VERSION")).into();
                doc["exportedAt"] = iso(time::now_ms()).into();
                if include_commands {
                    doc["commands"] = commands
                        .iter()
                        .map(|c| {
                            serde_json::json!({
                                "recordedAt": iso(c.recorded_at),
                                "server": c.server,
                                "sessionId": c.session_id,
                                "command": c.command,
                                "approximate": true,
                            })
                        })
                        .collect();
                }
                serde_json::to_vec_pretty(&doc).map_err(|e| AppError::internal("json", e))?
            }
        };
        let target = path.clone();
        tokio::task::spawn_blocking(move || write_private(&target, &data))
            .await
            .map_err(|e| AppError::internal("blocking task", e))??;
        let n_commands = commands.len() as u32;
        self.record(
            ActivityEvent::new(
                ActivityCategory::Security,
                "history_exported",
                Severity::Info,
                Outcome::Success,
            )
            .detail("format", enum_text(&format))
            .detail("events", events)
            .detail("commands_included", include_commands),
        )
        .await;
        Ok(ExportResult {
            path: path.to_string_lossy().into_owned(),
            events,
            commands: n_commands,
        })
    }

    // ----- retention ---------------------------------------------------

    /// Purges what is older than the configured limits (RF-HIST-04): at
    /// unlock, after changing the settings and every few hours.
    pub(crate) async fn apply_retention(&self) -> AppResult<usize> {
        let Ok(h) = self.require_unlocked().await else {
            return Ok(0);
        };
        let s = self.settings_snapshot().await;
        let now = time::now_ms();
        let events_cutoff = (s.history_retention_days > 0)
            .then(|| now - i64::from(s.history_retention_days) * 86_400_000);
        let commands_cutoff = now - i64::from(s.command_history_retention_days) * 86_400_000;
        let purged = h
            .store
            .call(move |c| {
                let mut n = repo::commands::purge_older_than(c, commands_cutoff)?;
                if let Some(cut) = events_cutoff {
                    n += repo::activity::purge_older_than(c, cut)?;
                    n += repo::history::purge_older_than(c, cut)?;
                }
                Ok(n)
            })
            .await?;
        if purged > 0 {
            tracing::info!(purged, "history retention applied");
        }
        Ok(purged)
    }

    // ----- command history ---------------------------------------------

    pub(crate) fn commands_enabled(&self) -> bool {
        self.record_commands.load(Ordering::SeqCst)
    }

    /// Stores one typed line, encrypted. Dropped if recording is off or the
    /// application is locked.
    pub(crate) async fn record_command(
        &self,
        connection_id: String,
        label: String,
        session_id: String,
        line: String,
    ) {
        if !self.commands_enabled() || line.trim().is_empty() {
            return;
        }
        let Ok(h) = self.require_unlocked().await else {
            return;
        };
        let line: String = line.chars().take(MAX_COMMAND).collect();
        let id = ids::new_id();
        let enc = h.keys.secrets().encrypt(&id, COMMAND_KIND, line.as_bytes());
        let row = CommandRow {
            id,
            connection_id: Some(connection_id),
            connection_label: label,
            session_id: Some(session_id),
            recorded_at: time::now_ms(),
            ciphertext: enc.ciphertext,
            nonce: enc.nonce,
        };
        // Checked again: recording may have been turned off meanwhile.
        if !self.commands_enabled() {
            return;
        }
        if let Err(e) = h.store.call(move |c| repo::commands::insert(c, &row)).await {
            tracing::warn!(code = ?e.code, "could not record a command line");
        }
    }

    async fn command_entries(
        &self,
        server: Option<String>,
        text: &str,
    ) -> AppResult<Vec<CommandEntry>> {
        let h = self.require_unlocked().await?;
        let rows = h
            .store
            .call(move |c| repo::commands::list(c, server.as_deref(), MAX_COMMANDS_READ))
            .await?;
        let needle = text.to_lowercase();
        let cipher = h.keys.secrets();
        Ok(rows
            .into_iter()
            .filter_map(|r| {
                let enc = sshm_vault::EncryptedSecret {
                    nonce: r.nonce,
                    ciphertext: r.ciphertext,
                };
                let plain = cipher.decrypt(&r.id, COMMAND_KIND, &enc)?;
                let command = String::from_utf8_lossy(&plain).into_owned();
                (needle.is_empty() || command.to_lowercase().contains(&needle)).then_some(
                    CommandEntry {
                        id: r.id,
                        recorded_at: r.recorded_at,
                        server: r.connection_label,
                        session_id: r.session_id,
                        command,
                    },
                )
            })
            .collect())
    }

    /// The command history, decrypted in memory and searched there (it has
    /// no text index because it is encrypted).
    pub async fn command_history(
        &self,
        server: Option<String>,
        text: String,
    ) -> AppResult<CommandHistory> {
        let h = self.require_unlocked().await?;
        if text.chars().count() > MAX_SEARCH {
            return Err(AppError::invalid("text", "too_long"));
        }
        let entries = self.command_entries(server, &text).await?;
        let stored = h.store.call(|c| repo::commands::count(c)).await?;
        Ok(CommandHistory {
            enabled: self.commands_enabled(),
            stored,
            entries,
        })
    }

    pub async fn command_history_clear(&self) -> AppResult<u32> {
        let h = self.require_unlocked().await?;
        let n = h.store.call(|c| repo::commands::delete_all(c)).await?;
        self.record(
            ActivityEvent::new(
                ActivityCategory::Security,
                "command_history_cleared",
                Severity::Info,
                Outcome::Success,
            )
            .detail("removed", n as u64),
        )
        .await;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }
}

/// Background task: applies the retention limits every six hours.
pub async fn retention_watcher(state: std::sync::Arc<AppState>) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(6 * 3600)).await;
        if let Err(e) = state.apply_retention().await {
            tracing::warn!(code = ?e.code, "retention failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_dates() {
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(1_733_779_200_123), "2024-12-09T21:20:00.123Z");
        assert_eq!(iso(951_782_400_000), "2000-02-29T00:00:00.000Z");
    }

    #[test]
    fn csv_quoting_and_formula_guard() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("=cmd|' /C calc'!A0"), "'=cmd|' /C calc'!A0");
        assert_eq!(csv_field("@SUM(1)"), "'@SUM(1)");
        assert_eq!(csv_field("line\nbreak"), "\"line\nbreak\"");
    }
}
