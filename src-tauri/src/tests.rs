//! Integration tests of the application layer (Phase 2 acceptance).

use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use secrecy::SecretString;
use sshm_core::ErrorCode;
use sshm_core::paths::AppPaths;
use sshm_vault::KdfParams;

use crate::command_list::{ALL_COMMANDS, PROTECTED_COMMANDS, PUBLIC_COMMANDS};
use crate::model::{AppSettings, LockReason, VaultStateName};
use crate::state::{AppState, KdfPolicy};

/// Unique marker used as password: must never appear in any file or log.
const MARKER_PASSWORD: &str = "SSHM-MARKER-7f3a9c-correct horse";
const OTHER_PASSWORD: &str = "SSHM-MARKER-b81e44-battery staple";

fn s(p: &str) -> SecretString {
    SecretString::from(p.to_owned())
}

fn new_state(root: &Path) -> Arc<AppState> {
    Arc::new(
        AppState::new(
            AppPaths::under(root),
            KdfPolicy::Fixed(KdfParams::insecure_for_tests()),
        )
        .unwrap(),
    )
}

// ----- captured logs -----------------------------------------------------

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);
impl Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn captured_logs() -> &'static LogBuffer {
    static LOGS: OnceLock<LogBuffer> = OnceLock::new();
    LOGS.get_or_init(|| {
        let buf = LogBuffer::default();
        let writer = buf.clone();
        let _ = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(move || writer.clone())
            .try_init();
        buf
    })
}

fn files_contain(dir: &Path, needle: &[u8]) -> Vec<String> {
    let mut hits = vec![];
    for entry in walk(dir) {
        let bytes = std::fs::read(&entry).unwrap_or_default();
        if bytes.windows(needle.len()).any(|w| w == needle) {
            hits.push(entry.display().to_string());
        }
    }
    hits
}

fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p))
            } else {
                out.push(p)
            }
        }
    }
    out
}

// ----- tests -------------------------------------------------------------

#[test]
fn every_command_is_classified_once() {
    let public: HashSet<_> = PUBLIC_COMMANDS.iter().collect();
    let protected: HashSet<_> = PROTECTED_COMMANDS.iter().collect();
    let all: HashSet<_> = ALL_COMMANDS.iter().collect();
    assert!(public.is_disjoint(&protected));
    assert_eq!(
        public.union(&protected).copied().collect::<HashSet<_>>(),
        all
    );
    assert_eq!(all.len(), ALL_COMMANDS.len(), "no duplicates");
}

#[tokio::test]
async fn full_lifecycle() {
    let dir = tempfile::tempdir().unwrap();
    let st = new_state(dir.path());
    assert_eq!(
        st.vault_status().await.unwrap().state,
        VaultStateName::Uninitialized
    );

    let e = st
        .initialize(s(MARKER_PASSWORD), s("different password 1"))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::PasswordMismatch);
    let e = st.initialize(s("short"), s("short")).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::PasswordPolicy);

    st.initialize(s(MARKER_PASSWORD), s(MARKER_PASSWORD))
        .await
        .unwrap();
    assert_eq!(
        st.vault_status().await.unwrap().state,
        VaultStateName::Unlocked
    );

    let new_settings = AppSettings {
        auto_lock_minutes: 30,
        keep_sessions_on_lock: true,
        history_retention_days: 90,
        transfers_max_parallel: 2,
        transfers_auto_retry: false,
        monitor_interval_seconds: 10,
        command_history_enabled: true,
        command_history_retention_days: 60,
        terminal_font: crate::model::TerminalFont::SystemMonospace,
        terminal_font_size: 16,
        terminal_scrollback: 10_000,
        terminal_cursor: crate::model::CursorStyle::Bar,
        terminal_cursor_blink: false,
        terminal_theme: crate::model::TerminalTheme::Light,
        notify_transfers: false,
        notify_disconnects: true,
        dashboard_layout: {
            let mut l = crate::model::normalize_layout(&[]);
            l.reverse();
            l[0].visible = false;
            l
        },
    };
    st.settings_update(new_settings.clone()).await.unwrap();
    assert!(
        st.settings_update(AppSettings {
            auto_lock_minutes: 7,
            ..new_settings.clone()
        })
        .await
        .is_err()
    );
    for bad in [
        AppSettings {
            monitor_interval_seconds: 1,
            ..new_settings.clone()
        },
        AppSettings {
            monitor_interval_seconds: 61,
            ..new_settings.clone()
        },
        AppSettings {
            command_history_retention_days: 0,
            ..new_settings.clone()
        },
    ] {
        assert!(st.settings_update(bad).await.is_err());
    }

    assert!(st.lock(LockReason::Manual).await);
    assert_eq!(
        st.vault_status().await.unwrap().state,
        VaultStateName::Locked
    );

    let e = st.unlock(s("wrong password here")).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::VaultWrongPassword);
    st.unlock(s(MARKER_PASSWORD)).await.unwrap();
    assert_eq!(
        st.settings_get().await.unwrap(),
        new_settings,
        "settings persist encrypted"
    );

    // Events recorded while locked were flushed at unlock.
    let actions: Vec<String> = st
        .activity_recent(50, false)
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.action)
        .collect();
    for a in [
        "vault_created",
        "vault_locked_manual",
        "vault_unlock_failed",
        "vault_unlocked",
    ] {
        assert!(
            actions.contains(&a.to_string()),
            "missing {a} in {actions:?}"
        );
    }

    // Change password: old stops working, data survives.
    let e = st
        .change_password(s("not the password"), s(OTHER_PASSWORD), s(OTHER_PASSWORD))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::VaultWrongPassword);
    st.change_password(s(MARKER_PASSWORD), s(OTHER_PASSWORD), s(OTHER_PASSWORD))
        .await
        .unwrap();
    st.lock(LockReason::Manual).await;
    assert_eq!(
        st.unlock(s(MARKER_PASSWORD)).await.unwrap_err().code,
        ErrorCode::VaultWrongPassword
    );
    st.unlock(s(OTHER_PASSWORD)).await.unwrap();
    assert_eq!(st.settings_get().await.unwrap(), new_settings);

    // Reset needs the exact phrase and removes everything.
    assert_eq!(
        st.reset("reset").await.unwrap_err().code,
        ErrorCode::ResetConfirmationInvalid
    );
    st.reset("RESET").await.unwrap();
    assert_eq!(
        st.vault_status().await.unwrap().state,
        VaultStateName::Uninitialized
    );
    let data = AppPaths::under(dir.path()).data_dir;
    let left: Vec<_> = walk(&data)
        .into_iter()
        .filter(|p| !p.ends_with("prefs.json"))
        .collect();
    assert!(left.is_empty(), "files left after reset: {left:?}");
}

#[tokio::test]
async fn protected_operations_fail_while_locked() {
    let dir = tempfile::tempdir().unwrap();
    let st = new_state(dir.path());
    st.initialize(s(MARKER_PASSWORD), s(MARKER_PASSWORD))
        .await
        .unwrap();
    st.lock(LockReason::Manual).await;
    let codes = vec![
        st.change_password(s(MARKER_PASSWORD), s(OTHER_PASSWORD), s(OTHER_PASSWORD))
            .await
            .unwrap_err()
            .code,
        st.settings_get().await.unwrap_err().code,
        st.settings_update(AppSettings::default())
            .await
            .unwrap_err()
            .code,
        st.activity_recent(10, false).await.unwrap_err().code,
        st.dashboard_summary().await.unwrap_err().code,
    ];
    // The IPC test covers every protected command; this one checks the
    // service layer directly for a representative subset.
    let more = vec![
        st.connections_list().await.unwrap_err().code,
        st.groups_list().await.unwrap_err().code,
        st.sessions_list().await.unwrap_err().code,
        st.known_hosts_list().await.unwrap_err().code,
    ];
    let codes: Vec<_> = codes.into_iter().chain(more).collect();
    assert!(
        codes.iter().all(|c| *c == ErrorCode::VaultLocked),
        "{codes:?}"
    );
}

/// Same check through the real IPC layer: every protected command,
/// invoked like the frontend does (real capabilities and ACL), answers
/// VAULT_LOCKED.
#[test]
fn protected_commands_via_ipc_fail_while_locked() {
    use tauri::ipc::{CallbackFn, InvokeBody};
    use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder};
    use tauri::webview::InvokeRequest;

    let dir = tempfile::tempdir().unwrap();
    let st = new_state(dir.path());
    let app = crate::configure(mock_builder(), st)
        .build(tauri::generate_context!())
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();

    let id = "0190f2b8-6c1e-7a5b-9f0e-1a2b3c4d5e6f";
    let conn_input = serde_json::json!({
        "name": "n", "host": "h", "port": 22, "username": "u", "groupId": null, "authMethods": ["agent"],
        "keyPath": null, "jumpConnectionId": null
    });
    let args = |cmd: &str| match cmd {
        "vault_change_password" => {
            serde_json::json!({ "current": "a", "newPassword": "b", "confirmation": "b" })
        }
        "settings_update" => serde_json::json!({ "settings": AppSettings::default() }),
        "activity_recent" => serde_json::json!({ "limit": 5, "onlyErrors": false }),
        "connection_get" | "group_delete" | "session_close" => serde_json::json!({ "id": id }),
        "connection_save" => serde_json::json!({ "id": null, "input": conn_input }),
        "connection_delete" => serde_json::json!({ "id": id, "confirmName": null }),
        "connection_duplicate" => serde_json::json!({ "id": id, "newName": "x" }),
        "connection_set_favorite" => serde_json::json!({ "id": id, "favorite": true }),
        "connection_set_group" => serde_json::json!({ "id": id, "groupId": null }),
        "connection_history" => serde_json::json!({ "id": id, "limit": 5 }),
        "connection_test" => serde_json::json!({ "id": id, "attemptId": "t" }),
        "group_save" => serde_json::json!({ "id": null, "input": { "name": "g", "color": "red" } }),
        "ssh_config_import" => serde_json::json!({ "aliases": ["a"], "groupId": null }),
        "known_host_remove" => serde_json::json!({ "line": 1, "fingerprint": "SHA256:x" }),
        "session_open" => serde_json::json!({ "connectionId": id }),
        "prompt_answer_host_key" => {
            serde_json::json!({ "id": id, "decision": { "decision": "reject" } })
        }
        "prompt_answer_credential" => serde_json::json!({ "id": id, "values": null }),
        "terminal_open" => {
            serde_json::json!({ "sessionId": id, "cols": 80, "rows": 24, "adoptSession": false })
        }
        "terminal_attach" => serde_json::json!({ "id": id, "output": "__CHANNEL__:7" }),
        "terminal_input" => serde_json::json!({ "id": id, "data": "ls\n", "binary": false }),
        "terminal_resize" => serde_json::json!({ "id": id, "cols": 80, "rows": 24 }),
        "terminal_ack" => serde_json::json!({ "id": id, "generation": 1, "bytes": 10 }),
        "terminal_close" => serde_json::json!({ "id": id }),
        "terminal_rename" => serde_json::json!({ "id": id, "title": "x" }),
        "clipboard_write_text" => serde_json::json!({ "text": "x" }),
        "open_external_url" => serde_json::json!({ "url": "https://example.org" }),
        "local_list" => serde_json::json!({ "path": "/tmp" }),
        "local_mkdir" => serde_json::json!({ "parent": "/tmp", "name": "x" }),
        "local_rename" => serde_json::json!({ "path": "/tmp/x", "newName": "y" }),
        "local_delete" => serde_json::json!({ "paths": ["/tmp/x"], "permanently": false }),
        "remote_open" => serde_json::json!({ "sessionId": id, "adoptSession": false }),
        "remote_close" => serde_json::json!({ "sessionId": id }),
        "remote_list" => serde_json::json!({ "sessionId": id, "path": "/" }),
        "remote_mkdir" => serde_json::json!({ "sessionId": id, "parent": "/", "name": "x" }),
        "remote_rename" => serde_json::json!({ "sessionId": id, "path": "/x", "newName": "y" }),
        "remote_delete" => {
            serde_json::json!({ "sessionId": id, "paths": ["/x"], "confirmName": null })
        }
        "transfer_start" => {
            serde_json::json!({ "sessionId": id, "direction": "upload", "sources": ["/tmp/x"], "destination": "/" })
        }
        "transfer_resolve_conflict" => {
            serde_json::json!({ "transferId": id, "conflictId": id, "decision": "skip", "applyToAll": false })
        }
        "transfer_cancel" | "transfer_retry" | "transfer_results" => {
            serde_json::json!({ "id": id })
        }
        "transfer_dismiss" => serde_json::json!({ "id": null }),
        "monitor_start" => {
            serde_json::json!({ "sessionId": id, "adoptSession": false, "events": "__CHANNEL__:8" })
        }
        "monitor_stop" => serde_json::json!({ "sessionId": id }),
        "activity_query" => serde_json::json!({ "query": {} }),
        "activity_get" => serde_json::json!({ "id": id }),
        "activity_clear" => serde_json::json!({ "scope": { "kind": "all" } }),
        "activity_export" => {
            serde_json::json!({ "format": "csv", "query": {}, "includeCommands": false })
        }
        "command_history" => serde_json::json!({ "server": null, "text": "" }),
        "knock_test" => serde_json::json!({ "testId": id, "input": {
            "host": "127.0.0.1", "port": 22,
            "knocking": { "enabled": true, "steps": [{ "port": 7000, "protocol": "tcp" }],
                "delayMs": 0, "timeoutMs": 500, "retries": 0, "retryIntervalMs": 0 } } }),
        "knock_test_cancel" => serde_json::json!({ "testId": id }),
        "bulk_command_check" => serde_json::json!({ "command": "uptime" }),
        "bulk_command_start" => serde_json::json!({ "input": {
            "connectionIds": [id], "command": "uptime", "concurrency": 2, "timeoutSecs": 60 } }),
        "bulk_cancel" | "bulk_run_dismiss" | "bulk_retry_transfers" => {
            serde_json::json!({ "id": id })
        }
        "bulk_upload_start" => serde_json::json!({ "input": {
            "connectionIds": [id], "sources": ["/tmp/x"], "destination": "/tmp",
            "protocol": "sftp", "conflictPolicy": "skip" } }),
        "bulk_download_start" => serde_json::json!({ "input": {
            "connectionIds": [id], "sources": ["/tmp/x"], "localBase": "/tmp",
            "protocol": "scp", "conflictPolicy": "rename" } }),
        _ => serde_json::json!({}),
    };
    for cmd in PROTECTED_COMMANDS {
        let res = get_ipc_response(
            &webview,
            InvokeRequest {
                cmd: (*cmd).into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "tauri://localhost".parse().unwrap(),
                body: InvokeBody::Json(args(cmd)),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        );
        let err = res.expect_err(&format!("{cmd} must fail while locked"));
        assert_eq!(err["code"], "VAULT_LOCKED", "{cmd}: {err}");
    }
}

#[tokio::test]
async fn secrets_never_reach_disk_or_logs() {
    let logs = captured_logs();
    let dir = tempfile::tempdir().unwrap();
    let st = new_state(dir.path());
    st.initialize(s(MARKER_PASSWORD), s(MARKER_PASSWORD))
        .await
        .unwrap();
    st.lock(LockReason::Manual).await;
    let _ = st.unlock(s(OTHER_PASSWORD)).await;
    st.unlock(s(MARKER_PASSWORD)).await.unwrap();
    st.change_password(s(MARKER_PASSWORD), s(OTHER_PASSWORD), s(OTHER_PASSWORD))
        .await
        .unwrap();
    st.lock(LockReason::Manual).await;

    for marker in ["SSHM-MARKER-7f3a9c", "SSHM-MARKER-b81e44"] {
        let hits = files_contain(dir.path(), marker.as_bytes());
        assert!(hits.is_empty(), "marker {marker} found in {hits:?}");
        let log = logs.0.lock().unwrap();
        assert!(
            !log.windows(marker.len()).any(|w| w == marker.as_bytes()),
            "marker {marker} in logs"
        );
    }
    assert!(!logs.0.lock().unwrap().is_empty(), "logs were captured");
}

#[tokio::test]
async fn created_files_are_private() {
    let dir = tempfile::tempdir().unwrap();
    let st = new_state(dir.path());
    st.initialize(s(MARKER_PASSWORD), s(MARKER_PASSWORD))
        .await
        .unwrap();
    st.prefs_set(crate::model::Prefs::default()).unwrap();
    let paths = AppPaths::under(dir.path());
    for f in [
        paths.vault_file(),
        paths.prefs_file(),
        paths.database_file(),
    ] {
        assert!(
            sshm_core::fsutil::is_private_file(&f).unwrap(),
            "{} not private",
            f.display()
        );
    }
}

/// A page loaded from a non-local origin cannot call any command.
#[test]
fn remote_origin_is_rejected_by_acl() {
    use tauri::ipc::{CallbackFn, InvokeBody};
    use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder};
    use tauri::webview::InvokeRequest;

    let dir = tempfile::tempdir().unwrap();
    let app = crate::configure(mock_builder(), new_state(dir.path()))
        .build(tauri::generate_context!())
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    for cmd in ALL_COMMANDS {
        let res = get_ipc_response(
            &webview,
            InvokeRequest {
                cmd: (*cmd).into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "https://attacker.example".parse().unwrap(),
                body: InvokeBody::Json(serde_json::json!({})),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        );
        let err = res.expect_err(cmd);
        assert!(
            err.as_str().unwrap_or("").contains("not allowed"),
            "{cmd}: {err}"
        );
    }
}

#[tokio::test]
async fn locks_after_configured_inactivity() {
    let dir = tempfile::tempdir().unwrap();
    let st = new_state(dir.path());
    st.initialize(s(MARKER_PASSWORD), s(MARKER_PASSWORD))
        .await
        .unwrap();
    st.settings_update(AppSettings {
        auto_lock_minutes: 5,
        ..AppSettings::default()
    })
    .await
    .unwrap();

    st.backdate_activity(4 * 60_000);
    assert!(
        !st.lock_if_idle().await,
        "4 min idle < 5 min: stays unlocked"
    );
    st.touch();
    st.backdate_activity(5 * 60_000 + 1);
    assert!(st.lock_if_idle().await, "5 min idle: locks");
    assert_eq!(
        st.vault_status().await.unwrap().state,
        VaultStateName::Locked
    );
    assert_eq!(
        st.settings_get().await.unwrap_err().code,
        ErrorCode::VaultLocked
    );

    // Auto-lock disabled (0) never locks.
    st.unlock(s(MARKER_PASSWORD)).await.unwrap();
    st.settings_update(AppSettings {
        auto_lock_minutes: 0,
        ..AppSettings::default()
    })
    .await
    .unwrap();
    st.backdate_activity(24 * 3_600_000);
    assert!(!st.lock_if_idle().await);
    let actions: Vec<String> = st
        .activity_recent(20, false)
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.action)
        .collect();
    assert!(actions.contains(&"vault_locked_inactivity".to_string()));
}

#[test]
fn external_urls_are_restricted() {
    use crate::commands::validate_external_url as v;
    assert!(v("https://example.org/a?b=c").is_ok());
    assert!(v("http://example.org:8080/").is_ok());
    for bad in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "ssh://host",
        "https://user:pw@example.org/",
        "https://exa mple.org",
        "https://example.org/\u{7}",
        "/relative",
        "",
    ] {
        assert!(v(bad).is_err(), "{bad}");
    }
}
