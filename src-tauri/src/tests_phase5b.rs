//! Phase 5b acceptance tests at the application layer: SCP through the
//! queue, persistence («interrupted»), automatic retries, parallelism.
//! `ssh` tests need the OpenSSH test servers (`SSHM_TEST_SSH=1`); the
//! network-cut tests also need Docker (`SSHM_TEST_DOCKER=1`).

use std::sync::Arc;
use std::time::Duration;

use secrecy::SecretString;
use sshm_storage::repo;
use sshm_transfer::model::{Direction, ItemStatus};

use crate::model::{AppSettings, LockReason, TRANSFER_EVENT, TransferState};
use crate::state::{AppState, PendingWrite};
use crate::tests_phase3::{Events, PW, auto_answer, input, ssh_enabled, unlocked, wait_state};
use crate::tests_phase4::{accept, connected_session};

fn docker_enabled() -> bool {
    ssh_enabled() && std::env::var("SSHM_TEST_DOCKER").as_deref() == Ok("1")
}

fn docker(args: &[&str]) -> String {
    let out = std::process::Command::new("docker")
        .args(args)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

async fn wait_transfer(events: &Events, id: &str, wanted: &[&str], secs: u64) -> serde_json::Value {
    for _ in 0..secs * 20 {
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

fn states_seen(events: &Events, id: &str) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for (n, e) in events.lock().unwrap().iter() {
        if n == TRANSFER_EVENT && e["id"] == id {
            let s = e["state"].as_str().unwrap().to_owned();
            if v.last() != Some(&s) {
                v.push(s);
            }
        }
    }
    v
}

fn big_file(dir: &std::path::Path, name: &str, mib: usize) -> String {
    let p = dir.join(name);
    std::fs::write(&p, vec![9u8; mib * 1024 * 1024]).unwrap();
    p.to_str().unwrap().to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn ssh_scp_through_the_queue_on_a_server_without_sftp() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let answers = auto_answer(st.clone(), events.clone(), accept());
    let sid = connected_session(&st, &events, 2203).await;
    let name = format!("scp tree ñ {}", sshm_core::time::now_ms());
    let src = dir.path().join(&name);
    std::fs::create_dir_all(src.join("sub")).unwrap();
    for i in 0..5 {
        std::fs::write(src.join(format!("f{i}.txt")), format!("{i}")).unwrap();
    }
    std::fs::write(src.join("sub/deep.txt"), "deep").unwrap();
    let t = st
        .transfer_start(
            &sid,
            Direction::Upload,
            vec![src.to_str().unwrap().into()],
            "/home/alice".into(),
        )
        .await
        .unwrap();
    let end = wait_transfer(&events, &t.id, &["completed", "partial", "failed"], 60).await;
    assert_eq!(end["state"], "completed", "{end}");
    assert_eq!(end["protocol"], "scp", "falls back to SCP");
    assert_eq!(end["counts"]["done"], 6);
    // Back down, into another folder.
    let back = dir.path().join("back");
    std::fs::create_dir(&back).unwrap();
    let t = st
        .transfer_start(
            &sid,
            Direction::Download,
            vec![format!("/home/alice/{name}")],
            back.to_str().unwrap().into(),
        )
        .await
        .unwrap();
    let end = wait_transfer(&events, &t.id, &["completed", "partial", "failed"], 60).await;
    assert_eq!(end["state"], "completed", "{end}");
    assert_eq!(
        std::fs::read_to_string(back.join(&name).join("sub/deep.txt")).unwrap(),
        "deep"
    );
    answers.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn ssh_saved_transfers_come_back_interrupted_and_resume() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let answers = auto_answer(st.clone(), events.clone(), accept());
    let sid = connected_session(&st, &events, 2202).await;
    let base = st.remote_open(&sid, false).await.unwrap().home;
    let dest = st.remote_mkdir(&sid, &base, "resume-test").await.unwrap();
    let src = dir.path().join("batch");
    std::fs::create_dir(&src).unwrap();
    for i in 0..6 {
        std::fs::write(src.join(format!("part{i}.bin")), vec![i as u8; 1000]).unwrap();
    }
    // A first run that copies everything (stands for the part done before
    // the application was closed)…
    let t = st
        .transfer_start(
            &sid,
            Direction::Upload,
            vec![src.to_str().unwrap().into()],
            dest.clone(),
        )
        .await
        .unwrap();
    wait_transfer(&events, &t.id, &["completed"], 60).await;
    let conn_id = t.connection_id.clone();
    // …then the saved state of a transfer that was running when the app
    // closed, with 4 of its 6 files done.
    st.remote_delete(
        &sid,
        vec![
            format!("{dest}/batch/part4.bin"),
            format!("{dest}/batch/part5.bin"),
        ],
        None,
    )
    .await
    .unwrap();
    let mut running = st
        .transfers_list()
        .await
        .unwrap()
        .into_iter()
        .find(|x| x.id == t.id)
        .unwrap();
    running.id = "saved-running".into();
    running.state = TransferState::Running;
    running.finished_at = None;
    running.created_at += 1;
    let row =
        super::services::transfers::tests_support::row(&running, &[src.to_str().unwrap().into()]);
    st.write_or_buffer(PendingWrite::Transfer(row)).await;
    let done: Vec<repo::transfers::ItemRow> = (0..4)
        .map(|i| repo::transfers::ItemRow {
            relative: format!("batch/part{i}.bin"),
            kind: "file".into(),
            status: "done".into(),
            reason: None,
            bytes: 1000,
        })
        .collect();
    st.write_or_buffer(PendingWrite::TransferItems("saved-running".into(), done))
        .await;

    // «Restart»: a new process with the same data, unlocked.
    let paths = crate::state::tests_support::paths_of(&st);
    let st2 = Arc::new(
        AppState::new(
            paths,
            crate::state::KdfPolicy::Fixed(sshm_vault::KdfParams::insecure_for_tests()),
        )
        .unwrap()
        .with_ssh_env(
            sshm_ssh::known_hosts::KnownHosts::with_files(
                None,
                None,
                dir.path().join("app_known_hosts"),
            ),
            None,
        ),
    );
    let events2: Events = Arc::new(std::sync::Mutex::new(vec![]));
    let ev = events2.clone();
    st2.set_sink(Arc::new(move |name, payload| {
        ev.lock().unwrap().push((name.to_owned(), payload))
    }));
    st2.unlock(SecretString::from(PW.to_owned())).await.unwrap();
    let answers2 = auto_answer(st2.clone(), events2.clone(), accept());
    let list = st2.transfers_list().await.unwrap();
    let saved = list
        .iter()
        .find(|x| x.id == "saved-running")
        .expect("still listed");
    assert_eq!(saved.state, TransferState::Interrupted);
    assert!(
        list.iter()
            .any(|x| x.id == t.id && x.state == TransferState::Completed),
        "finished ones too"
    );

    // Retry: opens its own session and copies only the 2 missing files.
    let retry = st2.transfer_retry("saved-running").await.unwrap();
    let end = wait_transfer(&events2, &retry.id, &["completed", "partial", "failed"], 60).await;
    assert_eq!(end["state"], "completed", "{end}");
    assert_eq!(end["counts"]["done"], 2, "{end}");
    assert_eq!(end["retryOf"], "saved-running");
    let sid2 = st2
        .sessions
        .list()
        .into_iter()
        .find(|s| s.connection_id == conn_id);
    assert!(
        sid2.is_none(),
        "the session opened for the retry closed with it"
    );
    answers.abort();
    answers2.abort();
    st.remote_delete(&sid, vec![dest], None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn ssh_parallel_limit_and_progress_over_two_servers() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let answers = auto_answer(st.clone(), events.clone(), accept());
    let a = connected_session(&st, &events, 2201).await;
    let b = connected_session(&st, &events, 2202).await;
    let tag = sshm_core::time::now_ms();
    let files: Vec<String> = (0..3)
        .map(|i| big_file(dir.path(), &format!("big-{tag}-{i}.bin"), 800))
        .collect();

    // Limit 1: strictly one after another.
    st.settings_update(AppSettings {
        transfers_max_parallel: 1,
        ..AppSettings::default()
    })
    .await
    .unwrap();
    let mut ids = vec![];
    for (f, s) in files.iter().zip([&a, &a, &b]) {
        ids.push(
            st.transfer_start(s, Direction::Upload, vec![f.clone()], "/tmp".into())
                .await
                .unwrap()
                .id,
        );
    }
    let mut max_running = 0;
    for _ in 0..1200 {
        let list = st.transfers_list().await.unwrap();
        let running = list
            .iter()
            .filter(|x| ids.contains(&x.id) && x.state == TransferState::Running)
            .count();
        max_running = max_running.max(running);
        if list
            .iter()
            .filter(|x| ids.contains(&x.id))
            .all(|x| x.state.is_finished())
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(max_running, 1);

    // Limit 3: the three run together, with speed and a shrinking ETA
    // (to another folder: no conflicts).
    st.settings_update(AppSettings::default()).await.unwrap();
    let mut ids = vec![];
    for (f, s) in files.iter().zip([&a, &a, &b]) {
        ids.push(
            st.transfer_start(s, Direction::Upload, vec![f.clone()], "/var/tmp".into())
                .await
                .unwrap()
                .id,
        );
    }
    let mut together = false;
    let mut etas: Vec<Vec<u64>> = vec![vec![]; 3];
    for _ in 0..6000 {
        let list = st.transfers_list().await.unwrap();
        let mine: Vec<_> = ids
            .iter()
            .map(|id| list.iter().find(|x| &x.id == id).unwrap().clone())
            .collect();
        if mine.iter().all(|x| x.state == TransferState::Running) {
            together = true;
        }
        for (i, x) in mine.iter().enumerate() {
            if x.state == TransferState::Running && x.total_bytes > 0 {
                assert!(x.done_bytes <= x.total_bytes);
                assert_eq!(x.total_bytes, 800 * 1024 * 1024);
                if let (Some(e), Some(_)) = (x.eta_ms, x.speed) {
                    etas[i].push(e);
                }
            }
        }
        if mine.iter().all(|x| x.state.is_finished()) {
            // Diagnostics for CI: the full state (error, counts) of each one.
            assert!(
                mine.iter().all(|x| x.state == TransferState::Completed),
                "not all completed: {mine:#?}"
            );
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(together, "3 transfers ran at the same time over 2 servers");
    for e in &etas {
        if e.len() >= 3 {
            assert!(
                e.last().unwrap() < e.first().unwrap(),
                "ETA decreases: {e:?}"
            );
        }
    }
    let _ = st.transfer_dismiss(None).await;
    for (s, dir) in [
        (&a, "/tmp"),
        (&a, "/var/tmp"),
        (&b, "/tmp"),
        (&b, "/var/tmp"),
    ] {
        st.remote_open(s, false).await.unwrap();
        let names: Vec<String> = (0..3).map(|i| format!("{dir}/big-{tag}-{i}.bin")).collect();
        for n in names {
            let _ = st.remote_delete(s, vec![n], None).await;
        }
    }
    answers.abort();
}

/// The connection is cut in the middle: retried automatically.
#[tokio::test(flavor = "multi_thread")]
async fn docker_network_cut_is_retried_automatically() {
    if !docker_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let answers = auto_answer(st.clone(), events.clone(), accept());
    let sid = connected_session(&st, &events, 2201).await;
    docker(&[
        "exec",
        "sshm-test-debian13-1",
        "sh",
        "-c",
        "rm -f /tmp/cut.bin /tmp/.cut.bin.sshm-*",
    ]);
    let f = big_file(dir.path(), "cut.bin", 600);
    let t = st
        .transfer_start(&sid, Direction::Upload, vec![f], "/tmp".into())
        .await
        .unwrap();
    wait_transfer(&events, &t.id, &["running"], 30).await;
    for _ in 0..400 {
        let l = st.transfers_list().await.unwrap();
        if l.iter().find(|x| x.id == t.id).unwrap().done_bytes > 50 * 1024 * 1024 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    // Kill the server side of this connection (the daemon keeps running).
    docker(&[
        "exec",
        "sshm-test-debian13-1",
        "pkill",
        "-KILL",
        "-f",
        "sshd.*alice",
    ]);
    let end = wait_transfer(&events, &t.id, &["completed", "partial", "failed"], 180).await;
    assert_eq!(end["state"], "completed", "{end}");
    assert!(states_seen(&events, &t.id).contains(&"retrying".to_owned()));
    assert!(end["attempt"].as_u64().unwrap() >= 2);
    let size = docker(&[
        "exec",
        "sshm-test-debian13-1",
        "stat",
        "-c",
        "%s",
        "/tmp/cut.bin",
    ]);
    assert_eq!(size.trim(), (600 * 1024 * 1024).to_string());
    let tmp = docker(&[
        "exec",
        "sshm-test-debian13-1",
        "sh",
        "-c",
        "ls -a /tmp | grep -c 'cut.bin.sshm-' || true",
    ]);
    assert_eq!(
        tmp.trim(),
        "0",
        "the temporary of the lost attempt was removed"
    );
    answers.abort();
}

/// The server stays unreachable: 3 retries, then «failed» with details.
#[tokio::test(flavor = "multi_thread")]
async fn docker_unreachable_server_fails_after_three_retries() {
    if !docker_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let answers = auto_answer(st.clone(), events.clone(), accept());
    // The bastion server, so the other tests are not disturbed.
    let mut i = input("alice@2205", "127.0.0.1", 2205, "alice");
    i.options.connect_timeout_secs = 3;
    i.options.keepalive_secs = 5;
    let c = st.connection_save(None, i).await.unwrap();
    let s = st.session_open(&c.id, false).await.unwrap();
    wait_state(&events, &s.id, &[crate::model::SessionState::Connected]).await;
    let src = dir.path().join("several");
    std::fs::create_dir(&src).unwrap();
    for i in 0..4 {
        big_file(&src, &format!("f{i}.bin"), 150);
    }
    let t = st
        .transfer_start(
            &s.id,
            Direction::Upload,
            vec![src.to_str().unwrap().into()],
            "/tmp".into(),
        )
        .await
        .unwrap();
    for _ in 0..400 {
        let l = st.transfers_list().await.unwrap();
        if l.iter().find(|x| x.id == t.id).unwrap().done_bytes > 20 * 1024 * 1024 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    docker(&["pause", "sshm-test-bastion-1"]);
    let end = wait_transfer(&events, &t.id, &["completed", "partial", "failed"], 240).await;
    docker(&["unpause", "sshm-test-bastion-1"]);
    assert!(
        matches!(end["state"].as_str(), Some("failed") | Some("partial")),
        "{end}"
    );
    assert_eq!(end["attempt"], 4, "first try + 3 retries");
    let results = st.transfer_results(&t.id).await.unwrap();
    assert!(
        results.iter().any(|r| r.status == ItemStatus::Failed),
        "per-file detail"
    );
    assert!(
        results
            .iter()
            .all(|r| r.status != ItemStatus::Failed || r.reason.is_some())
    );
    st.lock(LockReason::Manual).await;
    answers.abort();
}
