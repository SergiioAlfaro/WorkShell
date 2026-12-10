//! File panels: local file system and the remote SFTP browser (RF-FT-01/02).

use std::collections::HashMap;
use std::sync::Mutex;

use sshm_core::activity::{ActivityCategory, ActivityEvent, Outcome, Severity};
use sshm_core::model::TransferProtocol;
use sshm_core::{AppError, AppResult, ErrorCode};
use sshm_transfer::model::Listing;
use sshm_transfer::{RemoteFs, local, scp};

use crate::model::RemoteOpened;
use crate::state::AppState;

/// Holder name of the remote panel in the session.
pub(crate) fn browser_holder(session_id: &str) -> String {
    format!("browser:{session_id}")
}

/// The remote panel of a session: an SFTP channel, or SCP-only mode
/// (the server has no SFTP or the connection asks for SCP): no listing.
#[derive(Clone)]
enum Browser {
    Sftp(RemoteFs),
    Scp { home: String },
}

/// One browsing channel per session (transfers open their own).
#[derive(Default)]
pub struct Browsers {
    open: Mutex<HashMap<String, Browser>>,
}

impl Browsers {
    fn get(&self, session_id: &str) -> AppResult<RemoteFs> {
        match self.open.lock().expect("browsers").get(session_id).cloned() {
            Some(Browser::Sftp(fs)) => Ok(fs),
            Some(Browser::Scp { .. }) => Err(AppError::new(ErrorCode::SftpUnavailable)),
            None => Err(AppError::new(ErrorCode::SessionNotFound)),
        }
    }

    fn take(&self, session_id: &str) -> Option<Browser> {
        self.open.lock().expect("browsers").remove(session_id)
    }

    fn drain(&self) -> Vec<String> {
        self.open
            .lock()
            .expect("browsers")
            .drain()
            .map(|(k, _)| k)
            .collect()
    }
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> sshm_transfer::FsResult<T> + Send + 'static,
) -> AppResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| AppError::internal("blocking task", e))?
        .map_err(AppError::from)
}

impl AppState {
    /// The remote panel belongs to the window, which is torn down on lock:
    /// release its channels (transfers keep their own).
    pub(crate) async fn close_all_browsers(&self) {
        for session_id in self.browsers.drain() {
            self.session_release(&session_id, &browser_holder(&session_id))
                .await;
        }
    }

    // ----- local -------------------------------------------------------

    pub async fn local_home(&self) -> AppResult<String> {
        self.require_unlocked().await?;
        local::home().map_err(Into::into)
    }

    pub async fn local_list(&self, path: String) -> AppResult<Listing> {
        self.require_unlocked().await?;
        blocking(move || local::list(&path)).await
    }

    pub async fn local_mkdir(&self, parent: String, name: String) -> AppResult<String> {
        self.require_unlocked().await?;
        blocking(move || local::mkdir(&parent, &name)).await
    }

    pub async fn local_rename(&self, path: String, new_name: String) -> AppResult<String> {
        self.require_unlocked().await?;
        blocking(move || local::rename(&path, &new_name)).await
    }

    /// To the trash, or permanently if asked (after a second confirmation).
    pub async fn local_delete(&self, paths: Vec<String>, permanently: bool) -> AppResult<()> {
        self.require_unlocked().await?;
        let n = paths.len();
        let result = blocking(move || local::delete(&paths, permanently)).await;
        let mut ev = ActivityEvent::new(
            ActivityCategory::FileOperation,
            if permanently {
                "local_deleted"
            } else {
                "local_trashed"
            },
            if result.is_ok() {
                Severity::Info
            } else {
                Severity::Warning
            },
            if result.is_ok() {
                Outcome::Success
            } else {
                Outcome::Failure
            },
        )
        .detail("count", n);
        if let Err(e) = &result {
            ev = ev.detail("code", serde_json::to_value(e.code).unwrap_or_default());
        }
        self.record(ev).await;
        result
    }

    // ----- remote ------------------------------------------------------

    /// Opens the remote panel on a connected session: an SFTP channel, or
    /// SCP-only mode when the connection asks for SCP or the server has no
    /// SFTP (RF-FT-12).
    pub async fn remote_open(
        &self,
        session_id: &str,
        adopt_session: bool,
    ) -> AppResult<RemoteOpened> {
        let h = self.require_unlocked().await?;
        let holder = browser_holder(session_id);
        let (info, ssh) = self.sessions.retain(session_id, &holder, adopt_session)?;
        let cid = info.connection_id.clone();
        let wanted = h
            .store
            .call(move |c| sshm_storage::repo::connections::get(c, &cid))
            .await?
            .map(|r| r.connection.transfer_protocol)
            .unwrap_or_default();
        let existing = self
            .browsers
            .open
            .lock()
            .expect("browsers")
            .get(session_id)
            .cloned();
        let browser = match existing {
            Some(b) => b,
            None => {
                let sftp = if wanted == TransferProtocol::Sftp {
                    ssh.sftp().await.ok()
                } else {
                    None
                };
                let made = match sftp {
                    Some(sftp) => Ok(Browser::Sftp(RemoteFs::new(sftp))),
                    None => match scp::check_available(&ssh).await {
                        Ok(()) => scp::remote_home(&ssh)
                            .await
                            .map(|home| Browser::Scp { home })
                            .map_err(AppError::from),
                        Err(_) if wanted == TransferProtocol::Sftp => {
                            Err(AppError::new(ErrorCode::SftpUnavailable))
                        }
                        Err(e) => Err(AppError::from(e)),
                    },
                };
                match made {
                    Ok(b) => {
                        self.browsers
                            .open
                            .lock()
                            .expect("browsers")
                            .insert(session_id.to_owned(), b.clone());
                        b
                    }
                    Err(e) => {
                        self.session_release(session_id, &holder).await;
                        return Err(e);
                    }
                }
            }
        };
        let (protocol, home) = match &browser {
            Browser::Sftp(fs) => (TransferProtocol::Sftp, fs.home().await?),
            Browser::Scp { home } => (TransferProtocol::Scp, home.clone()),
        };
        Ok(RemoteOpened {
            session_id: info.id,
            protocol,
            connection_id: info.connection_id,
            label: info.label,
            home,
        })
    }

    /// Closes the remote panel (the session closes too if it was opened for it).
    pub async fn remote_close(&self, session_id: &str) -> AppResult<()> {
        self.require_unlocked().await?;
        drop(self.browsers.take(session_id));
        self.session_release(session_id, &browser_holder(session_id))
            .await;
        Ok(())
    }

    pub async fn remote_list(&self, session_id: &str, path: &str) -> AppResult<Listing> {
        self.require_unlocked().await?;
        Ok(self.browsers.get(session_id)?.list(path).await?)
    }

    pub async fn remote_mkdir(
        &self,
        session_id: &str,
        parent: &str,
        name: &str,
    ) -> AppResult<String> {
        self.require_unlocked().await?;
        Ok(self.browsers.get(session_id)?.mkdir(parent, name).await?)
    }

    pub async fn remote_rename(
        &self,
        session_id: &str,
        path: &str,
        new_name: &str,
    ) -> AppResult<String> {
        self.require_unlocked().await?;
        Ok(self
            .browsers
            .get(session_id)?
            .rename(path, new_name)
            .await?)
    }

    /// Deletes recursively. For sensitive groups the UI makes the user type
    /// the server name; the backend checks it too (`confirm_name`).
    pub async fn remote_delete(
        &self,
        session_id: &str,
        paths: Vec<String>,
        confirm_name: Option<String>,
    ) -> AppResult<()> {
        let h = self.require_unlocked().await?;
        let fs = self.browsers.get(session_id)?;
        let info = self
            .sessions
            .list()
            .into_iter()
            .find(|s| s.id == session_id)
            .ok_or_else(|| AppError::new(ErrorCode::SessionNotFound))?;
        let cid = info.connection_id.clone();
        let conn = h
            .store
            .call(move |c| sshm_storage::repo::connections::get(c, &cid))
            .await?
            .map(|r| r.connection);
        if let Some(c) = &conn
            && let Some(gid) = c.group_id.clone()
        {
            let sensitive = h
                .store
                .call(move |db| sshm_storage::repo::groups::get(db, &gid))
                .await?
                .is_some_and(|g| g.is_sensitive);
            if sensitive && confirm_name.as_deref() != Some(c.name.as_str()) {
                return Err(AppError::new(ErrorCode::ConfirmationRequired));
            }
        }
        let n = paths.len();
        let result = fs.delete(&paths).await.map_err(AppError::from);
        let mut ev = ActivityEvent::new(
            ActivityCategory::FileOperation,
            "remote_deleted",
            if result.is_ok() {
                Severity::Info
            } else {
                Severity::Warning
            },
            if result.is_ok() {
                Outcome::Success
            } else {
                Outcome::Failure
            },
        )
        .detail("count", n);
        ev.connection_id = Some(info.connection_id.clone());
        ev.connection_label = Some(info.label.clone());
        ev.session_id = Some(info.id.clone());
        if let Err(e) = &result {
            ev = ev.detail("code", serde_json::to_value(e.code).unwrap_or_default());
        }
        self.record(ev).await;
        result
    }
}
