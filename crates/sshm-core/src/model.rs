//! Domain model for connections, groups and session history (DATABASE_DESIGN §3).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{AppError, AppResult};

/// Closed palette (UI_UX §1.1): guarantees contrast, no greens.
pub const GROUP_COLORS: &[&str] = &[
    "violet", "indigo", "blue", "cyan", "pink", "red", "orange", "amber", "slate", "fuchsia",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AuthMethod {
    Agent,
    PublicKey,
    Password,
    KeyboardInteractive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, Default)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TransferProtocol {
    #[default]
    Sftp,
    Scp,
}

/// Advanced options (stored as JSON).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ConnectionOptions {
    pub connect_timeout_secs: u32,
    /// 0 disables keepalive.
    pub keepalive_secs: u32,
    pub compression: bool,
    /// Allows SHA-1 based algorithms for old servers (shown with a warning).
    pub legacy_algorithms: bool,
}

impl Default for ConnectionOptions {
    fn default() -> Self {
        Self {
            connect_timeout_secs: 15,
            keepalive_secs: 10,
            compression: false,
            legacy_algorithms: false,
        }
    }
}

/// Port knocking (Phase 9, ADR-48): a sequence of TCP/UDP "knocks" sent from
/// this computer before the SSH connection, for servers whose firewall only
/// opens the SSH port after it. Stored with the connection (the database is
/// encrypted); never logged and never exported, since the sequence is a secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum KnockProtocol {
    Tcp,
    Udp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KnockStep {
    pub port: u16,
    pub protocol: KnockProtocol,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct PortKnocking {
    pub enabled: bool,
    pub steps: Vec<KnockStep>,
    /// Pause between two knocks.
    pub delay_ms: u32,
    /// How long to wait for the SSH port to accept a connection afterwards.
    pub timeout_ms: u32,
    /// Further attempts of the whole sequence after the first one.
    pub retries: u32,
    /// Pause before each further attempt.
    pub retry_interval_ms: u32,
}

impl Default for PortKnocking {
    fn default() -> Self {
        Self {
            enabled: false,
            steps: vec![],
            delay_ms: 200,
            timeout_ms: 3000,
            retries: 2,
            retry_interval_ms: 2000,
        }
    }
}

pub const KNOCK_MAX_STEPS: usize = 16;

impl PortKnocking {
    /// Field-specific errors, as for the rest of the connection form.
    pub fn validate(&self) -> AppResult<()> {
        if self.enabled && self.steps.is_empty() {
            return Err(AppError::invalid("knockSteps", "empty"));
        }
        if self.steps.len() > KNOCK_MAX_STEPS {
            return Err(AppError::invalid("knockSteps", "too_many"));
        }
        if self.steps.iter().any(|s| s.port == 0) {
            return Err(AppError::invalid("knockSteps", "port"));
        }
        if self.delay_ms > 10_000 {
            return Err(AppError::invalid("knockDelayMs", "range"));
        }
        if !(500..=60_000).contains(&self.timeout_ms) {
            return Err(AppError::invalid("knockTimeoutMs", "range"));
        }
        if self.retries > 10 {
            return Err(AppError::invalid("knockRetries", "range"));
        }
        if self.retry_interval_ms > 60_000 {
            return Err(AppError::invalid("knockRetryIntervalMs", "range"));
        }
        Ok(())
    }

    pub fn is_active(&self) -> bool {
        self.enabled && !self.steps.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Connection {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub description: String,
    pub group_id: Option<String>,
    pub auth_methods: Vec<AuthMethod>,
    pub key_path: Option<String>,
    /// Whether a password / passphrase is stored (never the value).
    pub has_password: bool,
    pub has_passphrase: bool,
    pub jump_connection_id: Option<String>,
    pub transfer_protocol: TransferProtocol,
    pub options: ConnectionOptions,
    /// `None` = never configured (same as disabled).
    #[serde(default)]
    pub port_knocking: Option<PortKnocking>,
    pub is_favorite: bool,
    pub import_source: Option<String>,
    #[ts(type = "number | null")]
    pub last_connected_at: Option<i64>,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number")]
    pub updated_at: i64,
}

/// How a stored secret changes on save.
#[derive(Debug, Clone, Deserialize, TS, Default)]
#[serde(rename_all = "camelCase", tag = "action", content = "value")]
#[ts(export)]
pub enum SecretUpdate {
    #[default]
    Keep,
    Clear,
    Set(String),
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConnectionInput {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    #[serde(default)]
    pub description: String,
    pub group_id: Option<String>,
    pub auth_methods: Vec<AuthMethod>,
    pub key_path: Option<String>,
    #[serde(default)]
    pub password: SecretUpdate,
    #[serde(default)]
    pub passphrase: SecretUpdate,
    pub jump_connection_id: Option<String>,
    #[serde(default)]
    pub transfer_protocol: TransferProtocol,
    #[serde(default)]
    pub options: ConnectionOptions,
    #[serde(default)]
    pub port_knocking: Option<PortKnocking>,
    #[serde(default)]
    pub is_favorite: bool,
}

fn valid_hostname(h: &str) -> bool {
    if h.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    let h = h.strip_suffix('.').unwrap_or(h);
    !h.is_empty()
        && h.len() <= 253
        && h.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
}

fn valid_username(u: &str) -> bool {
    !u.is_empty()
        && u.len() <= 64
        && u.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '@' | '\\' | '$'))
}

impl ConnectionInput {
    /// Normalises and validates. Returns field-specific errors.
    pub fn validate(&mut self) -> AppResult<()> {
        self.name = self.name.trim().to_owned();
        self.host = self.host.trim().to_owned();
        self.username = self.username.trim().to_owned();
        self.description = self.description.trim().to_owned();
        self.key_path = self
            .key_path
            .take()
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty());
        if self.name.is_empty() || self.name.chars().count() > 100 {
            return Err(AppError::invalid("name", "length"));
        }
        if !valid_hostname(&self.host) {
            return Err(AppError::invalid("host", "format"));
        }
        if self.port == 0 {
            return Err(AppError::invalid("port", "range"));
        }
        if !valid_username(&self.username) {
            return Err(AppError::invalid("username", "format"));
        }
        if self.description.chars().count() > 1000 {
            return Err(AppError::invalid("description", "length"));
        }
        if self.auth_methods.is_empty() {
            return Err(AppError::invalid("authMethods", "empty"));
        }
        let mut seen = vec![];
        self.auth_methods.retain(|m| {
            let new = !seen.contains(m);
            seen.push(*m);
            new
        });
        if self.auth_methods.contains(&AuthMethod::PublicKey) {
            match &self.key_path {
                Some(p) if std::path::Path::new(p).is_absolute() => {}
                Some(_) => return Err(AppError::invalid("keyPath", "not_absolute")),
                None => return Err(AppError::invalid("keyPath", "required")),
            }
        }
        if let SecretUpdate::Set(s) = &self.password
            && (s.is_empty() || s.len() > 4096)
        {
            return Err(AppError::invalid("password", "length"));
        }
        if let SecretUpdate::Set(s) = &self.passphrase
            && (s.is_empty() || s.len() > 4096)
        {
            return Err(AppError::invalid("passphrase", "length"));
        }
        let o = &self.options;
        if !(3..=120).contains(&o.connect_timeout_secs) {
            return Err(AppError::invalid("connectTimeoutSecs", "range"));
        }
        if o.keepalive_secs != 0 && !(5..=300).contains(&o.keepalive_secs) {
            return Err(AppError::invalid("keepaliveSecs", "range"));
        }
        if let Some(k) = &self.port_knocking {
            k.validate()?;
            // The knocks leave from this computer: they cannot reach a server
            // that is only reachable through a jump host (ADR-48).
            if k.enabled && self.jump_connection_id.is_some() {
                return Err(AppError::invalid("knockSteps", "with_jump"));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub description: String,
    pub color: String,
    pub is_sensitive: bool,
    #[ts(type = "number")]
    pub sort_order: i64,
    pub connection_count: u32,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GroupInput {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub color: String,
    #[serde(default)]
    pub is_sensitive: bool,
}

impl GroupInput {
    pub fn validate(&mut self) -> AppResult<()> {
        self.name = self.name.trim().to_owned();
        self.description = self.description.trim().to_owned();
        if self.name.is_empty() || self.name.chars().count() > 60 {
            return Err(AppError::invalid("name", "length"));
        }
        if self.description.chars().count() > 500 {
            return Err(AppError::invalid("description", "length"));
        }
        if !GROUP_COLORS.contains(&self.color.as_str()) {
            return Err(AppError::invalid("color", "unknown"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SessionPurpose {
    Session,
    Test,
}

/// One row of the per-server connection history.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SessionRecord {
    pub id: String,
    pub connection_id: Option<String>,
    pub connection_label: String,
    pub purpose: SessionPurpose,
    #[ts(type = "number")]
    pub started_at: i64,
    #[ts(type = "number | null")]
    pub ended_at: Option<i64>,
    /// connected, closed, dropped, or an error code.
    pub outcome: String,
    pub auth_method: Option<AuthMethod>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> ConnectionInput {
        ConnectionInput {
            name: " Web ".into(),
            host: "web-01.example.com".into(),
            port: 22,
            username: "admin".into(),
            description: String::new(),
            group_id: None,
            auth_methods: vec![AuthMethod::Agent, AuthMethod::Password, AuthMethod::Agent],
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
    fn normalises_and_validates() {
        let mut i = input();
        i.validate().unwrap();
        assert_eq!(i.name, "Web");
        assert_eq!(
            i.auth_methods,
            [AuthMethod::Agent, AuthMethod::Password],
            "duplicates removed"
        );
        for host in ["10.0.0.5", "::1", "fe80::1", "db_local", "a.b.c"] {
            let mut i = input();
            i.host = host.into();
            assert!(i.validate().is_ok(), "{host}");
        }
        for host in ["", "-bad.com", "a..b", "spaces here", "a;rm -rf"] {
            let mut i = input();
            i.host = host.into();
            assert!(i.validate().is_err(), "{host}");
        }
    }

    #[test]
    fn key_path_rules() {
        let mut i = input();
        i.auth_methods = vec![AuthMethod::PublicKey];
        assert!(i.validate().is_err());
        i.key_path = Some("id_ed25519".into());
        assert!(i.validate().is_err());
        i.key_path = Some("/home/u/.ssh/id_ed25519".into());
        assert!(i.validate().is_ok());
    }

    #[test]
    fn group_colors_are_closed_and_green_free() {
        let mut g = GroupInput {
            name: "Prod".into(),
            description: String::new(),
            color: "green".into(),
            is_sensitive: true,
        };
        assert!(g.validate().is_err());
        g.color = "cyan".into();
        assert!(g.validate().is_ok());
        assert!(
            !GROUP_COLORS
                .iter()
                .any(|c| c.contains("green") || *c == "emerald" || *c == "lime")
        );
    }
}
