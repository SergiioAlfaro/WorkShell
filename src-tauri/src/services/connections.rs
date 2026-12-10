//! Connections, groups, `~/.ssh/config` import and known hosts.

use std::collections::HashSet;
use std::path::PathBuf;

use sshm_core::activity::{ActivityCategory, Outcome, Severity};
use sshm_core::model::{
    AuthMethod, Connection, ConnectionInput, ConnectionOptions, Group, GroupInput, SecretUpdate,
    SessionRecord, TransferProtocol,
};
use sshm_core::{AppError, AppResult, ErrorCode, ids, time};
use sshm_ssh::config_import;
use sshm_ssh::known_hosts::{self, Source};
use sshm_storage::repo;
use sshm_storage::repo::secrets::StoredSecret;

use crate::model::{
    AgentStatus, ImportCandidateView, ImportPreviewView, ImportResult, ImportSkipped,
    KnownHostEntry,
};
use crate::services::sessions::label_of;
use crate::state::{AppState, UnlockedHandle};

impl AppState {
    // ----- connections ----------------------------------------------------

    pub async fn connections_list(&self) -> AppResult<Vec<Connection>> {
        let h = self.require_unlocked().await?;
        Ok(h.store
            .call(|c| repo::connections::list(c))
            .await?
            .into_iter()
            .map(|r| r.connection)
            .collect())
    }

    async fn row(&self, h: &UnlockedHandle, id: &str) -> AppResult<repo::connections::Row> {
        let id = id.to_owned();
        h.store
            .call(move |c| repo::connections::get(c, &id))
            .await?
            .ok_or_else(|| AppError::new(ErrorCode::ConnectionNotFound))
    }

    pub async fn connection_get(&self, id: &str) -> AppResult<Connection> {
        let h = self.require_unlocked().await?;
        Ok(self.row(&h, id).await?.connection)
    }

    /// Stores a secret (fresh id and nonce every time) and returns its id.
    async fn put_secret(
        &self,
        h: &UnlockedHandle,
        kind: &'static str,
        value: &str,
    ) -> AppResult<String> {
        let id = ids::new_id();
        let enc = h.keys.secrets().encrypt(&id, kind, value.as_bytes());
        let stored = StoredSecret {
            kind: kind.into(),
            nonce: enc.nonce,
            ciphertext: enc.ciphertext,
            aad_version: 1,
        };
        let sid = id.clone();
        h.store
            .call(move |c| repo::secrets::put(c, &sid, &stored, time::now_ms()))
            .await?;
        Ok(id)
    }

    async fn delete_secret(&self, h: &UnlockedHandle, id: Option<String>) -> AppResult<()> {
        if let Some(id) = id {
            h.store
                .call(move |c| repo::secrets::delete(c, &id).map(|_| ()))
                .await?;
        }
        Ok(())
    }

    async fn apply_secret(
        &self,
        h: &UnlockedHandle,
        update: &SecretUpdate,
        current: Option<String>,
        kind: &'static str,
    ) -> AppResult<(Option<String>, Option<String>)> {
        // Returns (new id, id to delete after saving).
        Ok(match update {
            SecretUpdate::Keep => (current, None),
            SecretUpdate::Clear => (None, current),
            SecretUpdate::Set(v) => (Some(self.put_secret(h, kind, v).await?), current),
        })
    }

    /// Validates group and jump references, including jump cycles.
    async fn check_references(
        &self,
        h: &UnlockedHandle,
        id: &str,
        input: &ConnectionInput,
    ) -> AppResult<()> {
        if let Some(gid) = input.group_id.clone()
            && h.store
                .call(move |c| repo::groups::get(c, &gid))
                .await?
                .is_none()
        {
            return Err(AppError::new(ErrorCode::GroupNotFound));
        }
        let mut next = input.jump_connection_id.clone();
        let mut seen = HashSet::from([id.to_owned()]);
        while let Some(j) = next {
            if !seen.insert(j.clone()) || seen.len() > 6 {
                return Err(AppError::new(ErrorCode::JumpCycle));
            }
            next = self.row(h, &j).await?.connection.jump_connection_id;
        }
        Ok(())
    }

    /// Creates (`id = None`) or updates a connection.
    pub async fn connection_save(
        &self,
        id: Option<String>,
        mut input: ConnectionInput,
    ) -> AppResult<Connection> {
        let h = self.require_unlocked().await?;
        input.validate()?;
        let existing = match &id {
            Some(id) => Some(self.row(&h, id).await?),
            None => None,
        };
        let id = id.unwrap_or_else(ids::new_id);
        self.check_references(&h, &id, &input).await?;
        let (pw, old_pw) = self
            .apply_secret(
                &h,
                &input.password,
                existing.as_ref().and_then(|r| r.password_secret_id.clone()),
                "ssh_password",
            )
            .await?;
        let (pp, old_pp) = self
            .apply_secret(
                &h,
                &input.passphrase,
                existing
                    .as_ref()
                    .and_then(|r| r.passphrase_secret_id.clone()),
                "key_passphrase",
            )
            .await?;
        let import_source = existing
            .as_ref()
            .and_then(|r| r.connection.import_source.clone());
        let (cid, inp) = (id.clone(), input.clone());
        h.store
            .call(move |c| {
                repo::connections::upsert(
                    c,
                    &cid,
                    &inp,
                    pw.as_deref(),
                    pp.as_deref(),
                    import_source.as_deref(),
                    time::now_ms(),
                )
            })
            .await?;
        self.delete_secret(&h, old_pw).await?;
        self.delete_secret(&h, old_pp).await?;
        let saved = self.row(&h, &id).await?.connection;
        let action = if existing.is_some() {
            "connection_updated"
        } else {
            "connection_created"
        };
        self.record(self.event_for(
            &saved,
            ActivityCategory::Application,
            action,
            Severity::Info,
            Outcome::Success,
        ))
        .await;
        Ok(saved)
    }

    /// Deletes a connection and its secrets. Connections in a sensitive
    /// group require the exact name as confirmation (RF-GRP-04).
    pub async fn connection_delete(&self, id: &str, confirm_name: Option<String>) -> AppResult<()> {
        let h = self.require_unlocked().await?;
        let row = self.row(&h, id).await?;
        let c = &row.connection;
        if let Some(gid) = c.group_id.clone()
            && h.store
                .call(move |db| repo::groups::get(db, &gid))
                .await?
                .is_some_and(|g| g.is_sensitive)
            && confirm_name.as_deref() != Some(c.name.as_str())
        {
            return Err(AppError::new(ErrorCode::ConfirmationRequired)
                .with_details(serde_json::json!({ "expected": "name" })));
        }
        let cid = id.to_owned();
        let users = h
            .store
            .call(move |db| repo::connections::used_as_jump_by(db, &cid))
            .await?;
        if !users.is_empty() {
            return Err(AppError::new(ErrorCode::ConnectionInUseAsJump)
                .with_details(serde_json::json!({ "usedBy": users })));
        }
        let cid = id.to_owned();
        h.store
            .call(move |db| repo::connections::delete(db, &cid).map(|_| ()))
            .await?;
        self.delete_secret(&h, row.password_secret_id.clone())
            .await?;
        self.delete_secret(&h, row.passphrase_secret_id.clone())
            .await?;
        self.record(self.event_for(
            c,
            ActivityCategory::Application,
            "connection_deleted",
            Severity::Info,
            Outcome::Success,
        ))
        .await;
        Ok(())
    }

    /// Copies a connection, re-encrypting its secrets under new ids.
    pub async fn connection_duplicate(&self, id: &str, new_name: String) -> AppResult<Connection> {
        let h = self.require_unlocked().await?;
        let row = self.row(&h, id).await?;
        let c = row.connection.clone();
        let reveal = |s: Option<secrecy::SecretString>| match s {
            Some(v) => SecretUpdate::Set(secrecy::ExposeSecret::expose_secret(&v).to_owned()),
            None => SecretUpdate::Keep,
        };
        let input = ConnectionInput {
            name: new_name,
            host: c.host,
            port: c.port,
            username: c.username,
            description: c.description,
            group_id: c.group_id,
            auth_methods: c.auth_methods,
            key_path: c.key_path,
            password: reveal(
                self.read_secret(&h, row.password_secret_id, "ssh_password")
                    .await?,
            ),
            passphrase: reveal(
                self.read_secret(&h, row.passphrase_secret_id, "key_passphrase")
                    .await?,
            ),
            jump_connection_id: c.jump_connection_id,
            transfer_protocol: c.transfer_protocol,
            options: c.options,
            port_knocking: c.port_knocking,
            is_favorite: false,
        };
        self.connection_save(None, input).await
    }

    pub async fn connection_set_favorite(&self, id: &str, favorite: bool) -> AppResult<Connection> {
        let h = self.require_unlocked().await?;
        let cid = id.to_owned();
        if !h
            .store
            .call(move |c| repo::connections::set_favorite(c, &cid, favorite, time::now_ms()))
            .await?
        {
            return Err(AppError::new(ErrorCode::ConnectionNotFound));
        }
        Ok(self.row(&h, id).await?.connection)
    }

    pub async fn connection_set_group(
        &self,
        id: &str,
        group_id: Option<String>,
    ) -> AppResult<Connection> {
        let h = self.require_unlocked().await?;
        if let Some(gid) = group_id.clone()
            && h.store
                .call(move |c| repo::groups::get(c, &gid))
                .await?
                .is_none()
        {
            return Err(AppError::new(ErrorCode::GroupNotFound));
        }
        let cid = id.to_owned();
        if !h
            .store
            .call(move |c| {
                repo::connections::set_group(c, &cid, group_id.as_deref(), time::now_ms())
            })
            .await?
        {
            return Err(AppError::new(ErrorCode::ConnectionNotFound));
        }
        Ok(self.row(&h, id).await?.connection)
    }

    pub async fn connection_history(&self, id: &str, limit: u32) -> AppResult<Vec<SessionRecord>> {
        let h = self.require_unlocked().await?;
        let cid = id.to_owned();
        let limit = limit.clamp(1, 500);
        h.store
            .call(move |c| repo::history::for_connection(c, &cid, limit))
            .await
    }

    // ----- groups -------------------------------------------------------

    pub async fn groups_list(&self) -> AppResult<Vec<Group>> {
        let h = self.require_unlocked().await?;
        h.store.call(|c| repo::groups::list(c)).await
    }

    pub async fn group_save(&self, id: Option<String>, mut input: GroupInput) -> AppResult<Group> {
        let h = self.require_unlocked().await?;
        input.validate()?;
        let gid = id.clone().unwrap_or_else(ids::new_id);
        let (g, inp) = (gid.clone(), input.clone());
        let updated = id.is_some();
        h.store
            .call(move |c| {
                if updated {
                    if !repo::groups::update(c, &g, &inp, time::now_ms())? {
                        return Err(AppError::new(ErrorCode::GroupNotFound));
                    }
                } else {
                    repo::groups::insert(c, &g, &inp, time::now_ms())?;
                }
                Ok(())
            })
            .await?;
        let lookup = gid.clone();
        h.store
            .call(move |c| repo::groups::get(c, &lookup))
            .await?
            .ok_or_else(|| AppError::new(ErrorCode::GroupNotFound))
    }

    pub async fn group_delete(&self, id: &str) -> AppResult<()> {
        let h = self.require_unlocked().await?;
        let gid = id.to_owned();
        if !h.store.call(move |c| repo::groups::delete(c, &gid)).await? {
            return Err(AppError::new(ErrorCode::GroupNotFound));
        }
        Ok(())
    }

    // ----- ~/.ssh/config import -----------------------------------------

    fn ssh_config_path() -> (PathBuf, PathBuf) {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        (home.join(".ssh/config"), home)
    }

    pub async fn ssh_config_preview(&self) -> AppResult<ImportPreviewView> {
        let (path, home) = Self::ssh_config_path();
        self.ssh_config_preview_from(path, home).await
    }

    pub(crate) async fn ssh_config_preview_from(
        &self,
        path: PathBuf,
        home: PathBuf,
    ) -> AppResult<ImportPreviewView> {
        let h = self.require_unlocked().await?;
        let existing = h.store.call(|c| repo::connections::list(c)).await?;
        let found = path.exists();
        let p = path.clone();
        let preview = tokio::task::spawn_blocking(move || config_import::preview(&p, &home))
            .await
            .map_err(|e| AppError::internal("ssh config", e))?;
        let exists = |cand: &config_import::ImportCandidate| {
            existing.iter().any(|r| {
                let c = &r.connection;
                c.import_source.as_deref() == Some(&format!("ssh_config:{}", cand.alias))
                    || (c.host.eq_ignore_ascii_case(&cand.host_name)
                        && c.port == cand.port
                        && Some(c.username.as_str()) == cand.user.as_deref())
            })
        };
        Ok(ImportPreviewView {
            config_path: path.display().to_string(),
            found,
            candidates: preview
                .candidates
                .iter()
                .map(|c| ImportCandidateView {
                    candidate: mirror(c),
                    already_exists: exists(c),
                })
                .collect(),
            warnings: mirror(&preview.warnings),
            files_read: preview.files_read,
        })
    }

    pub async fn ssh_config_import(
        &self,
        aliases: Vec<String>,
        group_id: Option<String>,
    ) -> AppResult<ImportResult> {
        let (path, home) = Self::ssh_config_path();
        self.ssh_config_import_from(path, home, aliases, group_id)
            .await
    }

    pub(crate) async fn ssh_config_import_from(
        &self,
        path: PathBuf,
        home: PathBuf,
        aliases: Vec<String>,
        group_id: Option<String>,
    ) -> AppResult<ImportResult> {
        let h = self.require_unlocked().await?;
        let preview = tokio::task::spawn_blocking(move || config_import::preview(&path, &home))
            .await
            .map_err(|e| AppError::internal("ssh config", e))?;
        let wanted: HashSet<String> = aliases.iter().map(|a| a.to_ascii_lowercase()).collect();
        let fallback_user = std::env::var("USER").unwrap_or_else(|_| "root".into());
        let mut result = ImportResult {
            created: vec![],
            skipped: vec![],
            unresolved_jumps: vec![],
        };
        let mut created_by_alias = std::collections::HashMap::new();

        for cand in preview
            .candidates
            .iter()
            .filter(|c| wanted.contains(&c.alias.to_ascii_lowercase()))
        {
            let mut auth = vec![AuthMethod::Agent];
            if cand.identity_file.is_some() {
                auth.push(AuthMethod::PublicKey);
            }
            auth.push(AuthMethod::Password);
            let input = ConnectionInput {
                name: cand.alias.clone(),
                host: cand.host_name.clone(),
                port: cand.port,
                username: cand.user.clone().unwrap_or_else(|| fallback_user.clone()),
                description: String::new(),
                group_id: group_id.clone(),
                auth_methods: auth,
                key_path: cand.identity_file.clone(),
                password: SecretUpdate::Keep,
                passphrase: SecretUpdate::Keep,
                jump_connection_id: None,
                transfer_protocol: TransferProtocol::Sftp,
                options: ConnectionOptions {
                    keepalive_secs: cand
                        .keepalive_seconds
                        .map(|s| s.clamp(5, 300))
                        .unwrap_or(10),
                    connect_timeout_secs: cand
                        .connect_timeout_seconds
                        .map(|s| s.clamp(3, 120))
                        .unwrap_or(15),
                    compression: cand.compression,
                    legacy_algorithms: false,
                },
                port_knocking: None,
                is_favorite: false,
            };
            let mut checked = input.clone();
            if let Err(e) = checked.validate() {
                let reason = e
                    .details
                    .as_ref()
                    .and_then(|d| d["field"].as_str())
                    .unwrap_or("invalid")
                    .to_owned();
                result.skipped.push(ImportSkipped {
                    alias: cand.alias.clone(),
                    reason,
                });
                continue;
            }
            let id = ids::new_id();
            let (cid, src) = (id.clone(), format!("ssh_config:{}", cand.alias));
            h.store
                .call(move |c| {
                    repo::connections::upsert(
                        c,
                        &cid,
                        &checked,
                        None,
                        None,
                        Some(&src),
                        time::now_ms(),
                    )
                })
                .await?;
            created_by_alias.insert(cand.alias.to_ascii_lowercase(), id.clone());
            result.created.push(self.row(&h, &id).await?.connection);
        }

        // Link ProxyJump aliases to saved connections (imported now or before).
        let all = h.store.call(|c| repo::connections::list(c)).await?;
        for cand in preview
            .candidates
            .iter()
            .filter(|c| wanted.contains(&c.alias.to_ascii_lowercase()))
        {
            let (Some(jump), Some(id)) = (
                &cand.proxy_jump,
                created_by_alias.get(&cand.alias.to_ascii_lowercase()),
            ) else {
                continue;
            };
            let target = created_by_alias
                .get(&jump.to_ascii_lowercase())
                .cloned()
                .or_else(|| {
                    all.iter()
                        .find(|r| {
                            r.connection.import_source.as_deref()
                                == Some(&format!("ssh_config:{jump}"))
                        })
                        .map(|r| r.connection.id.clone())
                });
            match target {
                Some(jid) if &jid != id => {
                    let (cid, j) = (id.clone(), jid.clone());
                    h.store
                        .call(move |c| {
                            c.execute(
                                "UPDATE connections SET jump_connection_id = ?2 WHERE id = ?1",
                                [&cid, &j],
                            )
                            .map(|_| ())
                            .map_err(|e| AppError::internal("jump", e))
                        })
                        .await?;
                    if let Some(c) = result.created.iter_mut().find(|c| &c.id == id) {
                        c.jump_connection_id = Some(jid);
                    }
                }
                _ => result.unresolved_jumps.push(cand.alias.clone()),
            }
        }
        let mut ev = sshm_core::activity::ActivityEvent::new(
            ActivityCategory::Application,
            "ssh_config_imported",
            Severity::Info,
            Outcome::Success,
        );
        ev = ev
            .detail("created", result.created.len())
            .detail("skipped", result.skipped.len());
        self.record(ev).await;
        Ok(result)
    }

    // ----- known hosts and agent ----------------------------------------

    pub async fn known_hosts_list(&self) -> AppResult<Vec<KnownHostEntry>> {
        self.require_unlocked().await?;
        let kh = self.known_hosts.clone();
        let entries = tokio::task::spawn_blocking(move || kh.entries())
            .await
            .map_err(|e| AppError::internal("known_hosts", e))?;
        Ok(entries
            .into_iter()
            .map(|e| KnownHostEntry {
                source: match e.source {
                    Source::System => "system",
                    Source::User => "user",
                    Source::App => "app",
                }
                .into(),
                path: e.path.display().to_string(),
                line: e.line as u32,
                host: e.host_display(),
                hashed: e.is_hashed(),
                marker: e.is_marked(),
                key_type: e.key.algorithm().to_string(),
                fingerprint: known_hosts::fingerprint(&e.key),
                removable: e.source == Source::App,
            })
            .collect())
    }

    /// Removes an entry from WorkShell's own file only.
    pub async fn known_host_remove(&self, line: u32, fingerprint: String) -> AppResult<()> {
        self.require_unlocked().await?;
        let kh = self.known_hosts.clone();
        let fp = fingerprint.clone();
        let removed = tokio::task::spawn_blocking(move || kh.remove_app_entry(line as usize, &fp))
            .await
            .map_err(|e| AppError::internal("known_hosts", e))??;
        if !removed {
            return Err(AppError::invalid("line", "not_found"));
        }
        let ev = sshm_core::activity::ActivityEvent::new(
            ActivityCategory::HostKey,
            "host_key_removed",
            Severity::Info,
            Outcome::Success,
        )
        .detail("fingerprint", fingerprint);
        self.record(ev).await;
        Ok(())
    }

    pub async fn ssh_agent_status(&self) -> AppResult<AgentStatus> {
        self.require_unlocked().await?;
        let Some(sock) = self.agent_socket.clone() else {
            return Ok(AgentStatus {
                available: false,
                identities: 0,
            });
        };
        let ids = async {
            let mut a = russh_agent::connect(&sock).await?;
            a.request_identities().await.ok()
        }
        .await;
        Ok(match ids {
            Some(v) => AgentStatus {
                available: true,
                identities: v.len() as u32,
            },
            None => AgentStatus {
                available: false,
                identities: 0,
            },
        })
    }

    /// Label helper used by commands.
    #[allow(dead_code)]
    pub(crate) fn label(c: &Connection) -> String {
        label_of(c)
    }
}

/// Thin wrapper so this module does not depend on russh types directly.
mod russh_agent {
    pub async fn connect(
        path: &std::path::Path,
    ) -> Option<sshm_ssh::agent::AgentClient<tokio::net::UnixStream>> {
        sshm_ssh::agent::AgentClient::connect_uds(path).await.ok()
    }
}

/// Converts between the engine's types and their IPC mirrors (same JSON shape).
fn mirror<A: serde::Serialize, B: serde::de::DeserializeOwned>(a: &A) -> B {
    serde_json::from_value(serde_json::to_value(a).expect("serialisable"))
        .expect("IPC mirror matches engine type")
}
