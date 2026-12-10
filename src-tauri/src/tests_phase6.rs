//! Phase 6 acceptance tests at the application layer: monitor sampling,
//! pausing and locking; history queries, export, retention and the command
//! history. `ssh` tests need the OpenSSH test servers (`SSHM_TEST_SSH=1`).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::model::{AppSettings, LockReason};
use crate::services::monitor::{MonitorEvent, MonitorSink};
use crate::tests_phase3::{PW, auto_answer, ssh_enabled, unlocked};
use crate::tests_phase4::{accept, connected_session};

#[derive(Default)]
struct Recorder(Mutex<Vec<MonitorEvent>>);

impl MonitorSink for Recorder {
    fn send(&self, event: MonitorEvent) -> bool {
        self.0.lock().unwrap().push(event);
        true
    }
}

impl Recorder {
    fn samples(&self) -> usize {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, MonitorEvent::Sample { .. }))
            .count()
    }
}

async fn fast_monitor(st: &Arc<crate::state::AppState>) {
    let s = AppSettings {
        monitor_interval_seconds: 2,
        ..st.settings_get().await.unwrap()
    };
    st.settings_update(s).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn ssh_monitor_samples_pauses_and_never_runs_while_locked() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let _answers = auto_answer(st.clone(), events.clone(), accept());
    fast_monitor(&st).await;
    let sid = connected_session(&st, &events, 2202).await;

    let rec = Arc::new(Recorder::default());
    st.monitor_start(&sid, false, rec.clone()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(4500)).await;
    let n = rec.samples();
    assert!((2..=4).contains(&n), "samples in 4.5 s at 2 s: {n}");
    // Normal samples need one exec each.
    assert_eq!(st.monitors.exec_count(), n as u64);
    {
        let ev = rec.0.lock().unwrap();
        let MonitorEvent::Sample { sample } = &ev[ev.len() - 1] else {
            panic!()
        };
        assert!(sample.cpu.value().is_some(), "second sample has CPU");
        assert!(sample.memory.value().is_some() && sample.disks.value().is_some());
    }

    // Hidden view: the window stops the monitor; no exec runs any more.
    st.monitor_stop(&sid).await.unwrap();
    let after_stop = st.monitors.exec_count();
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(
        st.monitors.exec_count(),
        after_stop,
        "paused: no exec channels"
    );
    assert!(st.monitors.active().is_empty());

    // Lock while sampling: it stops, and nothing runs while locked.
    st.monitor_start(&sid, false, rec.clone()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(st.lock(LockReason::Manual).await);
    let at_lock = st.monitors.exec_count();
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(
        st.monitors.exec_count(),
        at_lock,
        "locked: no exec channels"
    );
    assert!(st.monitors.active().is_empty());
    // The session survived (Q-03) and the monitor can start again.
    st.unlock(secrecy::SecretString::from(PW.to_owned()))
        .await
        .unwrap();
    st.monitor_start(&sid, false, rec.clone()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(st.monitors.exec_count() > at_lock);
    st.monitor_stop(&sid).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn ssh_monitor_session_opened_for_it_closes_with_it() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let _answers = auto_answer(st.clone(), events.clone(), accept());
    let sid = connected_session(&st, &events, 2201).await;
    let rec = Arc::new(Recorder::default());
    st.monitor_start(&sid, true, rec.clone()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    st.monitor_stop(&sid).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        st.sessions.list().iter().all(|s| s.id != sid),
        "adopted session closed with its last user"
    );
    // Stopping twice or an unknown id is harmless; a bad id is rejected.
    st.monitor_stop(&sid).await.unwrap();
    assert!(st.monitor_stop("not-an-id").await.is_err());
}

/// The IPC contract: whatever the window sends, the server only ever runs
/// catalogue scripts. An extra "command" argument is ignored.
#[tokio::test(flavor = "multi_thread")]
async fn ssh_monitor_ignores_any_command_from_the_frontend() {
    if !ssh_enabled() {
        return;
    }
    use tauri::ipc::{CallbackFn, InvokeBody};
    use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder};
    use tauri::webview::InvokeRequest;

    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let _answers = auto_answer(st.clone(), events.clone(), accept());
    fast_monitor(&st).await;
    let sid = connected_session(&st, &events, 2202).await;
    let marker = format!("/tmp/sshm-pwned-{}", sshm_core::time::now_ms());
    let app = crate::configure(mock_builder(), st.clone())
        .build(tauri::generate_context!())
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let body = serde_json::json!({
        "sessionId": sid,
        "adoptSession": false,
        "events": "__CHANNEL__:9",
        "command": format!("touch {marker}"),
        "script": format!("touch {marker}"),
        "sources": ["touch"],
    });
    let res = tokio::task::block_in_place(|| {
        get_ipc_response(
            &webview,
            InvokeRequest {
                cmd: "monitor_start".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "tauri://localhost".parse().unwrap(),
                body: InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
    });
    assert!(res.is_ok(), "{res:?}");
    tokio::time::sleep(Duration::from_millis(4500)).await;
    assert!(st.monitors.exec_count() >= 1, "it did sample");
    st.monitor_stop(&sid).await.unwrap();
    let out = std::process::Command::new("docker")
        .args(["exec", "sshm-test-ubuntu2404-1", "ls", &marker])
        .output();
    if let Ok(o) = out {
        assert!(!o.status.success(), "the marker file must not exist");
    }
}

// ----- history --------------------------------------------------------------

use sshm_core::activity::{
    ActivityCategory, ActivityEvent, ActivityQuery, ClearScope, Outcome, Severity,
};
use sshm_storage::repo;

use crate::services::history::ExportFormat;

async fn insert_raw(st: &crate::state::AppState, sql: &'static str) {
    let h = st.require_unlocked().await.unwrap();
    h.store
        .call(move |c| {
            c.execute_batch(sql)
                .map_err(|e| sshm_core::AppError::internal("sql", e))
        })
        .await
        .unwrap();
}

pub(crate) async fn command_count(st: &crate::state::AppState) -> u32 {
    let h = st.require_unlocked().await.unwrap();
    h.store.call(|c| repo::commands::count(c)).await.unwrap()
}

pub(crate) async fn enable_commands(st: &crate::state::AppState, on: bool) {
    let s = AppSettings {
        command_history_enabled: on,
        ..st.settings_get().await.unwrap()
    };
    st.settings_update(s).await.unwrap();
}

#[tokio::test]
async fn export_never_contains_secrets_and_commands_only_on_request() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let (st, _events) = unlocked(dir.path()).await;
    let mut e = ActivityEvent::new(
        ActivityCategory::Transfer,
        "transfer_finished",
        Severity::Info,
        Outcome::Success,
    )
    .detail("path", "=HYPERLINK(\"http://x\")");
    e.connection_label = Some("web, \"prod\"".into());
    st.record(e).await;
    // A row that bypassed the sanitiser (e.g. written by an older version).
    insert_raw(
        &st,
        r#"INSERT INTO activity_events (id, occurred_at, category, action, severity, outcome, details)
           VALUES ('0190f2b8-6c1e-7a5b-9f0e-000000000001', CAST(strftime('%s','now') AS INTEGER) * 1000, 'error', 'legacy', 'error', 'failure',
                   '{"ssh_password":"SSHM-LEAK-1","private_key":"SSHM-LEAK-2","code":"X"}')"#,
    )
    .await;
    enable_commands(&st, true).await;
    st.record_command(
        "c".into(),
        "web".into(),
        "s".into(),
        "echo SSHM-CMD-MARKER".into(),
    )
    .await;
    assert_eq!(command_count(&st).await, 1);

    for format in [ExportFormat::Csv, ExportFormat::Json] {
        let p = dir.path().join(format!("plain-{format:?}"));
        let r = st
            .activity_export_to(p.clone(), format, ActivityQuery::default(), false)
            .await
            .unwrap();
        assert!(r.events >= 2 && r.commands == 0);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(
            !text.contains("SSHM-LEAK"),
            "{format:?}: secret-looking keys dropped"
        );
        assert!(
            !text.contains("SSHM-CMD-MARKER"),
            "{format:?}: commands not exported by default"
        );
        assert!(text.contains("legacy"));
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
        if format == ExportFormat::Csv {
            assert!(text.starts_with("occurred_at,category,action"));
            assert!(text.contains("\"web, \"\"prod\"\"\""), "CSV quoting");
            assert!(!text.contains(",=HYPERLINK"), "formula neutralised");
        } else {
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert!(v["events"].as_array().unwrap().len() >= 2);
            assert!(v.get("commands").is_none());
        }
        let p = dir.path().join(format!("with-{format:?}"));
        let r = st
            .activity_export_to(p.clone(), format, ActivityQuery::default(), true)
            .await
            .unwrap();
        assert_eq!(r.commands, 1);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(
            text.contains("SSHM-CMD-MARKER"),
            "explicit request includes them"
        );
        assert!(!text.contains("SSHM-LEAK"));
    }
    // Filters apply to the export as well.
    let p = dir.path().join("filtered.json");
    let q = ActivityQuery {
        categories: vec![ActivityCategory::Error],
        ..Default::default()
    };
    let r = st
        .activity_export_to(p, ExportFormat::Json, q, false)
        .await
        .unwrap();
    assert_eq!(r.events, 1);
    assert!(
        st.activity_export_to(
            "relative.csv".into(),
            ExportFormat::Csv,
            ActivityQuery::default(),
            false
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn command_history_switch_and_clear() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _events) = unlocked(dir.path()).await;
    // Off by default: nothing is recorded.
    assert!(!st.settings_get().await.unwrap().command_history_enabled);
    st.record_command("c".into(), "web".into(), "s".into(), "ls".into())
        .await;
    assert_eq!(command_count(&st).await, 0);
    enable_commands(&st, true).await;
    for i in 0..3 {
        st.record_command("c".into(), "web".into(), "s".into(), format!("cmd {i}"))
            .await;
    }
    st.record_command("c".into(), "db".into(), "s".into(), "psql".into())
        .await;
    let h = st.command_history(None, String::new()).await.unwrap();
    assert_eq!((h.enabled, h.stored, h.entries.len()), (true, 4, 4));
    assert_eq!(h.entries[0].command, "psql", "newest first");
    let h = st
        .command_history(Some("web".into()), "CMD 1".into())
        .await
        .unwrap();
    assert_eq!(h.entries.len(), 1);
    // Stored encrypted: the plaintext is not in the database file.
    let h2 = st.require_unlocked().await.unwrap();
    let raw: Vec<Vec<u8>> = h2
        .store
        .call(|c| {
            let mut s = c.prepare("SELECT ciphertext FROM command_history").unwrap();
            let rows = s.query_map([], |r| r.get(0)).unwrap();
            Ok(rows.map(Result::unwrap).collect())
        })
        .await
        .unwrap();
    assert!(
        raw.iter()
            .all(|b| !String::from_utf8_lossy(b).contains("cmd"))
    );
    // Turned off: recording stops at once.
    enable_commands(&st, false).await;
    st.record_command("c".into(), "web".into(), "s".into(), "after".into())
        .await;
    assert_eq!(command_count(&st).await, 4);
    // Clear removes every row.
    assert_eq!(st.command_history_clear().await.unwrap(), 4);
    assert_eq!(command_count(&st).await, 0);
    // Locked: nothing is recorded either.
    enable_commands(&st, true).await;
    st.lock(LockReason::Manual).await;
    st.record_command("c".into(), "web".into(), "s".into(), "locked".into())
        .await;
    st.unlock(secrecy::SecretString::from(PW.to_owned()))
        .await
        .unwrap();
    assert_eq!(command_count(&st).await, 0);
}

#[tokio::test]
async fn retention_purges_old_events_and_commands() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _events) = unlocked(dir.path()).await;
    let day = 86_400_000i64;
    let now = sshm_core::time::now_ms();
    for age in [1i64, 29, 31, 400] {
        st.record(
            ActivityEvent::new(
                ActivityCategory::Application,
                "probe",
                Severity::Info,
                Outcome::Success,
            )
            .detail("age", age)
            .at(now - age * day),
        )
        .await;
    }
    enable_commands(&st, true).await;
    st.record_command("c".into(), "web".into(), "s".into(), "new".into())
        .await;
    insert_raw(
        &st,
        "INSERT INTO command_history (id, connection_label, recorded_at, ciphertext, nonce)
         VALUES ('old', 'web', 1000, x'00', zeroblob(24))",
    )
    .await;
    let s = AppSettings {
        history_retention_days: 30,
        command_history_retention_days: 7,
        ..st.settings_get().await.unwrap()
    };
    st.settings_update(s).await.unwrap(); // applies retention
    let q = ActivityQuery {
        text: "probe".into(),
        ..Default::default()
    };
    let ages: Vec<i64> = st
        .activity_query(q)
        .await
        .unwrap()
        .events
        .iter()
        .map(|e| e.details["age"].as_i64().unwrap())
        .collect();
    assert_eq!(ages, vec![1, 29]);
    assert_eq!(command_count(&st).await, 1);
    // Clearing by date and "all", recorded as an event.
    assert!(
        st.activity_clear(ClearScope::OlderThan {
            before: now - 10 * day
        })
        .await
        .unwrap()
            >= 1
    );
    st.activity_clear(ClearScope::All).await.unwrap();
    let page = st.activity_query(ActivityQuery::default()).await.unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.events[0].action, "history_cleared");
    assert!(
        st.activity_query(ActivityQuery {
            text: "x".repeat(300),
            ..Default::default()
        })
        .await
        .is_err()
    );
    assert!(st.activity_get("nope").await.is_err());
}

/// Typing in a real terminal: echoed commands are recorded, a password typed
/// with echo off is not, and turning the setting off stops recording.
#[tokio::test(flavor = "multi_thread")]
async fn ssh_command_history_from_a_real_terminal() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let _answers = auto_answer(st.clone(), events.clone(), accept());
    let sid = connected_session(&st, &events, 2202).await;
    enable_commands(&st, true).await;
    let t = st.terminal_open(&sid, 120, 30, false).await.unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await; // prompt
    let typ = |s: &str| {
        let st = st.clone();
        let id = t.id.clone();
        let s = s.to_owned();
        async move {
            for chunk in s.as_bytes().chunks(3) {
                st.terminal_input(&id, chunk.to_vec()).await.unwrap();
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        }
    };
    typ("echo sshm-cmd-one\r").await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    typ("read -s -p 'Password: ' X\r").await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    typ("SSHM-TOPSECRET\r").await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    typ("vim -u NONE\r").await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    typ("iSSHM-IN-EDITOR\x1b:q!\r").await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    enable_commands(&st, false).await;
    typ("echo sshm-after-off\r").await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    enable_commands(&st, true).await;
    let cmds: Vec<String> = st
        .command_history(None, String::new())
        .await
        .unwrap()
        .entries
        .into_iter()
        .rev()
        .map(|e| e.command)
        .collect();
    assert_eq!(
        cmds,
        vec![
            "echo sshm-cmd-one",
            "read -s -p 'Password: ' X",
            "vim -u NONE"
        ],
        "password, editor text and lines typed while off are not recorded"
    );
    st.terminal_close(&t.id).await.unwrap();
}

/// A probe that cannot run (server frozen) is reported as failed — the
/// window then shows the previous sample as old — and sampling resumes.
#[tokio::test(flavor = "multi_thread")]
async fn docker_frozen_server_reports_probe_failures_then_recovers() {
    if !(ssh_enabled() && std::env::var("SSHM_TEST_DOCKER").as_deref() == Ok("1")) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let _answers = auto_answer(st.clone(), events.clone(), accept());
    fast_monitor(&st).await;
    let sid = connected_session(&st, &events, 2207).await;
    let rec = Arc::new(Recorder::default());
    st.monitor_start(&sid, false, rec.clone()).await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(rec.samples() >= 1);
    let docker = |a: &str| {
        std::process::Command::new("docker")
            .args([a, "sshm-test-monitor-lab-1"])
            .status()
            .unwrap()
    };
    docker("pause");
    let frozen_at = rec.samples();
    tokio::time::sleep(Duration::from_secs(14)).await;
    let during = rec.samples();
    docker("unpause");
    let failed = rec
        .0
        .lock()
        .unwrap()
        .iter()
        .any(|e| matches!(e, MonitorEvent::ProbeFailed { .. }));
    assert!(failed, "a probe timed out while the server was frozen");
    assert_eq!(during, frozen_at, "no sample invented while frozen");
    tokio::time::sleep(Duration::from_secs(8)).await;
    assert!(rec.samples() > frozen_at, "sampling resumed");
    st.monitor_stop(&sid).await.unwrap();
}
