//! Vault file management: initialise, unlock, change password, reset.
//!
//! The vault metadata lives in a small JSON file *outside* the encrypted
//! database because it is needed before the database can be opened.

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use sshm_core::{AppError, ErrorCode, fsutil, time};

use crate::SecretCipher;
use crate::crypto::{self, NONCE_LEN, SALT_LEN};
use crate::locked::LockedKey;
use crate::policy::{self, PolicyViolation};

const FORMAT_VERSION: u32 = 1;
/// Failed attempts allowed before the delay starts.
const FREE_ATTEMPTS: u32 = 3;
const MAX_DELAY_MS: u64 = 60_000;

/// Argon2id parameters, stored with the vault so they can be raised later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KdfParams {
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

impl Default for KdfParams {
    /// RFC 9106 second recommended option (64 MiB, 3 passes), one lane.
    fn default() -> Self {
        Self {
            memory_kib: 64 * 1024,
            iterations: 3,
            parallelism: 1,
        }
    }
}

impl KdfParams {
    /// Memory used by calibrated parameters (128 MiB).
    pub const CALIBRATED_MEMORY_KIB: u32 = 128 * 1024;
    const MIN_ITERATIONS: u32 = 3;
    const MAX_ITERATIONS: u32 = 12;

    /// Measures this machine and picks the number of passes so one
    /// derivation takes about `target`, never below the RFC 9106 baseline
    /// strength. Runs one or two derivations: call it off the UI thread.
    pub fn calibrated(target: std::time::Duration) -> Self {
        let memory_kib = Self::CALIBRATED_MEMORY_KIB;
        let start = std::time::Instant::now();
        let ok =
            crypto::derive_master_key(b"calibration", &[0u8; SALT_LEN], memory_kib, 1, 1).is_ok();
        let one_pass = start.elapsed().max(std::time::Duration::from_millis(1));
        if !ok {
            return Self::default();
        }
        let passes = (target.as_secs_f64() / one_pass.as_secs_f64()).round() as u32;
        Self {
            memory_kib,
            iterations: passes.clamp(Self::MIN_ITERATIONS, Self::MAX_ITERATIONS),
            parallelism: 1,
        }
    }

    /// Cheap parameters for tests only.
    pub fn insecure_for_tests() -> Self {
        Self {
            memory_kib: 256,
            iterations: 1,
            parallelism: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VaultFile {
    format: u32,
    kdf_algorithm: String,
    kdf: KdfParams,
    salt: String,
    verifier: String,
    wrapped_dek: String,
    wrap_nonce: String,
    failed_unlock_count: u32,
    last_failed_unlock_at: Option<i64>,
    created_at: i64,
    updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultState {
    Uninitialized,
    Locked,
}

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("vault not initialised")]
    NotInitialized,
    #[error("vault already initialised")]
    AlreadyInitialized,
    #[error("wrong password")]
    WrongPassword,
    #[error("throttled")]
    Throttled { retry_after_ms: u64 },
    #[error("vault integrity check failed")]
    Integrity,
    #[error("password policy")]
    Policy(PolicyViolation),
    #[error("io")]
    Io(#[from] std::io::Error),
}

impl From<VaultError> for AppError {
    fn from(e: VaultError) -> Self {
        match e {
            VaultError::NotInitialized => AppError::new(ErrorCode::VaultNotInitialized),
            VaultError::AlreadyInitialized => AppError::new(ErrorCode::VaultAlreadyInitialized),
            VaultError::WrongPassword => AppError::new(ErrorCode::VaultWrongPassword),
            VaultError::Throttled { retry_after_ms } => {
                AppError::new(ErrorCode::VaultThrottled).with_retry_after(retry_after_ms)
            }
            VaultError::Integrity => AppError::new(ErrorCode::VaultIntegrity),
            VaultError::Policy(v) => AppError::new(ErrorCode::PasswordPolicy)
                .with_details(serde_json::json!({ "reason": v.as_str() })),
            VaultError::Io(e) => e.into(),
        }
    }
}

/// Delay imposed after `failed` consecutive failures:
/// 0 for the first three, then 2 s, 4 s, 8 s… capped at 60 s.
pub fn throttle_delay_ms(failed: u32) -> u64 {
    if failed <= FREE_ATTEMPTS {
        return 0;
    }
    let exp = (failed - FREE_ATTEMPTS).min(16);
    (1000u64 << exp).min(MAX_DELAY_MS)
}

/// Keys available while the application is unlocked.
pub struct UnlockedKeys {
    dek: LockedKey,
}

impl UnlockedKeys {
    /// Key for SQLCipher, derived from the DEK (never the DEK itself).
    pub fn database_key(&self) -> LockedKey {
        crypto::hkdf_subkey(&self.dek, crypto::INFO_DB)
    }

    pub fn secrets(&self) -> SecretCipher<'_> {
        SecretCipher::new(&self.dek)
    }
}

impl std::fmt::Debug for UnlockedKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UnlockedKeys([REDACTED])")
    }
}

pub struct UnlockOutcome {
    pub keys: UnlockedKeys,
    /// Failed attempts that happened since the last successful unlock.
    pub failed_attempts_before: u32,
}

/// Manages the vault file.
#[derive(Debug, Clone)]
pub struct VaultStore {
    path: PathBuf,
    params: KdfParams,
}

impl VaultStore {
    pub fn new(path: impl Into<PathBuf>, params: KdfParams) -> Self {
        Self {
            path: path.into(),
            params,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn state(&self) -> VaultState {
        if self.path.exists() {
            VaultState::Locked
        } else {
            VaultState::Uninitialized
        }
    }

    /// Remaining throttle delay, if any.
    pub fn retry_after_ms(&self) -> Result<Option<u64>, VaultError> {
        let file = self.read()?;
        Ok(remaining_delay(&file, time::now_ms()))
    }

    /// Creates the vault. Fails if one exists.
    pub fn initialize(&self, password: &SecretString) -> Result<UnlockedKeys, VaultError> {
        if self.path.exists() {
            return Err(VaultError::AlreadyInitialized);
        }
        policy::validate_new_password(password.expose_secret()).map_err(VaultError::Policy)?;
        let dek = LockedKey::random();
        let now = time::now_ms();
        let file = self.build_file(password, &dek, self.params, now, now)?;
        self.write(&file)?;
        Ok(UnlockedKeys { dek })
    }

    pub fn unlock(&self, password: &SecretString) -> Result<UnlockOutcome, VaultError> {
        self.unlock_at(password, time::now_ms())
    }

    pub(crate) fn unlock_at(
        &self,
        password: &SecretString,
        now: i64,
    ) -> Result<UnlockOutcome, VaultError> {
        let mut file = self.read()?;
        if let Some(ms) = remaining_delay(&file, now) {
            return Err(VaultError::Throttled { retry_after_ms: ms });
        }
        match open_with_password(&file, password) {
            Ok(dek) => {
                let failed = file.failed_unlock_count;
                if failed > 0 {
                    file.failed_unlock_count = 0;
                    file.last_failed_unlock_at = None;
                    file.updated_at = now;
                    self.write(&file)?;
                }
                Ok(UnlockOutcome {
                    keys: UnlockedKeys { dek },
                    failed_attempts_before: failed,
                })
            }
            Err(VaultError::WrongPassword) => {
                file.failed_unlock_count = file.failed_unlock_count.saturating_add(1);
                file.last_failed_unlock_at = Some(now);
                file.updated_at = now;
                self.write(&file)?;
                Err(VaultError::WrongPassword)
            }
            Err(e) => Err(e),
        }
    }

    /// Re-wraps the same DEK under a key derived from `new`. The current
    /// password is required even while unlocked. Secrets are untouched.
    pub fn change_password(
        &self,
        current: &SecretString,
        new: &SecretString,
    ) -> Result<(), VaultError> {
        policy::validate_new_password(new.expose_secret()).map_err(VaultError::Policy)?;
        let old = self.read()?;
        let now = time::now_ms();
        if let Some(ms) = remaining_delay(&old, now) {
            return Err(VaultError::Throttled { retry_after_ms: ms });
        }
        let dek = match open_with_password(&old, current) {
            Ok(dek) => dek,
            Err(VaultError::WrongPassword) => {
                let mut f = old.clone();
                f.failed_unlock_count = f.failed_unlock_count.saturating_add(1);
                f.last_failed_unlock_at = Some(now);
                self.write(&f)?;
                return Err(VaultError::WrongPassword);
            }
            Err(e) => return Err(e),
        };
        // New parameters may be stronger than the old ones.
        let file = self.build_file(new, &dek, self.params, old.created_at, now)?;
        self.write(&file)
    }

    /// Deletes the vault file. The caller deletes the encrypted database,
    /// which becomes unreadable without the DEK.
    pub fn reset(&self) -> Result<(), VaultError> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    fn build_file(
        &self,
        password: &SecretString,
        dek: &LockedKey,
        params: KdfParams,
        created_at: i64,
        now: i64,
    ) -> Result<VaultFile, VaultError> {
        let salt = crypto::random_bytes::<SALT_LEN>();
        let master = crypto::derive_master_key(
            password.expose_secret().as_bytes(),
            &salt,
            params.memory_kib,
            params.iterations,
            params.parallelism,
        )
        .map_err(|_| VaultError::Integrity)?;
        let kek = crypto::hkdf_subkey(&master, crypto::INFO_KEK);
        let verify = crypto::hkdf_subkey(&master, crypto::INFO_VERIFY);
        let verifier = crypto::compute_verifier(&verify);
        let (nonce, wrapped) = crypto::wrap_dek(&kek, dek);
        Ok(VaultFile {
            format: FORMAT_VERSION,
            kdf_algorithm: "argon2id".into(),
            kdf: params,
            salt: B64.encode(salt),
            verifier: B64.encode(verifier),
            wrapped_dek: B64.encode(wrapped),
            wrap_nonce: B64.encode(nonce),
            failed_unlock_count: 0,
            last_failed_unlock_at: None,
            created_at,
            updated_at: now,
        })
    }

    fn read(&self) -> Result<VaultFile, VaultError> {
        let bytes = match std::fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(VaultError::NotInitialized);
            }
            Err(e) => return Err(e.into()),
        };
        let file: VaultFile = serde_json::from_slice(&bytes).map_err(|_| VaultError::Integrity)?;
        if file.format != FORMAT_VERSION || file.kdf_algorithm != "argon2id" {
            return Err(VaultError::Integrity);
        }
        Ok(file)
    }

    fn write(&self, file: &VaultFile) -> Result<(), VaultError> {
        let json = serde_json::to_vec_pretty(file).expect("vault file serialises");
        fsutil::write_atomic_private(&self.path, &json)?;
        Ok(())
    }
}

fn remaining_delay(file: &VaultFile, now: i64) -> Option<u64> {
    let delay = throttle_delay_ms(file.failed_unlock_count);
    let last = file.last_failed_unlock_at?;
    let until = last.saturating_add(delay as i64);
    (delay > 0 && now < until).then(|| (until - now) as u64)
}

fn decode(field: &str) -> Result<Vec<u8>, VaultError> {
    B64.decode(field).map_err(|_| VaultError::Integrity)
}

/// Verifies the password and unwraps the DEK.
fn open_with_password(file: &VaultFile, password: &SecretString) -> Result<LockedKey, VaultError> {
    let salt = decode(&file.salt)?;
    let verifier = decode(&file.verifier)?;
    let wrapped = decode(&file.wrapped_dek)?;
    let nonce = decode(&file.wrap_nonce)?;
    if salt.len() != SALT_LEN || nonce.len() != NONCE_LEN {
        return Err(VaultError::Integrity);
    }
    let master = crypto::derive_master_key(
        password.expose_secret().as_bytes(),
        &salt,
        file.kdf.memory_kib,
        file.kdf.iterations,
        file.kdf.parallelism,
    )
    .map_err(|_| VaultError::Integrity)?;
    let verify = crypto::hkdf_subkey(&master, crypto::INFO_VERIFY);
    if !crypto::verifiers_equal(&crypto::compute_verifier(&verify), &verifier) {
        return Err(VaultError::WrongPassword);
    }
    let kek = crypto::hkdf_subkey(&master, crypto::INFO_KEK);
    // Correct password but the wrapped key does not authenticate:
    // corruption or tampering, never "wrong password".
    crypto::unwrap_dek(&kek, &nonce, &wrapped).map_err(|_| VaultError::Integrity)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PW: &str = "correct horse battery staple";
    const PW2: &str = "Tr0mpeta-Lunar-93";

    fn store(dir: &tempfile::TempDir) -> VaultStore {
        VaultStore::new(
            dir.path().join("vault.json"),
            KdfParams::insecure_for_tests(),
        )
    }

    fn s(p: &str) -> SecretString {
        SecretString::from(p.to_owned())
    }

    #[test]
    fn lifecycle() {
        let dir = tempfile::tempdir().unwrap();
        let v = store(&dir);
        assert_eq!(v.state(), VaultState::Uninitialized);
        let keys = v.initialize(&s(PW)).unwrap();
        let secret = keys.secrets().encrypt("id", "ssh_password", b"top-secret");
        let db_key = *keys.database_key().expose();
        drop(keys);
        assert_eq!(v.state(), VaultState::Locked);
        assert!(matches!(
            v.initialize(&s(PW)),
            Err(VaultError::AlreadyInitialized)
        ));

        let out = v.unlock(&s(PW)).unwrap();
        assert_eq!(out.failed_attempts_before, 0);
        assert_eq!(
            out.keys
                .secrets()
                .decrypt("id", "ssh_password", &secret)
                .unwrap()
                .as_slice(),
            b"top-secret"
        );
        assert_eq!(
            out.keys.database_key().expose(),
            &db_key,
            "db key stable across unlocks"
        );
    }

    #[test]
    fn file_does_not_contain_password_or_keys() {
        let dir = tempfile::tempdir().unwrap();
        let v = store(&dir);
        let keys = v.initialize(&s(PW)).unwrap();
        let raw = std::fs::read(v.path()).unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert!(!text.contains(PW));
        assert!(!raw.windows(32).any(|w| w == keys.database_key().expose()));
        assert!(sshm_core::fsutil::is_private_file(v.path()).unwrap());
    }

    #[test]
    fn change_password_keeps_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let v = store(&dir);
        let keys = v.initialize(&s(PW)).unwrap();
        let secret = keys.secrets().encrypt("id", "k", b"payload");
        let db_key = *keys.database_key().expose();
        assert!(matches!(
            v.change_password(&s("wrong password!!"), &s(PW2)),
            Err(VaultError::WrongPassword)
        ));
        assert!(matches!(
            v.change_password(&s(PW), &s("short")),
            Err(VaultError::Policy(PolicyViolation::TooShort))
        ));
        v.change_password(&s(PW), &s(PW2)).unwrap();
        assert!(matches!(v.unlock(&s(PW)), Err(VaultError::WrongPassword)));
        let out = v.unlock(&s(PW2)).unwrap();
        assert_eq!(
            out.keys
                .secrets()
                .decrypt("id", "k", &secret)
                .unwrap()
                .as_slice(),
            b"payload"
        );
        assert_eq!(out.keys.database_key().expose(), &db_key);
    }

    #[test]
    fn throttling_persists() {
        let dir = tempfile::tempdir().unwrap();
        let v = store(&dir);
        v.initialize(&s(PW)).unwrap();
        let t0 = 1_000_000;
        for _ in 0..3 {
            assert!(matches!(
                v.unlock_at(&s("bad password!!"), t0),
                Err(VaultError::WrongPassword)
            ));
        }
        // 4th failure allowed immediately, then 2 s delay applies.
        assert!(matches!(
            v.unlock_at(&s("bad password!!"), t0),
            Err(VaultError::WrongPassword)
        ));
        // A fresh store (simulates restart) still enforces the delay.
        let v2 = store(&dir);
        match v2.unlock_at(&s(PW), t0 + 500) {
            Err(VaultError::Throttled { retry_after_ms }) => assert_eq!(retry_after_ms, 1500),
            other => panic!("expected throttle, got {:?}", other.err()),
        }
        let out = v2.unlock_at(&s(PW), t0 + 2_000).unwrap();
        assert_eq!(out.failed_attempts_before, 4);
        // Counter reset after success.
        assert!(
            v2.unlock_at(&s(PW), t0 + 2_001)
                .unwrap()
                .failed_attempts_before
                == 0
        );
    }

    #[test]
    fn delay_schedule() {
        assert_eq!(throttle_delay_ms(3), 0);
        assert_eq!(throttle_delay_ms(4), 2_000);
        assert_eq!(throttle_delay_ms(5), 4_000);
        assert_eq!(throttle_delay_ms(6), 8_000);
        assert_eq!(throttle_delay_ms(9), 60_000);
        assert_eq!(throttle_delay_ms(u32::MAX), 60_000);
    }

    fn tamper(path: &Path, field: &str) {
        let mut json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let mut bytes = B64.decode(json[field].as_str().unwrap()).unwrap();
        bytes[0] ^= 0x01;
        json[field] = B64.encode(bytes).into();
        std::fs::write(path, serde_json::to_vec(&json).unwrap()).unwrap();
    }

    #[test]
    fn tampered_wrapped_key_is_integrity_error() {
        let dir = tempfile::tempdir().unwrap();
        let v = store(&dir);
        v.initialize(&s(PW)).unwrap();
        tamper(v.path(), "wrappedDek");
        assert!(matches!(v.unlock(&s(PW)), Err(VaultError::Integrity)));
    }

    #[test]
    fn tampered_nonce_is_integrity_error() {
        let dir = tempfile::tempdir().unwrap();
        let v = store(&dir);
        v.initialize(&s(PW)).unwrap();
        tamper(v.path(), "wrapNonce");
        assert!(matches!(v.unlock(&s(PW)), Err(VaultError::Integrity)));
    }

    #[test]
    fn tampered_salt_looks_like_wrong_password() {
        // Changing the salt changes every derived key: indistinguishable
        // from a wrong password, and never yields data.
        let dir = tempfile::tempdir().unwrap();
        let v = store(&dir);
        v.initialize(&s(PW)).unwrap();
        tamper(v.path(), "salt");
        assert!(matches!(v.unlock(&s(PW)), Err(VaultError::WrongPassword)));
    }

    #[test]
    fn garbage_file_is_integrity_error() {
        let dir = tempfile::tempdir().unwrap();
        let v = store(&dir);
        std::fs::write(v.path(), b"{not json").unwrap();
        assert!(matches!(v.unlock(&s(PW)), Err(VaultError::Integrity)));
    }

    #[test]
    fn reset_removes_vault() {
        let dir = tempfile::tempdir().unwrap();
        let v = store(&dir);
        v.initialize(&s(PW)).unwrap();
        v.reset().unwrap();
        assert_eq!(v.state(), VaultState::Uninitialized);
        v.reset().unwrap();
    }

    /// Measures the real parameters. Run with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn calibrate_default_params() {
        for p in [
            KdfParams::default(),
            KdfParams::calibrated(std::time::Duration::from_millis(800)),
        ] {
            let start = std::time::Instant::now();
            crypto::derive_master_key(
                PW.as_bytes(),
                &[7u8; 16],
                p.memory_kib,
                p.iterations,
                p.parallelism,
            )
            .unwrap();
            println!("argon2id {:?}: {:?}", p, start.elapsed());
        }
    }
}
