//! Phase 5a acceptance tests at the application layer (files and queue).
//! Tests marked `ssh` need the OpenSSH test servers (`SSHM_TEST_SSH=1`).

use std::time::Duration;

use secrecy::SecretString;
use sshm_core::ErrorCode;
use sshm_transfer::model::{ConflictDecision, Direction, ItemStatus};

use crate::model::{LockReason, TRANSFER_EVENT, TransferState};
use crate::tests_phase3::{Events, PW, auto_answer, group, ssh_enabled, unlocked};
use crate::tests_phase4::{accept, connected_session};

async fn wait_transfer(events: &Events, id: &str, wanted: &[&str]) -> serde_json::Value {
    for _ in 0..1200 {
        let found = events
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(n, v)| n == TRANSFER_EVENT && v["id"] == id)
            .map(|(_, v)| v.clone());
        if let Some(v) = found
            && wanted.contains(&v["state"].as_str().unwrap_or(""))
        {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("transfer {id} never reached {wanted:?}");
}

#[tokio::test]
async fn local_panel_operations() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _) = unlocked(dir.path()).await;
    let root = dir.path().join("work");
    std::fs::create_dir(&root).unwrap();
    let root = root.to_str().unwrap().to_owned();
    let made = st
        .local_mkdir(root.clone(), "nueva carpeta".into())
        .await
        .unwrap();
    let renamed = st.local_rename(made, "renombrada".into()).await.unwrap();
    let l = st.local_list(root.clone()).await.unwrap();
    assert_eq!(l.entries.len(), 1);
    assert_eq!(l.entries[0].name, "renombrada");
    st.local_delete(vec![renamed], true).await.unwrap();
    assert!(
        st.local_list(root.clone())
            .await
            .unwrap()
            .entries
            .is_empty()
    );
    let e = st.local_delete(vec!["/".into()], true).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::FsProtectedPath);
    let e = st.local_list(format!("{root}/missing")).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::FsNotFound);
    st.lock(LockReason::Manual).await;
    assert_eq!(
        st.local_list(root).await.unwrap_err().code,
        ErrorCode::VaultLocked
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn ssh_browser_queue_conflicts_cancel_retry_and_lock() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let answers = auto_answer(st.clone(), events.clone(), accept());
    let sid = connected_session(&st, &events, 2201).await;

    // Remote panel.
    let opened = st.remote_open(&sid, false).await.unwrap();
    assert_eq!(opened.home, "/home/alice");
    let base = st.remote_mkdir(&sid, &opened.home, "p5 ñ").await.unwrap();

    // Upload a folder with 30 files.
    let local = dir.path().join("src dir");
    std::fs::create_dir(&local).unwrap();
    for i in 0..30 {
        std::fs::write(
            local.join(format!("f{i:02}.txt")),
            format!("{i}").repeat(1000),
        )
        .unwrap();
    }
    let t = st
        .transfer_start(
            &sid,
            Direction::Upload,
            vec![local.to_str().unwrap().into()],
            base.clone(),
        )
        .await
        .unwrap();
    let end = wait_transfer(&events, &t.id, &["completed", "partial", "failed"]).await;
    assert_eq!(end["state"], "completed", "{end}");
    assert_eq!(end["counts"]["done"], 30);
    assert!(end["label"].as_str().unwrap().contains("alice@2201"));
    assert_eq!(
        st.remote_list(&sid, &format!("{base}/src dir"))
            .await
            .unwrap()
            .entries
            .len(),
        30
    );

    // Again: one conflict question, answered «skip, apply to all» through IPC.
    let t2 = st
        .transfer_start(
            &sid,
            Direction::Upload,
            vec![local.to_str().unwrap().into()],
            base.clone(),
        )
        .await
        .unwrap();
    let waiting = wait_transfer(&events, &t2.id, &["waiting_conflict"]).await;
    assert_eq!(waiting["conflict"]["conflict"]["remaining"], 29);
    let cid = waiting["conflict"]["id"].as_str().unwrap();
    let e = st
        .transfer_resolve_conflict(&t2.id, "wrong", ConflictDecision::Skip, true)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::ConflictNotFound);
    // The question survives a lock (the UI rebuilds it from the state).
    st.lock(LockReason::Manual).await;
    st.unlock(SecretString::from(PW.to_owned())).await.unwrap();
    // Locking closed the remote panel; the transfer kept its own channel.
    assert_eq!(
        st.remote_list(&sid, &base).await.unwrap_err().code,
        ErrorCode::SessionNotFound
    );
    st.remote_open(&sid, false).await.unwrap();
    let listed = st.transfers_list().await.unwrap();
    assert_eq!(
        listed.iter().find(|x| x.id == t2.id).unwrap().state,
        TransferState::WaitingConflict
    );
    st.transfer_resolve_conflict(&t2.id, cid, ConflictDecision::Skip, true)
        .await
        .unwrap();
    let end = wait_transfer(&events, &t2.id, &["completed"]).await;
    assert_eq!(end["counts"]["skipped"], 30);

    // Download with a failure (unreadable file), then retry just that one.
    let ssh_dir = format!("{base}/src dir");
    st.remote_rename(&sid, &format!("{ssh_dir}/f00.txt"), "locked.txt")
        .await
        .unwrap();
    let back = dir.path().join("back");
    std::fs::create_dir(&back).unwrap();
    std::fs::create_dir(back.join("src dir")).unwrap();
    std::fs::write(back.join("src dir/locked.txt"), "x").unwrap();
    std::fs::set_permissions(
        back.join("src dir"),
        std::os::unix::fs::PermissionsExt::from_mode(0o500),
    )
    .unwrap();
    let t3 = st
        .transfer_start(
            &sid,
            Direction::Download,
            vec![ssh_dir.clone()],
            back.to_str().unwrap().into(),
        )
        .await
        .unwrap();
    let waiting = wait_transfer(
        &events,
        &t3.id,
        &["waiting_conflict", "partial", "failed", "completed"],
    )
    .await;
    if waiting["state"] == "waiting_conflict" {
        let cid = waiting["conflict"]["id"].as_str().unwrap();
        st.transfer_resolve_conflict(&t3.id, cid, ConflictDecision::Overwrite, true)
            .await
            .unwrap();
    }
    let end = wait_transfer(&events, &t3.id, &["partial", "failed", "completed"]).await;
    // Running as root the folder stays writable; as a normal user every file fails.
    let failed = end["counts"]["failed"].as_u64().unwrap();
    let results = st.transfer_results(&t3.id).await.unwrap();
    assert_eq!(
        results
            .iter()
            .filter(|r| r.status == ItemStatus::Failed)
            .count() as u64,
        failed
    );
    std::fs::set_permissions(
        back.join("src dir"),
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .unwrap();
    if failed > 0 {
        let retry = st.transfer_retry(&t3.id).await.unwrap();
        assert_eq!(retry.retry_of.as_deref(), Some(t3.id.as_str()));
        let waiting = wait_transfer(&events, &retry.id, &["waiting_conflict", "completed"]).await;
        if waiting["state"] == "waiting_conflict" {
            let cid = waiting["conflict"]["id"].as_str().unwrap();
            st.transfer_resolve_conflict(&retry.id, cid, ConflictDecision::Overwrite, true)
                .await
                .unwrap();
        }
        let end = wait_transfer(&events, &retry.id, &["completed"]).await;
        assert_eq!(end["counts"]["done"].as_u64().unwrap(), failed);
    }

    // Cancel a queued/running transfer.
    let big = dir.path().join("big.bin");
    std::fs::write(&big, vec![1u8; 200 * 1024 * 1024]).unwrap();
    let t4 = st
        .transfer_start(
            &sid,
            Direction::Upload,
            vec![big.to_str().unwrap().into()],
            base.clone(),
        )
        .await
        .unwrap();
    wait_transfer(&events, &t4.id, &["running"]).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    st.transfer_cancel(&t4.id).await.unwrap();
    let end = wait_transfer(&events, &t4.id, &["cancelled"]).await;
    assert_eq!(end["state"], "cancelled");
    assert!(
        st.remote_list(&sid, &base)
            .await
            .unwrap()
            .entries
            .iter()
            .all(|e| e.name != "big.bin" && !e.name.contains("sshm-"))
    );

    // Deleting on a sensitive server needs its name.
    let g = st.group_save(None, group("Prod", true)).await.unwrap();
    let conn_id = st
        .sessions
        .list()
        .into_iter()
        .find(|s| s.id == sid)
        .unwrap()
        .connection_id;
    st.connection_set_group(&conn_id, Some(g.id)).await.unwrap();
    let e = st
        .remote_delete(&sid, vec![base.clone()], None)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::ConfirmationRequired);
    st.remote_delete(&sid, vec![base.clone()], Some("alice@2201".into()))
        .await
        .unwrap();
    assert!(
        st.remote_list(&sid, &opened.home)
            .await
            .unwrap()
            .entries
            .iter()
            .all(|e| e.name != "p5 ñ")
    );

    st.transfer_dismiss(None).await.unwrap();
    assert!(st.transfers_list().await.unwrap().is_empty());
    st.remote_close(&sid).await.unwrap();
    assert_eq!(
        st.sessions.connected_count(),
        1,
        "the session was not opened for the panel"
    );
    answers.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn ssh_sessions_opened_for_panels_close_with_the_last_user() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let answers = auto_answer(st.clone(), events.clone(), accept());
    let sid = connected_session(&st, &events, 2202).await;
    st.remote_open(&sid, true).await.unwrap();
    let term = st.terminal_open(&sid, 80, 24, true).await.unwrap();
    st.remote_close(&sid).await.unwrap();
    assert_eq!(
        st.sessions.connected_count(),
        1,
        "the terminal still uses it"
    );
    st.terminal_close(&term.id).await.unwrap();
    assert_eq!(st.sessions.connected_count(), 0);

    // A server without SFTP: SCP-only mode (Phase 5b), no listing.
    let sid = connected_session(&st, &events, 2203).await;
    let opened = st.remote_open(&sid, true).await.unwrap();
    assert_eq!(opened.protocol, sshm_core::model::TransferProtocol::Scp);
    assert_eq!(opened.home, "/home/alice");
    let e = st.remote_list(&sid, "/home/alice").await.unwrap_err();
    assert_eq!(e.code, ErrorCode::SftpUnavailable);
    answers.abort();
}
