//! Repositories: plain functions over a connection, run inside
//! [`crate::Store::call`].

use rusqlite::{Connection, OptionalExtension, params};
use sshm_core::activity::{
    ActivityCategory, ActivityEvent, ActivityPage, ActivityQuery, ActivitySortColumn, ClearScope,
    Outcome, Severity,
};
use sshm_core::{AppError, AppResult};

fn db_err(e: rusqlite::Error) -> AppError {
    crate::StorageError::from(e).into()
}

fn enum_str<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn enum_from<T: serde::de::DeserializeOwned>(s: String) -> rusqlite::Result<T> {
    serde_json::from_value(serde_json::Value::String(s)).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

pub mod settings {
    use super::*;

    pub fn get_all(conn: &Connection) -> AppResult<serde_json::Map<String, serde_json::Value>> {
        let mut stmt = conn
            .prepare("SELECT key, value FROM settings")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(db_err)?;
        let mut map = serde_json::Map::new();
        for row in rows {
            let (k, v) = row.map_err(db_err)?;
            if let Ok(v) = serde_json::from_str(&v) {
                map.insert(k, v);
            }
        }
        Ok(map)
    }

    pub fn set(conn: &Connection, key: &str, value: &serde_json::Value, now: i64) -> AppResult<()> {
        conn.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value.to_string(), now],
        )
        .map_err(db_err)?;
        Ok(())
    }
}

pub mod activity {
    use super::*;

    pub fn insert(conn: &Connection, e: &ActivityEvent) -> AppResult<()> {
        conn.execute(
            "INSERT INTO activity_events (id, occurred_at, category, action, severity, outcome,
                connection_id, connection_label, session_id, transfer_id, duration_ms, details)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                e.id,
                e.occurred_at,
                enum_str(&e.category),
                e.action,
                enum_str(&e.severity),
                enum_str(&e.outcome),
                e.connection_id,
                e.connection_label,
                e.session_id,
                e.transfer_id,
                e.duration_ms,
                serde_json::Value::Object(e.details.clone()).to_string(),
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn insert_many(conn: &mut Connection, events: &[ActivityEvent]) -> AppResult<()> {
        let tx = conn.transaction().map_err(db_err)?;
        for e in events {
            insert(&tx, e)?;
        }
        tx.commit().map_err(db_err)
    }

    fn row_to_event(r: &rusqlite::Row<'_>) -> rusqlite::Result<ActivityEvent> {
        let details: String = r.get(11)?;
        Ok(ActivityEvent {
            id: r.get(0)?,
            occurred_at: r.get(1)?,
            category: enum_from::<ActivityCategory>(r.get(2)?)?,
            action: r.get(3)?,
            severity: enum_from::<Severity>(r.get(4)?)?,
            outcome: enum_from::<Outcome>(r.get(5)?)?,
            connection_id: r.get(6)?,
            connection_label: r.get(7)?,
            session_id: r.get(8)?,
            transfer_id: r.get(9)?,
            duration_ms: r.get(10)?,
            details: serde_json::from_str(&details).unwrap_or_default(),
        })
    }

    const COLUMNS: &str = "id, occurred_at, category, action, severity, outcome, connection_id,
        connection_label, session_id, transfer_id, duration_ms, details";

    pub fn recent(
        conn: &Connection,
        limit: u32,
        min_severity: Option<Severity>,
    ) -> AppResult<Vec<ActivityEvent>> {
        let filter = match min_severity {
            Some(Severity::Error) => "WHERE severity = 'error'",
            Some(Severity::Warning) => "WHERE severity IN ('warning', 'error')",
            _ => "",
        };
        let sql = format!(
            "SELECT {COLUMNS} FROM activity_events {filter} ORDER BY occurred_at DESC LIMIT ?1"
        );
        let mut stmt = conn.prepare(&sql).map_err(db_err)?;
        let rows = stmt.query_map([limit], row_to_event).map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    pub fn purge_older_than(conn: &Connection, cutoff_ms: i64) -> AppResult<usize> {
        conn.execute(
            "DELETE FROM activity_events WHERE occurred_at < ?1",
            [cutoff_ms],
        )
        .map_err(db_err)
    }

    /// Most words used in one search.
    pub const MAX_SEARCH_TERMS: usize = 8;
    /// Default and largest page.
    pub const DEFAULT_PAGE: u32 = 100;
    pub const MAX_PAGE: u32 = 500;

    /// FTS5 query from free text: every word must match as a prefix. Words
    /// are quoted, so nothing typed is interpreted as FTS syntax.
    pub fn fts_query(text: &str) -> Option<String> {
        let terms: Vec<String> = text
            .split_whitespace()
            .filter(|w| w.chars().any(char::is_alphanumeric))
            .take(MAX_SEARCH_TERMS)
            .map(|w| {
                let w: String = w.chars().take(64).collect();
                format!("\"{}\"*", w.replace('"', "\"\""))
            })
            .collect();
        (!terms.is_empty()).then(|| terms.join(" "))
    }

    fn filters(q: &ActivityQuery) -> (String, Vec<rusqlite::types::Value>) {
        filters_with(q, false)
    }

    /// `use_hits`: the text match is already in the temporary table `activity_hits`.
    fn filters_with(q: &ActivityQuery, use_hits: bool) -> (String, Vec<rusqlite::types::Value>) {
        use rusqlite::types::Value;
        let mut w: Vec<String> = vec![];
        let mut args: Vec<Value> = vec![];
        if use_hits {
            w.push("rowid IN (SELECT id FROM activity_hits)".into());
        } else if let Some(fts) = fts_query(&q.text) {
            w.push("rowid IN (SELECT rowid FROM activity_fts WHERE activity_fts MATCH ?)".into());
            args.push(Value::Text(fts));
        }
        if !q.categories.is_empty() {
            w.push(format!(
                "category IN ({})",
                vec!["?"; q.categories.len()].join(",")
            ));
            args.extend(q.categories.iter().map(|c| Value::Text(enum_str(c))));
        }
        if !q.outcomes.is_empty() {
            w.push(format!(
                "outcome IN ({})",
                vec!["?"; q.outcomes.len()].join(",")
            ));
            args.extend(q.outcomes.iter().map(|c| Value::Text(enum_str(c))));
        }
        if let Some(label) = &q.server {
            w.push("connection_label = ?".into());
            args.push(Value::Text(label.clone()));
        }
        if let Some(from) = q.from {
            w.push("occurred_at >= ?".into());
            args.push(Value::Integer(from));
        }
        if let Some(to) = q.to {
            w.push("occurred_at <= ?".into());
            args.push(Value::Integer(to));
        }
        let clause = if w.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", w.join(" AND "))
        };
        (clause, args)
    }

    /// One page of the History view and the number of matching events.
    pub fn query(conn: &Connection, q: &ActivityQuery) -> AppResult<ActivityPage> {
        // The full-text match is evaluated once into a temporary table (kept
        // in memory) and reused by the count and the page, instead of twice.
        let hits = fts_query(&q.text);
        if let Some(fts) = &hits {
            conn.execute_batch(
                "PRAGMA temp_store = MEMORY;
                 CREATE TEMP TABLE IF NOT EXISTS activity_hits(id INTEGER PRIMARY KEY);
                 DELETE FROM activity_hits;",
            )
            .map_err(db_err)?;
            conn.execute(
                "INSERT INTO activity_hits SELECT rowid FROM activity_fts WHERE activity_fts MATCH ?",
                [fts],
            )
            .map_err(db_err)?;
        }
        let (clause, args) = filters_with(q, hits.is_some());
        let only_text = hits.is_some()
            && q.categories.is_empty()
            && q.outcomes.is_empty()
            && q.server.is_none()
            && q.from.is_none()
            && q.to.is_none();
        // With nothing but a text search the count is the number of hits
        // (every FTS row has its event: both are kept in step by triggers).
        let count_sql = if only_text {
            "SELECT count(*) FROM activity_hits".to_string()
        } else {
            format!("SELECT count(*) FROM activity_events {clause}")
        };
        let total: i64 = conn
            .query_row(&count_sql, rusqlite::params_from_iter(args.iter()), |r| {
                r.get(0)
            })
            .map_err(db_err)?;
        let dir = if q.ascending { "ASC" } else { "DESC" };
        let column = match q.sort {
            ActivitySortColumn::OccurredAt => "occurred_at",
            ActivitySortColumn::Category => "category",
            ActivitySortColumn::Action => "action",
            ActivitySortColumn::Server => "connection_label",
            ActivitySortColumn::Outcome => "outcome",
            ActivitySortColumn::Duration => "duration_ms",
        };
        let order = if q.sort == ActivitySortColumn::OccurredAt {
            format!("occurred_at {dir}, id {dir}")
        } else {
            format!("{column} {dir}, occurred_at DESC, id DESC")
        };
        let limit = match q.limit {
            0 => DEFAULT_PAGE,
            n => n.min(MAX_PAGE),
        };
        let sql = format!(
            "SELECT {COLUMNS} FROM activity_events {clause} ORDER BY {order} LIMIT {limit} OFFSET {}",
            q.offset
        );
        let mut stmt = conn.prepare(&sql).map_err(db_err)?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(args.iter()), row_to_event)
            .map_err(db_err)?;
        Ok(ActivityPage {
            total: u32::try_from(total).unwrap_or(u32::MAX),
            events: rows.collect::<Result<_, _>>().map_err(db_err)?,
        })
    }

    /// Every matching event, newest first, in batches (export).
    pub fn for_each(
        conn: &Connection,
        q: &ActivityQuery,
        mut f: impl FnMut(ActivityEvent) -> AppResult<()>,
    ) -> AppResult<u32> {
        let (clause, args) = filters(q);
        let sql = format!(
            "SELECT {COLUMNS} FROM activity_events {clause} ORDER BY occurred_at DESC, id DESC"
        );
        let mut stmt = conn.prepare(&sql).map_err(db_err)?;
        let mut rows = stmt
            .query(rusqlite::params_from_iter(args.iter()))
            .map_err(db_err)?;
        let mut n = 0u32;
        while let Some(r) = rows.next().map_err(db_err)? {
            f(row_to_event(r).map_err(db_err)?)?;
            n += 1;
        }
        Ok(n)
    }

    pub fn get(conn: &Connection, id: &str) -> AppResult<Option<ActivityEvent>> {
        conn.query_row(
            &format!("SELECT {COLUMNS} FROM activity_events WHERE id = ?1"),
            [id],
            row_to_event,
        )
        .optional()
        .map_err(db_err)
    }

    /// Server labels that appear in the history (filter choices).
    pub fn servers(conn: &Connection) -> AppResult<Vec<String>> {
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT connection_label FROM activity_events
                 WHERE connection_label IS NOT NULL ORDER BY connection_label COLLATE NOCASE LIMIT 1000",
            )
            .map_err(db_err)?;
        let rows = stmt.query_map([], |r| r.get(0)).map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    /// Clears events (and the matching per-server session history).
    pub fn clear(conn: &mut Connection, scope: &ClearScope) -> AppResult<usize> {
        let tx = conn.transaction().map_err(db_err)?;
        let n = match scope {
            ClearScope::All => {
                tx.execute("DELETE FROM session_history", [])
                    .map_err(db_err)?;
                tx.execute("DELETE FROM activity_events", [])
                    .map_err(db_err)?
            }
            ClearScope::OlderThan { before } => {
                tx.execute(
                    "DELETE FROM session_history WHERE started_at < ?1",
                    [before],
                )
                .map_err(db_err)?;
                tx.execute(
                    "DELETE FROM activity_events WHERE occurred_at < ?1",
                    [before],
                )
                .map_err(db_err)?
            }
            ClearScope::Server { label } => {
                tx.execute(
                    "DELETE FROM session_history WHERE connection_label = ?1",
                    [label],
                )
                .map_err(db_err)?;
                tx.execute(
                    "DELETE FROM activity_events WHERE connection_label = ?1",
                    [label],
                )
                .map_err(db_err)?
            }
        };
        tx.commit().map_err(db_err)?;
        Ok(n)
    }
}

/// Optional command history: each line encrypted with the DEK (RF-TERM-10).
pub mod commands {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct CommandRow {
        pub id: String,
        pub connection_id: Option<String>,
        pub connection_label: String,
        pub session_id: Option<String>,
        pub recorded_at: i64,
        pub ciphertext: Vec<u8>,
        pub nonce: Vec<u8>,
    }

    pub fn insert(conn: &Connection, r: &CommandRow) -> AppResult<()> {
        conn.execute(
            "INSERT INTO command_history (id, connection_id, connection_label, session_id, recorded_at, ciphertext, nonce)
             VALUES (?1, (SELECT id FROM connections WHERE id = ?2), ?3, ?4, ?5, ?6, ?7)",
            params![
                r.id,
                r.connection_id,
                r.connection_label,
                r.session_id,
                r.recorded_at,
                r.ciphertext,
                r.nonce
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Newest first; optionally one server only.
    pub fn list(conn: &Connection, label: Option<&str>, limit: u32) -> AppResult<Vec<CommandRow>> {
        let mut stmt = conn
            .prepare(
                "SELECT id, connection_id, connection_label, session_id, recorded_at, ciphertext, nonce
                 FROM command_history WHERE (?1 IS NULL OR connection_label = ?1)
                 ORDER BY recorded_at DESC, id DESC LIMIT ?2",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![label, limit], |r| {
                Ok(CommandRow {
                    id: r.get(0)?,
                    connection_id: r.get(1)?,
                    connection_label: r.get(2)?,
                    session_id: r.get(3)?,
                    recorded_at: r.get(4)?,
                    ciphertext: r.get(5)?,
                    nonce: r.get(6)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    pub fn count(conn: &Connection) -> AppResult<u32> {
        conn.query_row("SELECT count(*) FROM command_history", [], |r| r.get(0))
            .map_err(db_err)
    }

    pub fn delete_all(conn: &Connection) -> AppResult<usize> {
        conn.execute("DELETE FROM command_history", [])
            .map_err(db_err)
    }

    pub fn purge_older_than(conn: &Connection, cutoff_ms: i64) -> AppResult<usize> {
        conn.execute(
            "DELETE FROM command_history WHERE recorded_at < ?1",
            [cutoff_ms],
        )
        .map_err(db_err)
    }
}

pub mod secrets {
    use super::*;

    pub struct StoredSecret {
        pub kind: String,
        pub nonce: Vec<u8>,
        pub ciphertext: Vec<u8>,
        pub aad_version: i64,
    }

    pub fn put(conn: &Connection, id: &str, s: &StoredSecret, now: i64) -> AppResult<()> {
        conn.execute(
            "INSERT INTO secrets (id, kind, ciphertext, nonce, aad_version, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
             ON CONFLICT(id) DO UPDATE SET kind = excluded.kind, ciphertext = excluded.ciphertext,
                nonce = excluded.nonce, aad_version = excluded.aad_version, updated_at = excluded.updated_at",
            params![id, s.kind, s.ciphertext, s.nonce, s.aad_version, now],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn get(conn: &Connection, id: &str) -> AppResult<Option<StoredSecret>> {
        conn.query_row(
            "SELECT kind, nonce, ciphertext, aad_version FROM secrets WHERE id = ?1",
            [id],
            |r| {
                Ok(StoredSecret {
                    kind: r.get(0)?,
                    nonce: r.get(1)?,
                    ciphertext: r.get(2)?,
                    aad_version: r.get(3)?,
                })
            },
        )
        .optional()
        .map_err(db_err)
    }

    pub fn delete(conn: &Connection, id: &str) -> AppResult<bool> {
        Ok(conn
            .execute("DELETE FROM secrets WHERE id = ?1", [id])
            .map_err(db_err)?
            > 0)
    }
}

pub mod groups {
    use super::*;
    use sshm_core::model::Group;

    pub fn list(conn: &Connection) -> AppResult<Vec<Group>> {
        let mut stmt = conn
            .prepare(
                "SELECT g.id, g.name, g.description, g.color, g.is_sensitive, g.sort_order,
                        (SELECT count(*) FROM connections c WHERE c.group_id = g.id)
                 FROM groups g ORDER BY g.sort_order, g.name COLLATE NOCASE",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Group {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    description: r.get(2)?,
                    color: r.get(3)?,
                    is_sensitive: r.get(4)?,
                    sort_order: r.get(5)?,
                    connection_count: r.get(6)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    pub fn get(conn: &Connection, id: &str) -> AppResult<Option<Group>> {
        Ok(list(conn)?.into_iter().find(|g| g.id == id))
    }

    fn name_taken(e: &rusqlite::Error) -> bool {
        matches!(
            e.sqlite_error_code(),
            Some(rusqlite::ErrorCode::ConstraintViolation)
        )
    }

    pub fn insert(
        conn: &Connection,
        id: &str,
        input: &sshm_core::model::GroupInput,
        now: i64,
    ) -> AppResult<()> {
        let order: i64 = conn
            .query_row(
                "SELECT coalesce(max(sort_order), 0) + 1 FROM groups",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        conn.execute(
            "INSERT INTO groups (id, name, description, color, is_sensitive, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![id, input.name, input.description, input.color, input.is_sensitive, order, now],
        )
        .map_err(|e| if name_taken(&e) { AppError::new(sshm_core::ErrorCode::GroupNameTaken) } else { db_err(e) })?;
        Ok(())
    }

    pub fn update(
        conn: &Connection,
        id: &str,
        input: &sshm_core::model::GroupInput,
        now: i64,
    ) -> AppResult<bool> {
        let n = conn
            .execute(
                "UPDATE groups SET name = ?2, description = ?3, color = ?4, is_sensitive = ?5, updated_at = ?6 WHERE id = ?1",
                params![id, input.name, input.description, input.color, input.is_sensitive, now],
            )
            .map_err(|e| if name_taken(&e) { AppError::new(sshm_core::ErrorCode::GroupNameTaken) } else { db_err(e) })?;
        Ok(n > 0)
    }

    /// Deletes the group; its connections become ungrouped (never deleted).
    pub fn delete(conn: &Connection, id: &str) -> AppResult<bool> {
        Ok(conn
            .execute("DELETE FROM groups WHERE id = ?1", [id])
            .map_err(db_err)?
            > 0)
    }
}

pub mod connections {
    use super::*;
    use sshm_core::model::{
        AuthMethod, Connection as Conn, ConnectionInput, ConnectionOptions, PortKnocking,
        TransferProtocol,
    };

    const COLUMNS: &str =
        "id, name, host, port, username, description, group_id, auth_methods, key_path,
        password_secret_id, passphrase_secret_id, jump_connection_id, transfer_protocol, options,
        is_favorite, import_source, last_connected_at, created_at, updated_at, port_knocking";

    /// Connection plus the ids of its stored secrets (backend only).
    #[derive(Debug, Clone)]
    pub struct Row {
        pub connection: Conn,
        pub password_secret_id: Option<String>,
        pub passphrase_secret_id: Option<String>,
    }

    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
        let methods: String = r.get(7)?;
        let options: String = r.get(13)?;
        let password_secret_id: Option<String> = r.get(9)?;
        let passphrase_secret_id: Option<String> = r.get(10)?;
        Ok(Row {
            connection: Conn {
                id: r.get(0)?,
                name: r.get(1)?,
                host: r.get(2)?,
                port: r.get(3)?,
                username: r.get(4)?,
                description: r.get(5)?,
                group_id: r.get(6)?,
                auth_methods: serde_json::from_str::<Vec<AuthMethod>>(&methods).unwrap_or_default(),
                key_path: r.get(8)?,
                has_password: password_secret_id.is_some(),
                has_passphrase: passphrase_secret_id.is_some(),
                jump_connection_id: r.get(11)?,
                transfer_protocol: enum_from::<TransferProtocol>(r.get(12)?)?,
                options: serde_json::from_str::<ConnectionOptions>(&options).unwrap_or_default(),
                is_favorite: r.get(14)?,
                import_source: r.get(15)?,
                last_connected_at: r.get(16)?,
                created_at: r.get(17)?,
                updated_at: r.get(18)?,
                port_knocking: r
                    .get::<_, Option<String>>(19)?
                    .and_then(|j| serde_json::from_str::<PortKnocking>(&j).ok()),
            },
            password_secret_id,
            passphrase_secret_id,
        })
    }

    pub fn list(conn: &Connection) -> AppResult<Vec<Row>> {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {COLUMNS} FROM connections ORDER BY name COLLATE NOCASE"
            ))
            .map_err(db_err)?;
        let rows = stmt.query_map([], row).map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    pub fn get(conn: &Connection, id: &str) -> AppResult<Option<Row>> {
        conn.query_row(
            &format!("SELECT {COLUMNS} FROM connections WHERE id = ?1"),
            [id],
            row,
        )
        .optional()
        .map_err(db_err)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert(
        conn: &Connection,
        id: &str,
        input: &ConnectionInput,
        password_secret_id: Option<&str>,
        passphrase_secret_id: Option<&str>,
        import_source: Option<&str>,
        now: i64,
    ) -> AppResult<()> {
        conn.execute(
            "INSERT INTO connections (id, name, host, port, username, description, group_id, auth_methods, key_path,
                password_secret_id, passphrase_secret_id, jump_connection_id, transfer_protocol, options, is_favorite,
                import_source, created_at, updated_at, port_knocking)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?17, ?18)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, host = excluded.host, port = excluded.port,
                username = excluded.username, description = excluded.description, group_id = excluded.group_id,
                auth_methods = excluded.auth_methods, key_path = excluded.key_path,
                password_secret_id = excluded.password_secret_id, passphrase_secret_id = excluded.passphrase_secret_id,
                jump_connection_id = excluded.jump_connection_id, transfer_protocol = excluded.transfer_protocol,
                options = excluded.options, is_favorite = excluded.is_favorite, updated_at = excluded.updated_at,
                port_knocking = excluded.port_knocking",
            params![
                id,
                input.name,
                input.host,
                input.port,
                input.username,
                input.description,
                input.group_id,
                serde_json::to_string(&input.auth_methods).unwrap_or_else(|_| "[]".into()),
                input.key_path,
                password_secret_id,
                passphrase_secret_id,
                input.jump_connection_id,
                enum_str(&input.transfer_protocol),
                serde_json::to_string(&input.options).unwrap_or_else(|_| "{}".into()),
                input.is_favorite,
                import_source,
                now,
                input
                    .port_knocking
                    .as_ref()
                    .and_then(|k| serde_json::to_string(k).ok()),
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn set_favorite(conn: &Connection, id: &str, favorite: bool, now: i64) -> AppResult<bool> {
        Ok(conn
            .execute(
                "UPDATE connections SET is_favorite = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, favorite, now],
            )
            .map_err(db_err)?
            > 0)
    }

    pub fn set_group(
        conn: &Connection,
        id: &str,
        group_id: Option<&str>,
        now: i64,
    ) -> AppResult<bool> {
        Ok(conn
            .execute(
                "UPDATE connections SET group_id = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, group_id, now],
            )
            .map_err(db_err)?
            > 0)
    }

    pub fn touch_connected(conn: &Connection, id: &str, now: i64) -> AppResult<()> {
        conn.execute(
            "UPDATE connections SET last_connected_at = ?2 WHERE id = ?1",
            params![id, now],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Names of connections that use `id` as their jump host.
    pub fn used_as_jump_by(conn: &Connection, id: &str) -> AppResult<Vec<String>> {
        let mut stmt = conn
            .prepare("SELECT name FROM connections WHERE jump_connection_id = ?1")
            .map_err(db_err)?;
        let rows = stmt.query_map([id], |r| r.get(0)).map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    pub fn delete(conn: &Connection, id: &str) -> AppResult<bool> {
        Ok(conn
            .execute("DELETE FROM connections WHERE id = ?1", [id])
            .map_err(db_err)?
            > 0)
    }
}

pub mod history {
    use super::*;
    use sshm_core::model::{AuthMethod, SessionPurpose, SessionRecord};

    pub fn insert(conn: &Connection, r: &SessionRecord) -> AppResult<()> {
        conn.execute(
            "INSERT INTO session_history (id, connection_id, connection_label, purpose, started_at, ended_at, outcome, auth_method)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET ended_at = excluded.ended_at, outcome = excluded.outcome,
                auth_method = coalesce(excluded.auth_method, session_history.auth_method)",
            params![
                r.id,
                r.connection_id,
                r.connection_label,
                enum_str(&r.purpose),
                r.started_at,
                r.ended_at,
                r.outcome,
                r.auth_method.as_ref().map(enum_str),
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRecord> {
        let auth: Option<String> = r.get(7)?;
        Ok(SessionRecord {
            id: r.get(0)?,
            connection_id: r.get(1)?,
            connection_label: r.get(2)?,
            purpose: enum_from::<SessionPurpose>(r.get(3)?)?,
            started_at: r.get(4)?,
            ended_at: r.get(5)?,
            outcome: r.get(6)?,
            auth_method: auth.map(enum_from::<AuthMethod>).transpose()?,
        })
    }

    pub fn for_connection(
        conn: &Connection,
        connection_id: &str,
        limit: u32,
    ) -> AppResult<Vec<SessionRecord>> {
        let mut stmt = conn
            .prepare(
                "SELECT id, connection_id, connection_label, purpose, started_at, ended_at, outcome, auth_method
                 FROM session_history WHERE connection_id = ?1 ORDER BY started_at DESC LIMIT ?2",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![connection_id, limit], row)
            .map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    pub fn purge_older_than(conn: &Connection, cutoff_ms: i64) -> AppResult<usize> {
        conn.execute(
            "DELETE FROM session_history WHERE started_at < ?1",
            [cutoff_ms],
        )
        .map_err(db_err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    fn ev(i: usize) -> ActivityEvent {
        let cats = [
            ActivityCategory::Connection,
            ActivityCategory::Transfer,
            ActivityCategory::FileOperation,
            ActivityCategory::HostKey,
            ActivityCategory::Error,
        ];
        let outcome = if i.is_multiple_of(7) {
            Outcome::Failure
        } else {
            Outcome::Success
        };
        let mut e = ActivityEvent::new(
            cats[i % 5],
            [
                "connect",
                "transfer_finished",
                "remote_delete",
                "host_key_accepted",
                "error",
            ][i % 5],
            Severity::Info,
            outcome,
        )
        .detail("path", format!("/srv/data/report-{i}.csv"))
        .detail("bytes", i as u64)
        .at(1_700_000_000_000 + i as i64 * 1000);
        e.connection_label = Some(format!("web-{:02} (alice@10.0.0.{}:22)", i % 40, i % 40));
        e.duration_ms = Some((i % 1000) as i64);
        e
    }

    #[test]
    fn history_query_filters_sorts_searches_and_clears() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Database::open(&dir.path().join("t.db"), &[3u8; 32]).unwrap();
        let events: Vec<_> = (0..200).map(ev).collect();
        activity::insert_many(db.conn(), &events).unwrap();
        let q = |f: &dyn Fn(&mut ActivityQuery)| {
            let mut q = ActivityQuery::default();
            f(&mut q);
            q
        };
        let all = activity::query(db.conn(), &ActivityQuery::default()).unwrap();
        assert_eq!((all.total, all.events.len()), (200, 100));
        assert_eq!(all.events[0].id, events[199].id, "newest first");
        // Text: prefix words, accents ignored, FTS syntax inert.
        let r = activity::query(db.conn(), &q(&|q| q.text = "report-17".into())).unwrap();
        assert!(
            r.events
                .iter()
                .all(|e| e.details["path"].as_str().unwrap().contains("report-17"))
        );
        assert_eq!(r.total, 11, "17 and 170..179");
        for weird in ["\"", "a\" OR \"b", "NEAR(", "*", "col:x", "))"] {
            activity::query(db.conn(), &q(&|q| q.text = weird.into())).unwrap();
        }
        let r = activity::query(db.conn(), &q(&|q| q.text = "wéb-03".into())).unwrap();
        assert_eq!(r.total, 5);
        // Category + outcome + server + date range.
        let r = activity::query(
            db.conn(),
            &q(&|q| {
                q.categories = vec![ActivityCategory::Transfer, ActivityCategory::Error];
                q.outcomes = vec![Outcome::Failure];
            }),
        )
        .unwrap();
        assert!(r.events.iter().all(|e| e.outcome == Outcome::Failure
            && matches!(
                e.category,
                ActivityCategory::Transfer | ActivityCategory::Error
            )));
        assert_eq!(
            r.total,
            (0..200)
                .filter(|i| i % 7 == 0 && (i % 5 == 1 || i % 5 == 4))
                .count() as u32
        );
        let label = events[3].connection_label.clone().unwrap();
        let r = activity::query(
            db.conn(),
            &q(&|q| {
                q.server = Some(label.clone());
                q.from = Some(events[50].occurred_at);
                q.to = Some(events[150].occurred_at);
            }),
        )
        .unwrap();
        assert_eq!(r.total, (50..=150).filter(|i| i % 40 == 3).count() as u32);
        // Sorting and paging.
        let r = activity::query(
            db.conn(),
            &q(&|q| {
                q.sort = ActivitySortColumn::Duration;
                q.ascending = true;
                q.limit = 3;
                q.offset = 2;
            }),
        )
        .unwrap();
        let d: Vec<i64> = r.events.iter().map(|e| e.duration_ms.unwrap()).collect();
        assert_eq!(d, vec![2, 3, 4]);
        assert_eq!(
            activity::query(db.conn(), &q(&|q| q.limit = 10_000))
                .unwrap()
                .events
                .len(),
            200.min(activity::MAX_PAGE as usize)
        );
        assert_eq!(activity::servers(db.conn()).unwrap().len(), 40);
        assert_eq!(
            activity::get(db.conn(), &events[5].id).unwrap().unwrap().id,
            events[5].id
        );
        // Clearing: by server, older than, all. The search index follows.
        let n = activity::clear(
            db.conn(),
            &ClearScope::Server {
                label: label.clone(),
            },
        )
        .unwrap();
        assert_eq!(n, 5);
        assert_eq!(
            activity::query(db.conn(), &q(&|q| q.text = "web-03".into()))
                .unwrap()
                .total,
            0
        );
        let n = activity::clear(
            db.conn(),
            &ClearScope::OlderThan {
                before: events[100].occurred_at,
            },
        )
        .unwrap();
        assert_eq!(n, 100 - (0..100).filter(|i| i % 40 == 3).count());
        activity::clear(db.conn(), &ClearScope::All).unwrap();
        assert_eq!(
            activity::query(db.conn(), &ActivityQuery::default())
                .unwrap()
                .total,
            0
        );
        assert_eq!(
            activity::query(db.conn(), &q(&|q| q.text = "report".into()))
                .unwrap()
                .total,
            0
        );
    }

    /// Acceptance (Phase 6): 100 000 events, every search and filter under
    /// 300 ms.
    #[test]
    fn history_of_100k_events_is_searched_under_300_ms() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Database::open(&dir.path().join("t.db"), &[3u8; 32]).unwrap();
        let events: Vec<_> = (0..100_000).map(ev).collect();
        activity::insert_many(db.conn(), &events).unwrap();
        let label = events[7].connection_label.clone();
        let cases: Vec<(&str, ActivityQuery)> = vec![
            ("first page", ActivityQuery::default()),
            (
                "text",
                ActivityQuery {
                    text: "report-4242".into(),
                    ..Default::default()
                },
            ),
            (
                "text common",
                ActivityQuery {
                    text: "srv data".into(),
                    ..Default::default()
                },
            ),
            (
                "category",
                ActivityQuery {
                    categories: vec![ActivityCategory::Transfer],
                    ..Default::default()
                },
            ),
            (
                "failures",
                ActivityQuery {
                    outcomes: vec![Outcome::Failure],
                    ..Default::default()
                },
            ),
            (
                "server+dates",
                ActivityQuery {
                    server: label.clone(),
                    from: Some(events[20_000].occurred_at),
                    to: Some(events[80_000].occurred_at),
                    ..Default::default()
                },
            ),
            (
                "sort server",
                ActivityQuery {
                    sort: ActivitySortColumn::Server,
                    ..Default::default()
                },
            ),
            (
                "sort duration, deep page",
                ActivityQuery {
                    sort: ActivitySortColumn::Duration,
                    ascending: true,
                    offset: 90_000,
                    ..Default::default()
                },
            ),
            (
                "everything",
                ActivityQuery {
                    text: "report".into(),
                    categories: vec![ActivityCategory::FileOperation],
                    outcomes: vec![Outcome::Success],
                    server: label,
                    sort: ActivitySortColumn::Action,
                    ..Default::default()
                },
            ),
        ];
        for (name, q) in cases {
            // Median of three runs: one slow run on a busy CI machine is noise,
            // a slow median is a regression.
            let mut runs = vec![];
            let mut page = None;
            for _ in 0..3 {
                let t = std::time::Instant::now();
                page = Some(activity::query(db.conn(), &q).unwrap());
                runs.push(t.elapsed().as_millis());
            }
            runs.sort_unstable();
            let ms = runs[1];
            let page = page.unwrap();
            eprintln!(
                "{name}: {} of {} in {ms} ms (runs {runs:?})",
                page.events.len(),
                page.total
            );
            // Requirement: 300 ms. Shared CI machines (GitHub Actions sets CI)
            // vary a lot, so there the limit is 600 ms.
            let limit = if std::env::var_os("CI").is_some() {
                600
            } else {
                300
            };
            assert!(ms < limit, "{name} took {ms} ms (limit {limit} ms)");
        }
    }

    #[test]
    fn activity_roundtrip_and_filter() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Database::open(&dir.path().join("t.db"), &[3u8; 32]).unwrap();
        let ok = ActivityEvent::new(
            ActivityCategory::Security,
            "vault_unlocked",
            Severity::Info,
            Outcome::Success,
        )
        .at(1);
        let bad = ActivityEvent::new(
            ActivityCategory::Error,
            "boom",
            Severity::Error,
            Outcome::Failure,
        )
        .detail("code", "STORAGE_ERROR")
        .at(2);
        activity::insert_many(db.conn(), &[ok.clone(), bad.clone()]).unwrap();
        let all = activity::recent(db.conn(), 10, None).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, bad.id, "newest first");
        assert_eq!(all[0].details["code"], "STORAGE_ERROR");
        let errors = activity::recent(db.conn(), 10, Some(Severity::Error)).unwrap();
        assert_eq!(errors.len(), 1);
        assert_eq!(activity::purge_older_than(db.conn(), 2).unwrap(), 1);
    }

    #[test]
    fn settings_upsert() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Database::open(&dir.path().join("t.db"), &[3u8; 32]).unwrap();
        settings::set(
            db.conn(),
            "security.autoLockMinutes",
            &serde_json::json!(10),
            1,
        )
        .unwrap();
        settings::set(
            db.conn(),
            "security.autoLockMinutes",
            &serde_json::json!(15),
            2,
        )
        .unwrap();
        assert_eq!(
            settings::get_all(db.conn()).unwrap()["security.autoLockMinutes"],
            15
        );
    }

    #[test]
    fn secrets_crud() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Database::open(&dir.path().join("t.db"), &[3u8; 32]).unwrap();
        let s = secrets::StoredSecret {
            kind: "ssh_password".into(),
            nonce: vec![0; 24],
            ciphertext: vec![1, 2],
            aad_version: 1,
        };
        secrets::put(db.conn(), "a", &s, 1).unwrap();
        assert_eq!(
            secrets::get(db.conn(), "a").unwrap().unwrap().ciphertext,
            vec![1, 2]
        );
        assert!(secrets::delete(db.conn(), "a").unwrap());
        assert!(secrets::get(db.conn(), "a").unwrap().is_none());
    }
}

#[cfg(test)]
mod connection_tests {
    use super::*;
    use crate::Database;
    use sshm_core::model::*;

    fn input(name: &str) -> ConnectionInput {
        ConnectionInput {
            name: name.into(),
            host: "h".into(),
            port: 22,
            username: "u".into(),
            description: String::new(),
            group_id: None,
            auth_methods: vec![AuthMethod::Agent],
            key_path: None,
            password: SecretUpdate::Keep,
            passphrase: SecretUpdate::Keep,
            jump_connection_id: None,
            transfer_protocol: TransferProtocol::Sftp,
            options: ConnectionOptions::default(),
            port_knocking: None,
            is_favorite: false,
        }
    }

    #[test]
    fn groups_and_connections() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Database::open(&dir.path().join("t.db"), &[4u8; 32]).unwrap();
        let c = db.conn();
        let g = GroupInput {
            name: "Producción".into(),
            description: String::new(),
            color: "red".into(),
            is_sensitive: true,
        };
        groups::insert(c, "g1", &g, 1).unwrap();
        let dup = GroupInput {
            name: "producción".into(),
            ..g.clone()
        };
        assert_eq!(
            groups::insert(c, "g2", &dup, 1).unwrap_err().code,
            sshm_core::ErrorCode::GroupNameTaken
        );

        let mut a = input("a");
        a.group_id = Some("g1".into());
        connections::upsert(c, "c1", &a, None, None, None, 1).unwrap();
        let mut b = input("b");
        b.jump_connection_id = Some("c1".into());
        connections::upsert(c, "c2", &b, None, None, Some("ssh_config:b"), 1).unwrap();
        assert_eq!(groups::list(c).unwrap()[0].connection_count, 1);
        assert_eq!(connections::used_as_jump_by(c, "c1").unwrap(), ["b"]);
        assert!(
            connections::delete(c, "c1").is_err(),
            "a jump host in use cannot be deleted"
        );

        groups::delete(c, "g1").unwrap();
        let row = connections::get(c, "c1").unwrap().unwrap();
        assert!(
            row.connection.group_id.is_none(),
            "connections survive their group"
        );
        assert_eq!(
            connections::get(c, "c2")
                .unwrap()
                .unwrap()
                .connection
                .import_source
                .as_deref(),
            Some("ssh_config:b")
        );
    }

    #[test]
    fn history_survives_connection_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Database::open(&dir.path().join("t.db"), &[4u8; 32]).unwrap();
        let c = db.conn();
        connections::upsert(c, "c1", &input("a"), None, None, None, 1).unwrap();
        let mut r = SessionRecord {
            id: "s1".into(),
            connection_id: Some("c1".into()),
            connection_label: "a (u@h:22)".into(),
            purpose: SessionPurpose::Session,
            started_at: 10,
            ended_at: None,
            outcome: "connected".into(),
            auth_method: Some(AuthMethod::Agent),
        };
        history::insert(c, &r).unwrap();
        r.ended_at = Some(20);
        r.outcome = "closed".into();
        r.auth_method = None;
        history::insert(c, &r).unwrap();
        let h = history::for_connection(c, "c1", 10).unwrap();
        assert_eq!(
            (h[0].outcome.as_str(), h[0].ended_at, h[0].auth_method),
            ("closed", Some(20), Some(AuthMethod::Agent))
        );
        connections::delete(c, "c1").unwrap();
        let n: i64 = c
            .query_row(
                "SELECT count(*) FROM session_history WHERE connection_id IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
    }
}

/// Persistent transfer queue. The full transfer state is kept as JSON in
/// `data` (owned by the application layer); per-file results in
/// `transfer_items`.
pub mod transfers {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct TransferRow {
        pub id: String,
        pub connection_id: Option<String>,
        pub connection_label: String,
        pub protocol: String,
        pub direction: String,
        pub status: String,
        pub created_at: i64,
        pub finished_at: Option<i64>,
        pub data: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ItemRow {
        pub relative: String,
        pub kind: String,
        pub status: String,
        pub reason: Option<String>,
        pub bytes: i64,
    }

    pub fn upsert(conn: &Connection, r: &TransferRow) -> AppResult<()> {
        // The connection may have been deleted meanwhile.
        let exists: bool = match &r.connection_id {
            Some(id) => conn
                .query_row("SELECT 1 FROM connections WHERE id = ?1", [id], |_| Ok(()))
                .optional()
                .map_err(db_err)?
                .is_some(),
            None => false,
        };
        conn.execute(
            "INSERT INTO transfers (id, connection_id, connection_label, protocol, direction, status, created_at, finished_at, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET status = excluded.status, protocol = excluded.protocol,
                finished_at = excluded.finished_at, data = excluded.data",
            params![
                r.id,
                r.connection_id.as_ref().filter(|_| exists),
                r.connection_label,
                r.protocol,
                r.direction,
                r.status,
                r.created_at,
                r.finished_at,
                r.data,
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Adds or updates per-file results (no-op if the transfer is gone).
    pub fn put_items(conn: &Connection, transfer_id: &str, items: &[ItemRow]) -> AppResult<()> {
        let tx = conn.unchecked_transaction().map_err(db_err)?;
        let known = tx
            .query_row(
                "SELECT 1 FROM transfers WHERE id = ?1",
                [transfer_id],
                |_| Ok(()),
            )
            .optional()
            .map_err(db_err)?
            .is_some();
        if known {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO transfer_items (transfer_id, relative, kind, status, reason, bytes)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(transfer_id, relative) DO UPDATE SET kind = excluded.kind,
                        status = excluded.status, reason = excluded.reason, bytes = excluded.bytes",
                )
                .map_err(db_err)?;
            for i in items {
                stmt.execute(params![
                    transfer_id,
                    i.relative,
                    i.kind,
                    i.status,
                    i.reason,
                    i.bytes
                ])
                .map_err(db_err)?;
            }
        }
        tx.commit().map_err(db_err)
    }

    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<TransferRow> {
        Ok(TransferRow {
            id: r.get(0)?,
            connection_id: r.get(1)?,
            connection_label: r.get(2)?,
            protocol: r.get(3)?,
            direction: r.get(4)?,
            status: r.get(5)?,
            created_at: r.get(6)?,
            finished_at: r.get(7)?,
            data: r.get(8)?,
        })
    }

    /// Most recent first.
    pub fn recent(conn: &Connection, limit: u32) -> AppResult<Vec<TransferRow>> {
        let mut stmt = conn
            .prepare(
                "SELECT id, connection_id, connection_label, protocol, direction, status, created_at, finished_at, data
                 FROM transfers ORDER BY created_at DESC LIMIT ?1",
            )
            .map_err(db_err)?;
        let rows = stmt.query_map([limit], row).map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    pub fn items(conn: &Connection, transfer_id: &str) -> AppResult<Vec<ItemRow>> {
        let mut stmt = conn
            .prepare(
                "SELECT relative, kind, status, reason, bytes FROM transfer_items
                 WHERE transfer_id = ?1 ORDER BY relative",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([transfer_id], |r| {
                Ok(ItemRow {
                    relative: r.get(0)?,
                    kind: r.get(1)?,
                    status: r.get(2)?,
                    reason: r.get(3)?,
                    bytes: r.get(4)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    pub fn delete(conn: &Connection, id: &str) -> AppResult<bool> {
        Ok(conn
            .execute("DELETE FROM transfers WHERE id = ?1", [id])
            .map_err(db_err)?
            > 0)
    }

    pub fn purge_older_than(conn: &Connection, cutoff_ms: i64) -> AppResult<usize> {
        conn.execute(
            "DELETE FROM transfers WHERE created_at < ?1 AND finished_at IS NOT NULL",
            [cutoff_ms],
        )
        .map_err(db_err)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn upsert_items_and_cascade() {
            let dir = tempfile::tempdir().unwrap();
            let mut db = crate::Database::open(&dir.path().join("t.db"), &[4u8; 32]).unwrap();
            let c = db.conn();
            let r = TransferRow {
                id: "t1".into(),
                connection_id: Some("gone".into()),
                connection_label: "srv".into(),
                protocol: "scp".into(),
                direction: "upload".into(),
                status: "running".into(),
                created_at: 1,
                finished_at: None,
                data: "{}".into(),
            };
            upsert(c, &r).unwrap();
            let got = recent(c, 10).unwrap();
            assert_eq!(
                got[0].connection_id, None,
                "unknown connection stored as NULL"
            );
            upsert(
                c,
                &TransferRow {
                    status: "completed".into(),
                    finished_at: Some(5),
                    ..r.clone()
                },
            )
            .unwrap();
            assert_eq!(recent(c, 10).unwrap()[0].status, "completed");
            let item = |rel: &str, st: &str| ItemRow {
                relative: rel.into(),
                kind: "file".into(),
                status: st.into(),
                reason: None,
                bytes: 3,
            };
            put_items(c, "t1", &[item("a", "failed"), item("b", "done")]).unwrap();
            put_items(c, "t1", &[item("a", "done")]).unwrap();
            put_items(c, "nope", &[item("x", "done")]).unwrap();
            let items = items(c, "t1").unwrap();
            assert_eq!(items.len(), 2);
            assert!(items.iter().all(|i| i.status == "done"));
            assert!(delete(c, "t1").unwrap());
            assert!(super::items(c, "t1").unwrap().is_empty(), "cascade");
            assert_eq!(purge_older_than(c, 100).unwrap(), 0);
        }
    }
}
