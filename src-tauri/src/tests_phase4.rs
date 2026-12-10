//! Phase 4 acceptance tests at the application layer (terminal service).
//! Tests marked `ssh` need the OpenSSH test servers (`SSHM_TEST_SSH=1`).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use secrecy::SecretString;
use sshm_core::ErrorCode;
use sshm_ssh::client::HostKeyDecision;

use crate::model::{LockReason, SessionState, TERMINAL_EVENT};
use crate::services::terminals::{OutputSink, RING_CAPACITY, WINDOW};
use crate::state::AppState;
use crate::tests_phase3::{Events, PW, auto_answer, input, ssh_enabled, unlocked, wait_state};

/// Collects output like the WebView would; `ack_all` plays xterm.js.
#[derive(Default)]
struct Recorder {
    data: Mutex<Vec<u8>>,
    acked: Mutex<usize>,
    largest: Mutex<usize>,
}

impl OutputSink for Recorder {
    fn send(&self, data: Vec<u8>) -> bool {
        let mut l = self.largest.lock().unwrap();
        *l = (*l).max(data.len());
        self.data.lock().unwrap().extend_from_slice(&data);
        true
    }
}

impl Recorder {
    fn len(&self) -> usize {
        self.data.lock().unwrap().len()
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.data.lock().unwrap()).into_owned()
    }
    fn unacked(&self) -> usize {
        self.len() - *self.acked.lock().unwrap()
    }
    async fn ack_all(&self, st: &AppState, id: &str, generation: u32) {
        let n = self.unacked();
        if n > 0 {
            *self.acked.lock().unwrap() += n;
            st.terminal_ack(id, generation, n as u64).await.unwrap();
        }
    }
    /// Acknowledges continuously until `needle` shows up.
    async fn wait_for(&self, st: &AppState, id: &str, generation: u32, needle: &str) {
        for _ in 0..600 {
            if self.text().contains(needle) {
                return;
            }
            self.ack_all(st, id, generation).await;
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let t = self.text();
        panic!(
            "{needle:?} never arrived; tail: {:?}",
            &t[t.len().saturating_sub(300)..]
        );
    }
}

async fn wait_terminal(events: &Events, id: &str, state: &str) -> serde_json::Value {
    for _ in 0..300 {
        let found = events
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(n, v)| n == TERMINAL_EVENT && v["id"] == id && v["state"] == state)
            .map(|(_, v)| v.clone());
        if let Some(v) = found {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("terminal {id} never reached {state}");
}

pub(crate) async fn connected_session(st: &Arc<AppState>, events: &Events, port: u16) -> String {
    let c = st
        .connection_save(
            None,
            input(&format!("alice@{port}"), "127.0.0.1", port, "alice"),
        )
        .await
        .unwrap();
    let s = st.session_open(&c.id, false).await.unwrap();
    let info = wait_state(
        events,
        &s.id,
        &[SessionState::Connected, SessionState::Failed],
    )
    .await;
    assert_eq!(info.state, SessionState::Connected);
    s.id
}

pub(crate) fn accept() -> HostKeyDecision {
    HostKeyDecision::AcceptAndSave {
        also_user_file: false,
    }
}

#[tokio::test]
async fn terminal_commands_validate_ids_and_sizes() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _) = unlocked(dir.path()).await;
    let e = st.terminal_input("nope", b"x".to_vec()).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::TerminalNotFound);
    let e = st.terminal_close("nope").await.unwrap_err();
    assert_eq!(e.code, ErrorCode::TerminalNotFound);
    let e = st
        .terminal_input("nope", vec![b'x'; 300_000])
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidInput, "oversized paste refused");
    let e = st.terminal_open("nope", 80, 24, false).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::SessionNotFound);
    assert!(st.terminals_list().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn ssh_terminal_stream_flow_control_lock_replay_and_exit() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let answers = auto_answer(st.clone(), events.clone(), accept());
    let sid = connected_session(&st, &events, 2201).await;

    let t = st.terminal_open(&sid, 80, 24, false).await.unwrap();
    assert!(t.label.contains("alice@2201"), "{}", t.label);
    let r1 = Arc::new(Recorder::default());
    let a1 = st.terminal_attach(&t.id, r1.clone()).await.unwrap();
    assert_eq!(a1.generation, 1);

    // Size, resize (stty size), identity of the server.
    st.terminal_input(
        &t.id,
        b"stty size; cat /etc/sshm-test-name; echo X$((1+1))Y\n".to_vec(),
    )
    .await
    .unwrap();
    r1.wait_for(&st, &t.id, 1, "X2Y").await;
    assert!(r1.text().contains("24 80\r\n"));
    assert!(r1.text().contains("debian13\r\n"));
    st.terminal_resize(&t.id, 120, 40).await.unwrap();
    st.terminal_input(&t.id, b"stty size; echo R$((2+2))S\n".to_vec())
        .await
        .unwrap();
    r1.wait_for(&st, &t.id, 1, "R4S").await;
    assert!(r1.text().contains("40 120\r\n"));

    // Flow control: without acknowledgements at most WINDOW is in flight.
    r1.ack_all(&st, &t.id, 1).await;
    st.terminal_input(
        &t.id,
        b"head -c 3000000 /dev/zero | tr '\\0' y; echo; echo D$((0))NE\n".to_vec(),
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let unacked = r1.unacked();
    assert!(
        unacked > 0 && unacked as u64 <= WINDOW,
        "in flight: {unacked}"
    );
    let before = r1.len();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(r1.len(), before, "nothing more until acknowledged");
    r1.wait_for(&st, &t.id, 1, "D0NE").await;
    assert!(r1.len() > 3_000_000);
    assert!(
        *r1.largest.lock().unwrap() <= 64 * 1024,
        "batches are bounded"
    );

    // Lock: streaming stops, input is refused; the shell keeps running.
    st.lock(LockReason::Manual).await;
    let e = st.terminal_input(&t.id, b"x".to_vec()).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::VaultLocked);
    let len_locked = r1.len();
    st.unlock(SecretString::from(PW.to_owned())).await.unwrap();
    st.terminal_input(&t.id, b"echo AFTER$((9))LOCK\n".to_vec())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(r1.len(), len_locked, "old attachment receives nothing");

    // Re-attach (as after unlocking): replay of the buffered output.
    let r2 = Arc::new(Recorder::default());
    let a2 = st.terminal_attach(&t.id, r2.clone()).await.unwrap();
    assert_eq!(a2.generation, 2);
    assert!(a2.truncated, "3 MB exceeds the ring");
    assert!(a2.replay_bytes as usize <= RING_CAPACITY + 4096);
    r2.wait_for(&st, &t.id, 2, "AFTER9LOCK").await;
    assert!(r2.text().contains("D0NE"));
    // Stale acknowledgements (old generation) are ignored.
    st.terminal_ack(&t.id, 1, 1_000_000).await.unwrap();

    // Exit status reaches the UI.
    st.terminal_input(&t.id, b"exit 3\n".to_vec())
        .await
        .unwrap();
    let ended = wait_terminal(&events, &t.id, "exited").await;
    assert_eq!(ended["exitCode"], 3);
    st.terminal_input(&t.id, b"ignored\n".to_vec())
        .await
        .unwrap();

    st.terminal_close(&t.id).await.unwrap();
    wait_terminal(&events, &t.id, "closed").await;
    assert!(st.terminals_list().await.unwrap().is_empty());
    // The session stays (it was not opened for the terminal).
    assert_eq!(st.sessions.connected_count(), 1);
    let actions: Vec<String> = st
        .activity_recent(50, false)
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.action)
        .collect();
    assert!(actions.contains(&"terminal_opened".into()), "{actions:?}");
    assert!(actions.contains(&"terminal_exited".into()), "{actions:?}");
    answers.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn ssh_terminals_follow_their_session() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let answers = auto_answer(st.clone(), events.clone(), accept());

    // Disconnecting a session ends its terminals (they keep their content).
    let a = connected_session(&st, &events, 2201).await;
    let t1 = st.terminal_open(&a, 80, 24, false).await.unwrap();
    let t2 = st.terminal_open(&a, 80, 24, false).await.unwrap();
    st.session_close(&a).await.unwrap();
    wait_terminal(&events, &t1.id, "disconnected").await;
    wait_terminal(&events, &t2.id, "disconnected").await;
    let e = st.terminal_open(&a, 80, 24, false).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::SessionNotFound);
    st.terminal_close(&t1.id).await.unwrap();
    st.terminal_close(&t2.id).await.unwrap();

    // A session opened for terminals closes with the last of them.
    let b = connected_session(&st, &events, 2202).await;
    let t3 = st.terminal_open(&b, 80, 24, true).await.unwrap();
    let t4 = st.terminal_open(&b, 80, 24, true).await.unwrap();
    assert!(t3.label.contains("2202"));
    st.terminal_close(&t3.id).await.unwrap();
    assert_eq!(st.sessions.connected_count(), 1);
    st.terminal_close(&t4.id).await.unwrap();
    assert_eq!(st.sessions.connected_count(), 0);
    assert!(st.sessions_list().await.unwrap().is_empty());

    // Ten terminals over three servers, each answering with its own name.
    let mut sessions = vec![];
    for port in [2201u16, 2202, 2203] {
        sessions.push((port, connected_session(&st, &events, port).await));
    }
    let names = [(2201, "debian13"), (2202, "ubuntu2404"), (2203, "sftp-off")];
    let mut terms = vec![];
    for i in 0..10 {
        let (port, sid) = &sessions[i % 3];
        let t = st.terminal_open(sid, 80, 24, false).await.unwrap();
        let rec = Arc::new(Recorder::default());
        let a = st.terminal_attach(&t.id, rec.clone()).await.unwrap();
        terms.push((*port, t, rec, a.generation));
    }
    for (port, t, rec, generation) in &terms {
        st.terminal_input(&t.id, b"echo N=$(cat /etc/sshm-test-name)=\n".to_vec())
            .await
            .unwrap();
        let name = names.iter().find(|(p, _)| p == port).unwrap().1;
        rec.wait_for(&st, &t.id, *generation, &format!("N={name}="))
            .await;
        for (_, other) in names.iter().filter(|(p, _)| p != port) {
            assert!(!rec.text().contains(&format!("N={other}=")));
        }
    }
    st.close_all_terminals().await;
    answers.abort();
}
