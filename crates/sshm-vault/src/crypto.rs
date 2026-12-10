//! Cryptographic primitives: Argon2id, HKDF, HMAC and XChaCha20-Poly1305.

use argon2::{Algorithm, Argon2, ParamsBuilder, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};

use crate::locked::{KEY_LEN, LockedKey};

pub(crate) const NONCE_LEN: usize = 24;
pub(crate) const SALT_LEN: usize = 16;

pub(crate) const INFO_KEK: &[u8] = b"sshm/v1/kek";
pub(crate) const INFO_VERIFY: &[u8] = b"sshm/v1/verify";
pub(crate) const INFO_DB: &[u8] = b"sshm/v1/db";
pub(crate) const VERIFIER_MESSAGE: &[u8] = b"sshm/v1/password-verifier";
pub(crate) const DEK_WRAP_AAD: &[u8] = b"sshm/v1/dek-wrap";

#[derive(Debug)]
pub(crate) struct CryptoError;

/// Argon2id(password, salt) -> 32-byte master key.
pub(crate) fn derive_master_key(
    password: &[u8],
    salt: &[u8],
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
) -> Result<LockedKey, CryptoError> {
    let params = ParamsBuilder::new()
        .m_cost(memory_kib)
        .t_cost(iterations)
        .p_cost(parallelism)
        .output_len(KEY_LEN)
        .build()
        .map_err(|_| CryptoError)?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = [0u8; KEY_LEN];
    argon
        .hash_password_into(password, salt, &mut out)
        .map_err(|_| CryptoError)?;
    Ok(LockedKey::from_bytes(out))
}

/// HKDF-SHA256 expansion of `ikm` for a given purpose.
pub(crate) fn hkdf_subkey(ikm: &LockedKey, info: &[u8]) -> LockedKey {
    let hk = Hkdf::<Sha256>::new(None, ikm.expose());
    let mut out = [0u8; KEY_LEN];
    hk.expand(info, &mut out)
        .expect("32 bytes is a valid HKDF-SHA256 output length");
    LockedKey::from_bytes(out)
}

pub(crate) fn compute_verifier(verify_key: &LockedKey) -> [u8; 32] {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(verify_key.expose())
        .expect("any key length is valid for HMAC");
    mac.update(VERIFIER_MESSAGE);
    let tag = mac.finalize().into_bytes();
    let mut out = [0u8; 32];
    out.copy_from_slice(&tag);
    out
}

pub(crate) fn verifiers_equal(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}

pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("operating system random generator unavailable");
    b
}

fn cipher(key: &LockedKey) -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new_from_slice(key.expose()).expect("32-byte key")
}

pub(crate) fn seal(
    key: &LockedKey,
    nonce: &[u8; NONCE_LEN],
    aad: &[u8],
    plaintext: &[u8],
) -> Vec<u8> {
    cipher(key)
        .encrypt(
            &XNonce::from(*nonce),
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .expect("XChaCha20-Poly1305 encryption cannot fail for these sizes")
}

pub(crate) fn open(
    key: &LockedKey,
    nonce: &[u8],
    aad: &[u8],
    ciphertext: &[u8],
) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
    let nonce: [u8; NONCE_LEN] = nonce.try_into().map_err(|_| CryptoError)?;
    cipher(key)
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| CryptoError)
}

pub(crate) fn wrap_dek(kek: &LockedKey, dek: &LockedKey) -> ([u8; NONCE_LEN], Vec<u8>) {
    let nonce = random_bytes::<NONCE_LEN>();
    (nonce, seal(kek, &nonce, DEK_WRAP_AAD, dek.expose()))
}

pub(crate) fn unwrap_dek(
    kek: &LockedKey,
    nonce: &[u8],
    wrapped: &[u8],
) -> Result<LockedKey, CryptoError> {
    let plain = open(kek, nonce, DEK_WRAP_AAD, wrapped)?;
    let mut bytes: [u8; KEY_LEN] = plain.as_slice().try_into().map_err(|_| CryptoError)?;
    let key = LockedKey::from_bytes(bytes);
    bytes.zeroize();
    Ok(key)
}

/// A secret encrypted with the DEK.
#[derive(Clone, PartialEq, Eq)]
pub struct EncryptedSecret {
    pub nonce: Vec<u8>,
    pub ciphertext: Vec<u8>,
}

impl std::fmt::Debug for EncryptedSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EncryptedSecret({} bytes)", self.ciphertext.len())
    }
}

/// Encrypts and decrypts individual secrets with the DEK. Every secret is
/// bound to its id and kind through the associated data, so a ciphertext
/// copied to another row fails authentication.
pub struct SecretCipher<'a> {
    dek: &'a LockedKey,
}

pub(crate) const SECRET_AAD_VERSION: u32 = 1;

fn secret_aad(id: &str, kind: &str) -> Vec<u8> {
    format!("sshm/v{SECRET_AAD_VERSION}/secret|{id}|{kind}").into_bytes()
}

impl<'a> SecretCipher<'a> {
    pub(crate) fn new(dek: &'a LockedKey) -> Self {
        Self { dek }
    }

    pub fn encrypt(&self, id: &str, kind: &str, plaintext: &[u8]) -> EncryptedSecret {
        let nonce = random_bytes::<NONCE_LEN>();
        EncryptedSecret {
            nonce: nonce.to_vec(),
            ciphertext: seal(self.dek, &nonce, &secret_aad(id, kind), plaintext),
        }
    }

    /// Returns `None` if authentication fails (tampering or wrong row).
    pub fn decrypt(
        &self,
        id: &str,
        kind: &str,
        secret: &EncryptedSecret,
    ) -> Option<Zeroizing<Vec<u8>>> {
        open(
            self.dek,
            &secret.nonce,
            &secret_aad(id, kind),
            &secret.ciphertext,
        )
        .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 9106 §5.3 Argon2id test vector (uses secret and associated data).
    #[test]
    fn argon2id_rfc9106_vector() {
        use argon2::AssociatedData;
        let params = ParamsBuilder::new()
            .m_cost(32)
            .t_cost(3)
            .p_cost(4)
            .data(AssociatedData::new(&[0x04; 12]).unwrap())
            .output_len(32)
            .build()
            .unwrap();
        let argon =
            Argon2::new_with_secret(&[0x03; 8], Algorithm::Argon2id, Version::V0x13, params)
                .unwrap();
        let mut out = [0u8; 32];
        argon
            .hash_password_into(&[0x01; 32], &[0x02; 16], &mut out)
            .unwrap();
        assert_eq!(
            hex::encode(out),
            "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659"
        );
    }

    /// draft-irtf-cfrg-xchacha-03 §A.3.1 AEAD_XChaCha20_Poly1305 test vector.
    #[test]
    fn xchacha20poly1305_draft_vector() {
        let key: [u8; 32] = core::array::from_fn(|i| 0x80 + i as u8);
        let nonce: [u8; 24] = core::array::from_fn(|i| 0x40 + i as u8);
        let aad = hex::decode("50515253c0c1c2c3c4c5c6c7").unwrap();
        let pt = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
        let k = LockedKey::from_bytes(key);
        let ct = seal(&k, &nonce, &aad, pt);
        assert_eq!(
            hex::encode(&ct),
            concat!(
                "bd6d179d3e83d43b9576579493c0e939572a1700252bfaccbed2902c21396cbb",
                "731c7f1b0b4aa6440bf3a82f4eda7e39ae64c6708c54c216cb96b72e1213b452",
                "2f8c9ba40db5d945b11b69b982c1bb9e3f3fac2bc369488f76b2383565d3fff9",
                "21f9664c97637da9768812f615c68b13b52e",
                "c0875924c1c7987947deafd8780acf49"
            )
        );
        assert_eq!(open(&k, &nonce, &aad, &ct).unwrap().as_slice(), pt);
    }

    #[test]
    fn secret_roundtrip_and_binding() {
        let dek = LockedKey::random();
        let c = SecretCipher::new(&dek);
        let s = c.encrypt("id-1", "ssh_password", b"hunter2");
        assert_eq!(
            c.decrypt("id-1", "ssh_password", &s).unwrap().as_slice(),
            b"hunter2"
        );
        assert!(
            c.decrypt("id-2", "ssh_password", &s).is_none(),
            "bound to id"
        );
        assert!(
            c.decrypt("id-1", "key_passphrase", &s).is_none(),
            "bound to kind"
        );
        let mut t = s.clone();
        t.ciphertext[0] ^= 1;
        assert!(
            c.decrypt("id-1", "ssh_password", &t).is_none(),
            "tamper detected"
        );
        let mut n = s.clone();
        n.nonce[0] ^= 1;
        assert!(
            c.decrypt("id-1", "ssh_password", &n).is_none(),
            "nonce tamper detected"
        );
    }

    #[test]
    fn nonces_are_unique() {
        let dek = LockedKey::random();
        let c = SecretCipher::new(&dek);
        let a = c.encrypt("i", "k", b"x");
        let b = c.encrypt("i", "k", b"x");
        assert_ne!(a.nonce, b.nonce);
        assert_ne!(a.ciphertext, b.ciphertext);
    }
}
