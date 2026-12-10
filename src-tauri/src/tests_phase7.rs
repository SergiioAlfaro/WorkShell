//! Phase 7: local data management and connection export.

use crate::tests_phase3::unlocked;

#[tokio::test]
async fn backup_is_encrypted_complete_and_opens_with_the_same_key() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _events) = unlocked(dir.path()).await;
    st.record(sshm_core::activity::ActivityEvent::new(
        sshm_core::activity::ActivityCategory::Application,
        "marker_event_for_backup",
        sshm_core::activity::Severity::Info,
        sshm_core::activity::Outcome::Success,
    ))
    .await;
    let info = st.data_info().await.unwrap();
    assert!(info.database_bytes > 0);
    assert!(info.data_dir.ends_with("data"));

    let out = tempfile::tempdir().unwrap();
    let r = st.data_backup_to(out.path().to_path_buf()).await.unwrap();
    let folder = std::path::Path::new(&r.path);
    for f in ["workshell.db", "vault.json", "README.txt"] {
        assert!(folder.join(f).exists(), "{f}");
    }
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        std::fs::metadata(folder).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        std::fs::metadata(folder.join("workshell.db"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    let raw = std::fs::read(folder.join("workshell.db")).unwrap();
    assert!(!raw.starts_with(b"SQLite format 3"), "never in clear");
    assert!(!String::from_utf8_lossy(&raw).contains("marker_event_for_backup"));
    // The same key opens it, and the data is there.
    let h = st.require_unlocked().await.unwrap();
    let key = *h.keys.database_key().expose();
    let mut db = sshm_storage::Database::open(&folder.join("workshell.db"), &key).unwrap();
    let n: i64 = db
        .conn()
        .query_row(
            "SELECT count(*) FROM activity_events WHERE action = 'marker_event_for_backup'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
    // A wrong key does not.
    assert!(sshm_storage::Database::open(&folder.join("workshell.db"), &[7u8; 32]).is_err());
    assert!(st.data_backup_to("relative".into()).await.is_err());
}

#[tokio::test]
async fn connection_export_has_no_secrets() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _events) = unlocked(dir.path()).await;
    let input: sshm_core::model::ConnectionInput = serde_json::from_value(serde_json::json!({
        "name": "web", "host": "10.0.0.1", "port": 22, "username": "alice", "description": "",
        "groupId": null, "authMethods": ["password"], "keyPath": null,
        "password": { "action": "set", "value": "SSHM-SECRET-PASSWORD" },
        "passphrase": { "action": "set", "value": "SSHM-SECRET-PASSPHRASE" },
        "jumpConnectionId": null, "transferProtocol": "sftp",
        "options": { "connectTimeoutSecs": 15, "keepaliveSecs": 30, "compression": false, "legacyAlgorithms": false },
        "isFavorite": true
    }))
    .unwrap();
    st.connection_save(None, input).await.unwrap();
    let out = tempfile::tempdir().unwrap();
    let p = out.path().join("c.json");
    let r = st.connections_export_to(p.clone()).await.unwrap();
    assert_eq!(r.connections, 1);
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(!text.contains("SSHM-SECRET"));
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["connections"][0]["host"], "10.0.0.1");
    assert_eq!(v["connections"][0]["hasPassword"], true);
}
