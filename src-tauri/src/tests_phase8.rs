//! Phase 8: findings of the security review. Tests marked `ssh` need the
//! OpenSSH test servers (`SSHM_TEST_SSH=1`).

use sshm_core::error::ErrorCode;
use sshm_core::model::SecretUpdate;

use sshm_ssh::client::HostKeyDecision;

use crate::model::SessionState;
use crate::services::sessions::{
    AUTH_FAILURE_WINDOW_MS, AUTH_FAILURES_BEFORE_CONFIRM, SessionManager,
};
use crate::tests_phase3::{input, ssh_enabled, unlocked, wait_state};

#[test]
fn auth_failures_are_counted_per_connection_within_five_minutes() {
    let m = SessionManager::default();
    let t0 = 1_000_000;
    for i in 0..AUTH_FAILURES_BEFORE_CONFIRM {
        m.note_auth_failure("a", t0 + i as i64);
    }
    m.note_auth_failure("b", t0);
    assert_eq!(m.recent_auth_failures("a", t0 + 10), 3);
    assert_eq!(m.recent_auth_failures("b", t0 + 10), 1);
    // Five minutes later they are forgotten.
    assert_eq!(
        m.recent_auth_failures("a", t0 + AUTH_FAILURE_WINDOW_MS + 5),
        0
    );
    m.note_auth_failure("b", t0 + 1);
    m.clear_auth_failures("b");
    assert_eq!(m.recent_auth_failures("b", t0 + 10), 0);
}

/// SECURITY §4: after three failed logins in five minutes the next attempt
/// needs the user's confirmation (a fail2ban jail usually bans after 3–5).
#[tokio::test]
async fn ssh_fourth_attempt_after_three_auth_failures_needs_confirmation() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    // Like the UI with a user who keeps typing the wrong password.
    let answers = {
        let (st, events) = (st.clone(), events.clone());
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
                    let _ = match p["prompt"]["kind"].as_str().unwrap() {
                        "hostKey" => st.prompts.answer_host_key(id, HostKeyDecision::AcceptOnce),
                        _ => st
                            .prompts
                            .answer_credential(id, Some(vec!["still-wrong".into()])),
                    };
                }
                handled = prompts.len();
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            }
        })
    };
    let mut bad = input("wrong@2201", "127.0.0.1", 2201, "alice");
    bad.password = SecretUpdate::Set("definitely-not-alices-password".into());
    let c = st.connection_save(None, bad).await.unwrap();
    for _ in 0..AUTH_FAILURES_BEFORE_CONFIRM {
        let s = st.session_open(&c.id, false).await.unwrap();
        wait_state(&events, &s.id, &[SessionState::Failed]).await;
    }
    let err = st.session_open(&c.id, false).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::AuthRetryConfirm);
    assert_eq!(err.details.as_ref().unwrap()["failures"], 3);
    // Confirmed by the user: it tries again (and fails again here).
    let s = st.session_open(&c.id, true).await.unwrap();
    wait_state(&events, &s.id, &[SessionState::Failed]).await;
    answers.abort();
}

/// Changing the master password re-wraps the same DEK: every stored secret
/// (saved passwords, passphrases, the encrypted command history) must still
/// open afterwards, after a restart too, and only with the new password.
#[tokio::test]
async fn master_password_change_keeps_every_credential() {
    use secrecy::SecretString;
    use sshm_core::paths::AppPaths;
    use sshm_ssh::known_hosts::KnownHosts;
    use sshm_vault::KdfParams;

    use crate::model::LockReason;
    use crate::state::{AppState, KdfPolicy};
    use crate::tests_phase3::{PW, auto_answer};
    use crate::tests_phase6::{command_count, enable_commands};

    const NEW: &str = "a completely different master passphrase";
    let s = |v: &str| SecretString::from(v.to_owned());
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;

    let mut with_secrets = input("alice@2201", "127.0.0.1", 2201, "alice");
    with_secrets.password = SecretUpdate::Set("alice-test-password".into());
    with_secrets.passphrase = SecretUpdate::Set("key-passphrase".into());
    let c = st.connection_save(None, with_secrets).await.unwrap();
    enable_commands(&st, true).await;
    for line in ["uptime", "df -h"] {
        st.record_command(c.id.clone(), "alice@2201".into(), "s".into(), line.into())
            .await;
    }
    let vault_before = std::fs::read(dir.path().join("data/vault.json")).unwrap_or_default();

    // A wrong current password changes nothing.
    let err = st
        .change_password(s("not the password"), s(NEW), s(NEW))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::VaultWrongPassword);
    st.change_password(s(PW), s(NEW), s(NEW)).await.unwrap();
    let vault_after = std::fs::read(dir.path().join("data/vault.json")).unwrap_or_default();
    assert_ne!(
        vault_before, vault_after,
        "vault.json re-written with the new KEK"
    );

    // Lock, then the old password no longer opens and the new one does.
    st.lock(LockReason::Manual).await;
    assert_eq!(
        st.unlock(s(PW)).await.unwrap_err().code,
        ErrorCode::VaultWrongPassword
    );
    // The failed attempt starts the throttle; wait it out like a user would.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    st.unlock(s(NEW)).await.unwrap();
    let got = st.connection_get(&c.id).await.unwrap();
    assert!(got.has_password && got.has_passphrase);
    let h = st.command_history(None, String::new()).await.unwrap();
    let mut lines: Vec<_> = h.entries.iter().map(|e| e.command.as_str()).collect();
    lines.sort_unstable();
    assert_eq!(
        lines,
        ["df -h", "uptime"],
        "encrypted command history still decrypts"
    );
    assert_eq!(command_count(&st).await, 2);

    // After a restart (a new process on the same files) too.
    drop(st);
    let st2 = std::sync::Arc::new(
        AppState::new(
            AppPaths::under(dir.path()),
            KdfPolicy::Fixed(KdfParams::insecure_for_tests()),
        )
        .unwrap()
        .with_ssh_env(
            KnownHosts::with_files(None, None, dir.path().join("app_known_hosts")),
            None,
        ),
    );
    st2.set_sink(std::sync::Arc::new({
        let ev = events.clone();
        move |name, payload| ev.lock().unwrap().push((name.to_owned(), payload))
    }));
    st2.unlock(s(NEW)).await.unwrap();
    assert_eq!(
        st2.command_history(None, String::new())
            .await
            .unwrap()
            .entries
            .len(),
        2
    );

    // And the saved password still logs in, without asking for it.
    if ssh_enabled() {
        let answers = auto_answer(st2.clone(), events.clone(), HostKeyDecision::AcceptOnce);
        let before = events.lock().unwrap().len();
        let opened = st2.session_open(&c.id, false).await.unwrap();
        wait_state(&events, &opened.id, &[SessionState::Connected]).await;
        let asked = events.lock().unwrap()[before..]
            .iter()
            .filter(|(n, v)| n == crate::model::PROMPT_EVENT && v["prompt"]["kind"] != "hostKey")
            .count();
        assert_eq!(asked, 0, "the decrypted saved password was used");
        answers.abort();
    }
}
