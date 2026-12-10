//! 0.11.0: the data of SSH Manager survives the rename to WorkShell (ADR-50).
//! A complete SSH Manager data folder (vault, encrypted database with a saved
//! password, port knocking, settings, history) is migrated with the same
//! functions the start-up uses, then opened by a new application state.

use std::path::Path;

use secrecy::SecretString;
use sshm_core::migration::{self, DbOutcome, DirOutcome};
use sshm_core::model::{KnockProtocol, KnockStep, PortKnocking, SecretUpdate};
use sshm_core::paths::AppPaths;
use sshm_ssh::known_hosts::KnownHosts;
use sshm_vault::KdfParams;

use crate::state::{AppState, KdfPolicy};
use crate::tests_phase3::{PW, input};

fn state(data: &Path, state: &Path, cache: &Path) -> AppState {
    let paths = AppPaths {
        data_dir: data.to_path_buf(),
        state_dir: state.to_path_buf(),
        cache_dir: cache.to_path_buf(),
    };
    AppState::new(paths, KdfPolicy::Fixed(KdfParams::insecure_for_tests()))
        .unwrap()
        .with_ssh_env(
            KnownHosts::with_files(None, None, data.join("known_hosts")),
            None,
        )
}

#[tokio::test]
async fn ssh_manager_data_is_taken_over_without_loss() {
    let home = tempfile::tempdir().unwrap();
    let share = home.path().join(".local/share");
    let st_base = home.path().join(".local/state");
    let cache = home.path().join(".cache");
    let (old_data, old_state, old_cache) = (
        share.join("ssh-manager"),
        st_base.join("ssh-manager"),
        cache.join("ssh-manager"),
    );

    // 1. SSH Manager's layout: its folder names and ssh-manager.db.
    let knock = PortKnocking {
        enabled: true,
        steps: vec![
            KnockStep {
                port: 7000,
                protocol: KnockProtocol::Tcp,
            },
            KnockStep {
                port: 8000,
                protocol: KnockProtocol::Udp,
            },
        ],
        ..PortKnocking::default()
    };
    let conn_id = {
        let st = state(&old_data, &old_state, &old_cache);
        st.paths.ensure().unwrap();
        st.initialize(
            SecretString::from(PW.to_owned()),
            SecretString::from(PW.to_owned()),
        )
        .await
        .unwrap();
        let mut i = input("survivor", "127.0.0.1", 2201, "alice");
        i.password = SecretUpdate::Set("alice-test-password".into());
        i.port_knocking = Some(knock.clone());
        let c = st.connection_save(None, i).await.unwrap();
        let mut s = st.settings_get().await.unwrap();
        s.auto_lock_minutes = 30;
        st.settings_update(s).await.unwrap();
        st.lock(crate::model::LockReason::Manual).await;
        c.id
    };
    // The database still has SSH Manager's file name (as 0.10.0 wrote it).
    let new_name = old_data.join(sshm_core::paths::DB_FILE);
    std::fs::rename(&new_name, old_data.join(migration::LEGACY_DB)).unwrap();
    for s in ["-wal", "-shm"] {
        let p = old_data.join(format!("{}{s}", sshm_core::paths::DB_FILE));
        if p.exists() {
            std::fs::rename(&p, old_data.join(format!("{}{s}", migration::LEGACY_DB))).unwrap();
        }
    }
    let vault_before = std::fs::read(old_data.join("vault.json")).unwrap();

    // 2. Migration, as at start-up.
    let (data, a) = migration::migrate_dir(&old_data, &share.join("workshell"));
    let (state_dir, b) = migration::migrate_dir(&old_state, &st_base.join("workshell"));
    let (cache_dir, c) = migration::migrate_dir(&old_cache, &cache.join("workshell"));
    for o in [a, b, c] {
        assert_eq!(o, DirOutcome::Moved { link_created: true });
    }
    assert_eq!(
        migration::migrate_db(&data, sshm_core::paths::DB_FILE),
        DbOutcome::Renamed
    );
    // No copies: one database, one vault, the old names are links.
    let dbs: Vec<_> = walk(home.path())
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "db"))
        .collect();
    assert_eq!(dbs, vec![data.join("workshell.db")]);
    assert!(
        std::fs::symlink_metadata(&old_data)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        std::fs::read(data.join("vault.json")).unwrap(),
        vault_before
    );
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        std::fs::metadata(&data).unwrap().permissions().mode() & 0o777,
        0o700
    );

    // 3. WorkShell opens everything with the same master password.
    let st = state(&data, &state_dir, &cache_dir);
    st.unlock(SecretString::from(PW.to_owned())).await.unwrap();
    let c = st.connection_get(&conn_id).await.unwrap();
    assert_eq!(c.name, "survivor");
    assert!(c.has_password, "the encrypted password is still there");
    assert_eq!(c.port_knocking, Some(knock));
    assert_eq!(st.settings_get().await.unwrap().auto_lock_minutes, 30);
    let h = st.require_unlocked().await.unwrap();
    let (spec, _) = st.build_spec(&h, &conn_id).await.unwrap();
    use secrecy::ExposeSecret;
    assert_eq!(
        spec.password.unwrap().expose_secret(),
        "alice-test-password"
    );
    let events = st.activity_query(Default::default()).await.unwrap().events;
    assert!(
        events.iter().any(|e| e.action == "vault_created"),
        "history kept"
    );
    // A wrong password still fails: nothing was weakened.
    st.lock(crate::model::LockReason::Manual).await;
    assert!(
        st.unlock(SecretString::from("wrong".to_owned()))
            .await
            .is_err()
    );
}

fn walk(p: &Path) -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            let path = e.path();
            let meta = std::fs::symlink_metadata(&path).unwrap();
            if meta.is_dir() {
                out.extend(walk(&path));
            } else if meta.is_file() {
                out.push(path);
            }
        }
    }
    out
}
