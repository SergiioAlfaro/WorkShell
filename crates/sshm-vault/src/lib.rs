//! Master-password vault (see `fase1/SECURITY.md` §3).
//!
//! * Argon2id derives a master key from the master password.
//! * HKDF-SHA256 splits it into a key-encryption key (KEK) and a
//!   verification key, so password verification and encryption never share
//!   a key.
//! * A random 256-bit data-encryption key (DEK) is wrapped with the KEK
//!   using XChaCha20-Poly1305. Changing the password only re-wraps the DEK.
//! * The DEK derives the SQLCipher database key and encrypts individual
//!   secrets (defence in depth inside the encrypted database).

mod crypto;
mod locked;
mod policy;
mod vault;

pub use crypto::{EncryptedSecret, SecretCipher};
pub use locked::LockedKey;
pub use policy::{PolicyViolation, validate_new_password};
pub use secrecy::{ExposeSecret, SecretString};
pub use vault::{
    KdfParams, UnlockOutcome, UnlockedKeys, VaultError, VaultState, VaultStore, throttle_delay_ms,
};
