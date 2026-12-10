//! Actor that owns the database connection on a dedicated thread.

use std::sync::mpsc;
use std::thread::JoinHandle;

use rusqlite::Connection;
use sshm_core::{AppError, AppResult, ErrorCode};
use tokio::sync::oneshot;

use crate::database::Database;

type Job = Box<dyn FnOnce(&mut Connection) + Send>;

/// Handle to the storage thread. Dropping it closes the database, which
/// also makes SQLCipher wipe its copy of the key.
pub struct Store {
    tx: Option<mpsc::Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

impl Store {
    pub fn spawn(mut db: Database) -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        let thread = std::thread::Builder::new()
            .name("sshm-storage".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    job(db.conn());
                }
                // `db` dropped here: connection closed.
            })
            .expect("spawn storage thread");
        Self {
            tx: Some(tx),
            thread: Some(thread),
        }
    }

    /// Runs `f` on the storage thread and returns its result.
    pub async fn call<R, F>(&self, f: F) -> AppResult<R>
    where
        R: Send + 'static,
        F: FnOnce(&mut Connection) -> AppResult<R> + Send + 'static,
    {
        let (reply_tx, reply_rx) = oneshot::channel();
        let job: Job = Box::new(move |conn| {
            let _ = reply_tx.send(f(conn));
        });
        self.tx
            .as_ref()
            .ok_or_else(|| AppError::new(ErrorCode::StorageError))?
            .send(job)
            .map_err(|_| AppError::new(ErrorCode::StorageError))?;
        reply_rx
            .await
            .map_err(|_| AppError::new(ErrorCode::StorageError))?
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn runs_jobs_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db"), &[1u8; 32]).unwrap();
        let store = Store::spawn(db);
        store
            .call(|c| {
                c.execute("INSERT INTO settings VALUES ('a', '1', 0)", [])
                    .map(|_| ())
                    .map_err(|e| AppError::internal("t", e))
            })
            .await
            .unwrap();
        let v: String = store
            .call(|c| {
                c.query_row("SELECT value FROM settings WHERE key='a'", [], |r| r.get(0))
                    .map_err(|e| AppError::internal("t", e))
            })
            .await
            .unwrap();
        assert_eq!(v, "1");
    }
}
