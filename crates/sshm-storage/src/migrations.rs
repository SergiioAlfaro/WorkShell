//! Forward-only schema migrations (DATABASE_DESIGN §6).

use rusqlite_migration::{M, Migrations};

pub(crate) fn all() -> Migrations<'static> {
    Migrations::new(steps())
}

#[cfg(test)]
pub(crate) fn all_for_tests() -> Vec<M<'static>> {
    steps()
}

fn steps() -> Vec<M<'static>> {
    vec![
        // v1 — Phase 2: settings, activity history, encrypted secrets.
        M::up(
            r#"
CREATE TABLE settings (
    key         TEXT PRIMARY KEY NOT NULL,
    value       TEXT NOT NULL,
    updated_at  INTEGER NOT NULL
) STRICT;

CREATE TABLE secrets (
    id           TEXT PRIMARY KEY NOT NULL,
    kind         TEXT NOT NULL CHECK (kind IN ('ssh_password', 'key_passphrase')),
    ciphertext   BLOB NOT NULL,
    nonce        BLOB NOT NULL CHECK (length(nonce) = 24),
    aad_version  INTEGER NOT NULL,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL
) STRICT;

CREATE TABLE activity_events (
    id                TEXT PRIMARY KEY NOT NULL,
    occurred_at       INTEGER NOT NULL,
    category          TEXT NOT NULL,
    action            TEXT NOT NULL,
    severity          TEXT NOT NULL CHECK (severity IN ('info', 'warning', 'error')),
    outcome           TEXT NOT NULL CHECK (outcome IN ('success', 'failure', 'cancelled')),
    connection_id     TEXT,
    connection_label  TEXT,
    session_id        TEXT,
    transfer_id       TEXT,
    duration_ms       INTEGER,
    details           TEXT NOT NULL DEFAULT '{}'
) STRICT;

CREATE INDEX idx_activity_occurred ON activity_events (occurred_at DESC);
CREATE INDEX idx_activity_category ON activity_events (category, occurred_at);
CREATE INDEX idx_activity_connection ON activity_events (connection_id, occurred_at);
"#,
        ),
        // v2 — Phase 3: groups, connections, per-server history.
        M::up(
            r#"
CREATE TABLE groups (
    id           TEXT PRIMARY KEY NOT NULL,
    name         TEXT NOT NULL COLLATE NOCASE UNIQUE,
    description  TEXT NOT NULL DEFAULT '',
    color        TEXT NOT NULL,
    is_sensitive INTEGER NOT NULL DEFAULT 0 CHECK (is_sensitive IN (0, 1)),
    sort_order   INTEGER NOT NULL DEFAULT 0,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL
) STRICT;

CREATE TABLE connections (
    id                   TEXT PRIMARY KEY NOT NULL,
    name                 TEXT NOT NULL,
    host                 TEXT NOT NULL,
    port                 INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
    username             TEXT NOT NULL,
    description          TEXT NOT NULL DEFAULT '',
    group_id             TEXT REFERENCES groups(id) ON DELETE SET NULL,
    auth_methods         TEXT NOT NULL,
    key_path             TEXT,
    password_secret_id   TEXT REFERENCES secrets(id) ON DELETE SET NULL,
    passphrase_secret_id TEXT REFERENCES secrets(id) ON DELETE SET NULL,
    jump_connection_id   TEXT REFERENCES connections(id) ON DELETE RESTRICT,
    transfer_protocol    TEXT NOT NULL DEFAULT 'sftp' CHECK (transfer_protocol IN ('sftp', 'scp')),
    options              TEXT NOT NULL DEFAULT '{}',
    is_favorite          INTEGER NOT NULL DEFAULT 0 CHECK (is_favorite IN (0, 1)),
    import_source        TEXT,
    last_connected_at    INTEGER,
    created_at           INTEGER NOT NULL,
    updated_at           INTEGER NOT NULL
) STRICT;

CREATE INDEX idx_connections_group ON connections (group_id);
CREATE INDEX idx_connections_favorite ON connections (is_favorite);
CREATE INDEX idx_connections_last ON connections (last_connected_at DESC);

CREATE TABLE session_history (
    id               TEXT PRIMARY KEY NOT NULL,
    connection_id    TEXT REFERENCES connections(id) ON DELETE SET NULL,
    connection_label TEXT NOT NULL,
    purpose          TEXT NOT NULL CHECK (purpose IN ('session', 'test')),
    started_at       INTEGER NOT NULL,
    ended_at         INTEGER,
    outcome          TEXT NOT NULL,
    auth_method      TEXT
) STRICT;

CREATE INDEX idx_session_history_conn ON session_history (connection_id, started_at DESC);
CREATE INDEX idx_session_history_started ON session_history (started_at DESC);
"#,
        ),
        // v3 — Phase 5b: persistent transfer queue (RF-FT-14).
        M::up(
            r#"
CREATE TABLE transfers (
    id               TEXT PRIMARY KEY NOT NULL,
    connection_id    TEXT REFERENCES connections(id) ON DELETE SET NULL,
    connection_label TEXT NOT NULL,
    protocol         TEXT NOT NULL CHECK (protocol IN ('sftp', 'scp')),
    direction        TEXT NOT NULL CHECK (direction IN ('upload', 'download')),
    status           TEXT NOT NULL,
    created_at       INTEGER NOT NULL,
    finished_at      INTEGER,
    data             TEXT NOT NULL
) STRICT;

CREATE INDEX idx_transfers_created ON transfers (created_at DESC);

CREATE TABLE transfer_items (
    transfer_id TEXT NOT NULL REFERENCES transfers(id) ON DELETE CASCADE,
    relative    TEXT NOT NULL,
    kind        TEXT NOT NULL,
    status      TEXT NOT NULL,
    reason      TEXT,
    bytes       INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (transfer_id, relative)
) STRICT;
"#,
        ),
        // v4 — Phase 6: history search (FTS5) and the optional, encrypted
        // command history (RF-HIST-02, RF-TERM-10).
        M::up(
            r#"
CREATE INDEX idx_activity_label ON activity_events (connection_label, occurred_at);
CREATE INDEX idx_activity_outcome ON activity_events (outcome, occurred_at);

CREATE VIRTUAL TABLE activity_fts USING fts5(
    connection_label, action, details,
    content = 'activity_events', content_rowid = 'rowid',
    tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER activity_fts_ai AFTER INSERT ON activity_events BEGIN
    INSERT INTO activity_fts (rowid, connection_label, action, details)
    VALUES (new.rowid, new.connection_label, new.action, new.details);
END;
CREATE TRIGGER activity_fts_ad AFTER DELETE ON activity_events BEGIN
    INSERT INTO activity_fts (activity_fts, rowid, connection_label, action, details)
    VALUES ('delete', old.rowid, old.connection_label, old.action, old.details);
END;
CREATE TRIGGER activity_fts_au AFTER UPDATE ON activity_events BEGIN
    INSERT INTO activity_fts (activity_fts, rowid, connection_label, action, details)
    VALUES ('delete', old.rowid, old.connection_label, old.action, old.details);
    INSERT INTO activity_fts (rowid, connection_label, action, details)
    VALUES (new.rowid, new.connection_label, new.action, new.details);
END;
INSERT INTO activity_fts (activity_fts) VALUES ('rebuild');

CREATE TABLE command_history (
    id               TEXT PRIMARY KEY NOT NULL,
    connection_id    TEXT REFERENCES connections(id) ON DELETE SET NULL,
    connection_label TEXT NOT NULL,
    session_id       TEXT,
    recorded_at      INTEGER NOT NULL,
    ciphertext       BLOB NOT NULL,
    nonce            BLOB NOT NULL CHECK (length(nonce) = 24)
) STRICT;

CREATE INDEX idx_command_recorded ON command_history (recorded_at DESC);
CREATE INDEX idx_command_label ON command_history (connection_label, recorded_at);
"#,
        ),
        // v5 — Phase 8: sorting the history by duration walks an index instead
        // of sorting 100 000 rows (deep pages stayed near 300 ms).
        M::up(
            r#"
CREATE INDEX idx_activity_duration ON activity_events (duration_ms, occurred_at DESC, id DESC);
"#,
        ),
        // v6 — Phase 9: per-connection port knocking (JSON, ADR-48). NULL means
        // never configured; the whole database is encrypted by SQLCipher.
        M::up(
            r#"
ALTER TABLE connections ADD COLUMN port_knocking TEXT;
"#,
        ),
    ]
}

#[cfg(test)]
mod tests {
    #[test]
    fn migrations_are_valid() {
        super::all().validate().unwrap();
    }
}
