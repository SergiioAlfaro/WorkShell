//! 256-bit keys kept in locked memory and wiped on drop.

use zeroize::Zeroize;

pub const KEY_LEN: usize = 32;

/// A 32-byte key on the heap. The page is `mlock`ed (best effort) so it does
/// not reach swap, and the bytes are zeroised when dropped. It has no
/// readable `Debug` representation.
pub struct LockedKey {
    bytes: Box<[u8; KEY_LEN]>,
    locked: bool,
}

impl LockedKey {
    pub(crate) fn from_bytes(mut src: [u8; KEY_LEN]) -> Self {
        let mut bytes = Box::new([0u8; KEY_LEN]);
        bytes.copy_from_slice(&src);
        src.zeroize();
        let locked = mlock(bytes.as_ptr(), KEY_LEN);
        if !locked {
            tracing::warn!("could not lock key memory; it may be swapped to disk");
        }
        Self { bytes, locked }
    }

    pub(crate) fn random() -> Self {
        let mut b = [0u8; KEY_LEN];
        getrandom::fill(&mut b).expect("operating system random generator unavailable");
        Self::from_bytes(b)
    }

    /// Raw key bytes. Callers must not copy them into unprotected memory
    /// for longer than strictly needed.
    pub fn expose(&self) -> &[u8; KEY_LEN] {
        &self.bytes
    }
}

impl Drop for LockedKey {
    fn drop(&mut self) {
        self.bytes.zeroize();
        if self.locked {
            munlock(self.bytes.as_ptr(), KEY_LEN);
        }
    }
}

impl std::fmt::Debug for LockedKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LockedKey([REDACTED])")
    }
}

#[allow(unsafe_code)]
fn mlock(ptr: *const u8, len: usize) -> bool {
    // SAFETY: `ptr` points to `len` bytes owned by a live Box; mlock only
    // changes paging behaviour and does not access the memory.
    unsafe { libc::mlock(ptr.cast(), len) == 0 }
}

#[allow(unsafe_code)]
fn munlock(ptr: *const u8, len: usize) {
    // SAFETY: same region previously passed to mlock, still owned.
    unsafe {
        libc::munlock(ptr.cast(), len);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_is_redacted() {
        let k = LockedKey::random();
        assert_eq!(format!("{k:?}"), "LockedKey([REDACTED])");
    }

    #[test]
    fn random_keys_differ() {
        assert_ne!(LockedKey::random().expose(), LockedKey::random().expose());
    }
}
