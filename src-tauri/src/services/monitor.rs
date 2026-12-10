//! Remote Monitor (RF-MON): periodic sampling per session with the closed
//! probe catalogue of `sshm-monitor` (ARCHITECTURE §6.4, ADR-40).
//!
//! The interface only chooses *which session* to watch; the command run on
//! the server is always a catalogue script built in the backend. Sampling
//! runs only while the window shows the monitor (it calls `monitor_stop`
//! when the view is hidden) and never while the application is locked.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::Serialize;
use sshm_core::{AppError, AppResult, ErrorCode};
use sshm_monitor::{Runner, Sample, Sampler};
use sshm_ssh::client::SshSession;
use sshm_transfer::CancellationToken;
use ts_rs::TS;

use crate::state::AppState;

/// Longest a probe may take before the sample counts as failed.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// Most output read from one probe.
const PROBE_MAX_OUTPUT: usize = 512 * 1024;

pub(crate) fn monitor_holder(session_id: &str) -> String {
    format!("monitor:{session_id}")
}

/// What the monitor sends to the window, in order.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum MonitorEvent {
    Sample {
        sample: Box<Sample>,
    },
    /// The probe could not run this time (timeout, channel refused). The
    /// window keeps the previous sample but shows it as old.
    ProbeFailed {
        code: ErrorCode,
        #[ts(type = "number")]
        at: i64,
    },
    /// The session closed or dropped: sampling stopped.
    Ended,
}

/// Where events go (a Tauri channel in the app, a recorder in tests).
pub trait MonitorSink: Send + Sync + 'static {
    /// False once the receiver is gone.
    fn send(&self, event: MonitorEvent) -> bool;
}

struct Running {
    cancel: CancellationToken,
    generation: u64,
}

#[derive(Default)]
pub struct Monitors {
    running: Mutex<HashMap<String, Running>>,
    generation: AtomicU64,
    /// `exec` channels opened by the monitor since start (RF-MON-02 checks).
    execs: Arc<AtomicU64>,
}

impl Monitors {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn exec_count(&self) -> u64 {
        self.execs.load(Ordering::SeqCst)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn active(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .running
            .lock()
            .expect("monitors")
            .keys()
            .cloned()
            .collect();
        v.sort();
        v
    }

    fn stop(&self, session_id: &str) -> bool {
        match self.running.lock().expect("monitors").remove(session_id) {
            Some(r) => {
                r.cancel.cancel();
                true
            }
            None => false,
        }
    }

    fn drain(&self) -> Vec<String> {
        let mut map = self.running.lock().expect("monitors");
        map.drain()
            .map(|(k, r)| {
                r.cancel.cancel();
                k
            })
            .collect()
    }
}

struct SshRunner {
    ssh: Arc<SshSession>,
    execs: Arc<AtomicU64>,
}

impl Runner for SshRunner {
    type Error = AppError;
    async fn run(&self, command: String) -> Result<Vec<u8>, AppError> {
        self.execs.fetch_add(1, Ordering::SeqCst);
        self.ssh
            .exec_output(&command, PROBE_TIMEOUT, PROBE_MAX_OUTPUT)
            .await
            .map(|(_, out)| out)
            .map_err(AppError::from)
    }
}

pub const MONITOR_INTERVAL_MIN: u32 = 2;
pub const MONITOR_INTERVAL_MAX: u32 = 60;

impl AppState {
    /// Starts (or restarts) sampling a session. `adopt_session`: the session
    /// was opened for the monitor and closes when it stops.
    pub async fn monitor_start(
        self: &Arc<Self>,
        session_id: &str,
        adopt_session: bool,
        sink: Arc<dyn MonitorSink>,
    ) -> AppResult<()> {
        self.require_unlocked().await?;
        let interval = self.settings_snapshot().await.monitor_interval_seconds;
        let interval = Duration::from_secs(u64::from(
            interval.clamp(MONITOR_INTERVAL_MIN, MONITOR_INTERVAL_MAX),
        ));
        let holder = monitor_holder(session_id);
        let (_, ssh) = self.sessions.retain(session_id, &holder, adopt_session)?;
        let cancel = CancellationToken::new();
        let generation = self.monitors.generation.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(old) = self.monitors.running.lock().expect("monitors").insert(
            session_id.to_owned(),
            Running {
                cancel: cancel.clone(),
                generation,
            },
        ) {
            old.cancel.cancel();
        }
        let runner = SshRunner {
            ssh: ssh.clone(),
            execs: self.monitors.execs.clone(),
        };
        let st = self.clone();
        let sid = session_id.to_owned();
        tokio::spawn(async move {
            let mut sampler = Sampler::new();
            let mut ticker = tokio::time::interval(interval);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let ended = loop {
                tokio::select! {
                    _ = cancel.cancelled() => break false,
                    _ = ticker.tick() => {}
                }
                // Never sample while locked (the lock also cancels us; this
                // closes the race with a tick already due).
                if !st.is_unlocked().await {
                    break false;
                }
                let result = tokio::select! {
                    _ = cancel.cancelled() => break false,
                    r = sampler.sample(&runner) => r,
                };
                let event = match result {
                    Ok(sample) => MonitorEvent::Sample {
                        sample: Box::new(sample),
                    },
                    Err(_) if ssh.is_closed() => break true,
                    Err(e) => MonitorEvent::ProbeFailed {
                        code: e.code,
                        at: sshm_core::time::now_ms(),
                    },
                };
                if cancel.is_cancelled() || !sink.send(event) {
                    break false;
                }
            };
            if ended {
                sink.send(MonitorEvent::Ended);
            }
            // Only the current run unregisters itself (a restart replaced it).
            let mine = {
                let mut map = st.monitors.running.lock().expect("monitors");
                match map.get(&sid) {
                    Some(r) if r.generation == generation => {
                        map.remove(&sid);
                        true
                    }
                    _ => false,
                }
            };
            if mine || ended {
                st.session_release(&sid, &monitor_holder(&sid)).await;
            }
        });
        Ok(())
    }

    pub async fn monitor_stop(&self, session_id: &str) -> AppResult<()> {
        self.require_unlocked().await?;
        if !sshm_core::ids::is_valid_id(session_id) {
            return Err(AppError::invalid("sessionId", "invalid"));
        }
        if self.monitors.stop(session_id) {
            self.session_release(session_id, &monitor_holder(session_id))
                .await;
        }
        Ok(())
    }

    /// Lock, reset: nothing is sampled while the application is locked.
    pub(crate) async fn stop_all_monitors(&self) {
        for sid in self.monitors.drain() {
            self.session_release(&sid, &monitor_holder(&sid)).await;
        }
    }
}
