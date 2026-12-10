//! Phase 3 acceptance tests at the application layer.
//! Tests marked `ssh` need the OpenSSH test servers (`SSHM_TEST_SSH=1`).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use secrecy::SecretString;
use sshm_core::ErrorCode;
use sshm_core::model::*;
use sshm_core::paths::AppPaths;
use sshm_ssh::client::HostKeyDecision;
use sshm_ssh::known_hosts::KnownHosts;
use sshm_vault::KdfParams;

use crate::model::{AppSettings, LockReason, SessionInfo, SessionState};
use crate::state::{AppState, KdfPolicy};

pub(crate) const PW: &str = "correct horse battery staple";
const ALICE_PW: &str = "alice-test-password";
const SECRET_MARKER: &str = "SSHM-MARKER-3c91ee-ssh-password";

pub(crate) type Events = Arc<Mutex<Vec<(String, serde_json::Value)>>>;

pub(crate) async fn unlocked(root: &std::path::Path) -> (Arc<AppState>, Events) {
    let kh = KnownHosts::with_files(None, None, root.join("app_known_hosts"));
    let st = Arc::new(
        AppState::new(
            AppPaths::under(root),
            KdfPolicy::Fixed(KdfParams::insecure_for_tests()),
        )
        .unwrap()
        .with_ssh_env(kh, None),
    );
    let events: Events = Arc::new(Mutex::new(vec![]));
    let ev = events.clone();
    st.set_sink(Arc::new(move |name, payload| {
        ev.lock().unwrap().push((name.to_owned(), payload))
    }));
    st.initialize(
        SecretString::from(PW.to_owned()),
        SecretString::from(PW.to_owned()),
    )
    .await
    .unwrap();
    (st, events)
}

pub(crate) fn input(name: &str, host: &str, port: u16, user: &str) -> ConnectionInput {
    ConnectionInput {
        name: name.into(),
        host: host.into(),
        port,
        username: user.into(),
        description: String::new(),
        group_id: None,
        auth_methods: vec![AuthMethod::Password],
        key_path: None,
        password: SecretUpdate::Keep,
        passphrase: SecretUpdate::Keep,
        jump_connection_id: None,
        transfer_protocol: TransferProtocol::Sftp,
        options: ConnectionOptions::default(),
        port_knocking: None,
        is_favorite: false,
    }
}

pub(crate) fn group(name: &str, sensitive: bool) -> GroupInput {
    GroupInput {
        name: name.into(),
        description: String::new(),
        color: "violet".into(),
        is_sensitive: sensitive,
    }
}

fn walk(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p))
        } else {
            out.push(p)
        }
    }
    out
}

#[tokio::test]
async fn crud_secrets_groups_and_favorites() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _) = unlocked(dir.path()).await;
    let g = st
        .group_save(None, group("Producción", true))
        .await
        .unwrap();
    assert_eq!(
        st.group_save(None, group("producción", false))
            .await
            .unwrap_err()
            .code,
        ErrorCode::GroupNameTaken
    );

    let mut i = input("web-01", "10.0.0.5", 22, "admin");
    i.group_id = Some(g.id.clone());
    i.password = SecretUpdate::Set(SECRET_MARKER.into());
    let c = st.connection_save(None, i.clone()).await.unwrap();
    assert!(c.has_password);

    // The password is stored only encrypted.
    st.lock(LockReason::Manual).await;
    for f in walk(dir.path()) {
        let bytes = std::fs::read(&f).unwrap();
        assert!(
            !bytes
                .windows(SECRET_MARKER.len())
                .any(|w| w == SECRET_MARKER.as_bytes()),
            "{}",
            f.display()
        );
    }
    st.unlock(SecretString::from(PW.to_owned())).await.unwrap();

    // Keep / clear.
    let mut edit = i.clone();
    edit.password = SecretUpdate::Keep;
    edit.description = "edited".into();
    assert!(
        st.connection_save(Some(c.id.clone()), edit.clone())
            .await
            .unwrap()
            .has_password
    );
    let h = st.require_unlocked().await.unwrap();
    let (spec, _) = st.build_spec(&h, &c.id).await.unwrap();
    assert_eq!(
        secrecy::ExposeSecret::expose_secret(spec.password.as_ref().unwrap()),
        SECRET_MARKER
    );

    // Duplicate re-encrypts the secret under a new id.
    let d = st
        .connection_duplicate(&c.id, "web-02".into())
        .await
        .unwrap();
    assert!(d.has_password && d.id != c.id && !d.is_favorite);
    let (spec2, _) = st.build_spec(&h, &d.id).await.unwrap();
    assert_eq!(
        secrecy::ExposeSecret::expose_secret(spec2.password.as_ref().unwrap()),
        SECRET_MARKER
    );

    edit.password = SecretUpdate::Clear;
    assert!(
        !st.connection_save(Some(c.id.clone()), edit)
            .await
            .unwrap()
            .has_password
    );

    // Favorites and groups.
    assert!(
        st.connection_set_favorite(&c.id, true)
            .await
            .unwrap()
            .is_favorite
    );
    let summary = st.dashboard_summary().await.unwrap();
    assert_eq!((summary.servers_total, summary.favorites_total), (2, 1));

    // Sensitive group: deleting needs the exact name.
    assert_eq!(
        st.connection_delete(&c.id, None).await.unwrap_err().code,
        ErrorCode::ConfirmationRequired
    );
    assert_eq!(
        st.connection_delete(&c.id, Some("WEB-01".into()))
            .await
            .unwrap_err()
            .code,
        ErrorCode::ConfirmationRequired
    );
    st.connection_delete(&c.id, Some("web-01".into()))
        .await
        .unwrap();

    // Deleting the group keeps its connections.
    st.group_delete(&g.id).await.unwrap();
    let left = st.connections_list().await.unwrap();
    assert_eq!(left.len(), 1);
    assert!(left[0].group_id.is_none());
}

#[tokio::test]
async fn validation_and_jump_rules() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _) = unlocked(dir.path()).await;
    let bad = input("x", "bad host", 22, "u");
    assert_eq!(
        st.connection_save(None, bad).await.unwrap_err().code,
        ErrorCode::InvalidInput
    );

    let a = st
        .connection_save(None, input("a", "a.lan", 22, "u"))
        .await
        .unwrap();
    let mut bi = input("b", "b.lan", 22, "u");
    bi.jump_connection_id = Some(a.id.clone());
    let b = st.connection_save(None, bi).await.unwrap();
    // a -> b would close a cycle.
    let mut ai = input("a", "a.lan", 22, "u");
    ai.jump_connection_id = Some(b.id.clone());
    assert_eq!(
        st.connection_save(Some(a.id.clone()), ai)
            .await
            .unwrap_err()
            .code,
        ErrorCode::JumpCycle
    );
    // a is used as jump by b.
    let e = st.connection_delete(&a.id, None).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::ConnectionInUseAsJump);
    assert_eq!(e.details.unwrap()["usedBy"][0], "b");
    // Spec follows the chain.
    let h = st.require_unlocked().await.unwrap();
    let (spec, _) = st.build_spec(&h, &b.id).await.unwrap();
    assert_eq!(spec.jump.unwrap().host, "a.lan");
}

#[tokio::test]
async fn import_ssh_config() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _) = unlocked(dir.path()).await;
    let home = dir.path().join("home");
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    let cfg = home.join(".ssh/config");
    std::fs::write(
        &cfg,
        "Host bastion\n  HostName 203.0.113.10\n  User ops\nHost db\n  HostName 10.1.0.7\n  User postgres\n  ProxyJump bastion\n  IdentityFile ~/.ssh/id_db\nHost *.lan\n  User lan\nHost other\n  ProxyJump unknown-alias\n",
    )
    .unwrap();
    let before = std::fs::read(&cfg).unwrap();
    let preview = st
        .ssh_config_preview_from(cfg.clone(), home.clone())
        .await
        .unwrap();
    assert!(preview.found);
    let aliases: Vec<_> = preview
        .candidates
        .iter()
        .map(|c| c.candidate.alias.clone())
        .collect();
    assert_eq!(aliases, ["bastion", "db", "other"]);
    let g = st
        .group_save(None, group("Importados", false))
        .await
        .unwrap();
    let r = st
        .ssh_config_import_from(
            cfg.clone(),
            home.clone(),
            vec!["bastion".into(), "db".into(), "other".into()],
            Some(g.id.clone()),
        )
        .await
        .unwrap();
    assert_eq!(r.created.len(), 3);
    assert_eq!(r.unresolved_jumps, ["other"]);
    let db = r.created.iter().find(|c| c.name == "db").unwrap();
    let bastion = r.created.iter().find(|c| c.name == "bastion").unwrap();
    assert_eq!(db.jump_connection_id.as_deref(), Some(bastion.id.as_str()));
    assert_eq!(
        db.auth_methods,
        [
            AuthMethod::Agent,
            AuthMethod::PublicKey,
            AuthMethod::Password
        ]
    );
    assert_eq!(
        db.key_path.as_deref(),
        Some(home.join(".ssh/id_db").to_str().unwrap())
    );
    assert_eq!(db.group_id.as_deref(), Some(g.id.as_str()));
    assert_eq!(
        std::fs::read(&cfg).unwrap(),
        before,
        "~/.ssh/config never modified"
    );
    // Second preview flags them as existing.
    let again = st.ssh_config_preview_from(cfg, home).await.unwrap();
    assert!(again.candidates.iter().all(|c| c.already_exists));
}

// ----- against real OpenSSH servers ---------------------------------------

pub(crate) fn ssh_enabled() -> bool {
    std::env::var("SSHM_TEST_SSH").as_deref() == Ok("1")
}

/// Answers prompts like the UI would: accept host keys, give alice's password.
pub(crate) fn auto_answer(
    st: Arc<AppState>,
    events: Events,
    decision: HostKeyDecision,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut handled = 0usize;
        loop {
            let prompts: Vec<serde_json::Value> = events
                .lock()
                .unwrap()
                .iter()
                .filter(|(n, _)| n == crate::model::PROMPT_EVENT)
                .map(|(_, v)| v.clone())
                .collect();
            for p in prompts.iter().skip(handled) {
                let id = p["id"].as_str().unwrap();
                match p["prompt"]["kind"].as_str().unwrap() {
                    "hostKey" => st.prompts.answer_host_key(id, decision).unwrap(),
                    _ => st
                        .prompts
                        .answer_credential(id, Some(vec![ALICE_PW.into()]))
                        .unwrap(),
                }
            }
            handled = prompts.len();
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
}

pub(crate) async fn wait_state(
    events: &Events,
    session: &str,
    wanted: &[SessionState],
) -> SessionInfo {
    for _ in 0..400 {
        let last = events
            .lock()
            .unwrap()
            .iter()
            .rev()
            .filter(|(n, v)| n == crate::model::SESSION_EVENT && v["id"] == session)
            .map(|(_, v)| v.clone())
            .next();
        if let Some(v) = last {
            let state: SessionState = match v["state"].as_str().unwrap() {
                "connecting" => SessionState::Connecting,
                "connected" => SessionState::Connected,
                "disconnected" => SessionState::Disconnected,
                "failed" => SessionState::Failed,
                _ => SessionState::Closed,
            };
            if wanted.contains(&state) {
                return SessionInfo {
                    id: session.into(),
                    connection_id: v["connectionId"].as_str().unwrap().into(),
                    label: v["label"].as_str().unwrap().into(),
                    state,
                    started_at: 0,
                    connected_at: None,
                    auth_method: None,
                    host_key_fingerprint: v["hostKeyFingerprint"].as_str().map(Into::into),
                    error: None,
                    background: false,
                };
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("session {session} never reached {wanted:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn ssh_sessions_prompts_history_and_lock() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let answers = auto_answer(
        st.clone(),
        events.clone(),
        HostKeyDecision::AcceptAndSave {
            also_user_file: false,
        },
    );
    // No saved password: asked through a prompt.
    let c = st
        .connection_save(None, input("alice@2201", "127.0.0.1", 2201, "alice"))
        .await
        .unwrap();

    let s = st.session_open(&c.id, false).await.unwrap();
    let info = wait_state(
        &events,
        &s.id,
        &[SessionState::Connected, SessionState::Failed],
    )
    .await;
    assert_eq!(info.state, SessionState::Connected);
    assert_eq!(st.sessions.connected_count(), 1);

    // Two sessions to the same server are allowed.
    let s2 = st.session_open(&c.id, false).await.unwrap();
    wait_state(&events, &s2.id, &[SessionState::Connected]).await;
    assert_eq!(st.sessions.connected_count(), 2);

    // Lock keeps sessions by default (Q-03)...
    st.lock(LockReason::Manual).await;
    assert_eq!(st.sessions.connected_count(), 2);
    st.unlock(SecretString::from(PW.to_owned())).await.unwrap();
    // ...and closes them when configured.
    st.settings_update(AppSettings {
        keep_sessions_on_lock: false,
        ..AppSettings::default()
    })
    .await
    .unwrap();
    st.session_close(&s2.id).await.unwrap();
    assert_eq!(st.sessions.connected_count(), 1);
    st.lock(LockReason::Manual).await;
    assert_eq!(st.sessions.connected_count(), 0);
    assert_eq!(
        st.prompts.pending_count(),
        0,
        "locking cancels pending prompts"
    );
    st.unlock(SecretString::from(PW.to_owned())).await.unwrap();

    let history = st.connection_history(&c.id, 10).await.unwrap();
    let outcomes: Vec<_> = history.iter().map(|h| h.outcome.as_str()).collect();
    assert_eq!(outcomes, ["closed", "closed"], "{outcomes:?}");
    assert!(
        st.connections_list().await.unwrap()[0]
            .last_connected_at
            .is_some()
    );

    // The accepted key went to WorkShell's own file.
    let entries = st.known_hosts_list().await.unwrap();
    assert!(
        entries
            .iter()
            .any(|e| e.source == "app" && e.host == "[127.0.0.1]:2201")
    );
    let actions: Vec<String> = st
        .activity_recent(50, false)
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.action)
        .collect();
    for a in ["host_key_accepted", "connected", "disconnected"] {
        assert!(actions.contains(&a.to_owned()), "{a} missing: {actions:?}");
    }
    answers.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn ssh_changed_key_and_test_report() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let answers = auto_answer(
        st.clone(),
        events.clone(),
        HostKeyDecision::AcceptAndSave {
            also_user_file: false,
        },
    );
    let mut i = input("alice@2202", "127.0.0.1", 2202, "alice");
    i.password = SecretUpdate::Set(ALICE_PW.into());
    let c = st.connection_save(None, i).await.unwrap();

    let report = st.connection_test(&c.id, "attempt-1").await.unwrap();
    assert!(report.success, "{report:?}");
    assert_eq!(
        (report.sftp_available, report.scp_available),
        (Some(true), Some(true))
    );
    let steps: Vec<String> = report
        .steps
        .iter()
        .filter(|s| s.status == "ok")
        .map(|s| s.step.clone())
        .collect();
    assert_eq!(steps, ["resolve", "tcp", "host_key", "auth", "sftp", "scp"]);

    // Replace the recorded key with another one: the server now looks changed.
    let app_file = dir.path().join("app_known_hosts");
    let text = std::fs::read_to_string(&app_file).unwrap();
    let fake = "[127.0.0.1]:2202 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIL7Zf3m5HkY9Qm3k7t8bVxq2l0W1n5h3b2c9v8x7y6z5\n";
    std::fs::write(
        &app_file,
        text.lines()
            .filter(|l| !l.contains("ed25519"))
            .map(|l| format!("{l}\n"))
            .collect::<String>()
            + fake,
    )
    .unwrap();
    let s = st.session_open(&c.id, false).await.unwrap();
    wait_state(&events, &s.id, &[SessionState::Failed]).await;
    let failed = events
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|(n, v)| n == crate::model::SESSION_EVENT && v["id"] == s.id.as_str())
        .map(|(_, v)| v.clone())
        .unwrap();
    assert_eq!(failed["error"]["code"], "SSH_HOST_KEY_CHANGED");
    assert_eq!(failed["error"]["details"]["recorded"]["source"], "app");
    let errors = st.activity_recent(10, true).await.unwrap();
    assert_eq!(errors[0].action, "host_key_changed");
    answers.abort();
}
