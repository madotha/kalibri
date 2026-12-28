//! Kalibri cryptography: sealing single values (XChaCha20-Poly1305), sub-keys
//! (HKDF-SHA-256) and the keyed hash (HMAC-SHA-256).
//!
//! Every class A value (`concept/security-and-privacy.md` 1) goes through this
//! crate. Since M0.11 these are the second factors of the accounts, under
//! `SECRET_KEY`; since M1.1 the field encryption of the inventory (data key,
//! key slots, recovery code, sub-keys) is in [`field`], built on the same
//! primitives.
//!
//! - [`seal`] and [`open`]: a stored value is a format version byte, a random
//!   24-byte nonce, the ciphertext and the 16-byte tag. The associated data
//!   (`place`) names the row and the purpose: a value copied to another row or
//!   column does not decrypt.
//! - [`derive_key`]: one key per purpose from a master key and a label, so no
//!   key ever serves two purposes.
//! - [`keyed_hash`]: what is stored for a value that is only ever compared
//!   (recovery codes, later the exact-match index of serial numbers). A dump
//!   without the key does not allow guessing the values offline.
//!
//! Nothing here logs, and no function returns an error that could carry a
//! value: a failed [`open`] is `None`.

pub mod field;

pub use field::{DataKey, FieldKeys, Place, RecoveryCode};
pub use zeroize::Zeroizing;

use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, KeyInit, Payload},
};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::Sha256;

/// Length of every key in this crate.
pub const KEY_BYTES: usize = 32;
/// The first byte of a sealed value.
const FORMAT_V1: u8 = 1;
const NONCE_BYTES: usize = 24;
const TAG_BYTES: usize = 16;

/// A key of this crate: 32 bytes.
pub type Key = [u8; KEY_BYTES];

/// How many bytes [`seal`] adds to a value.
pub const SEAL_OVERHEAD: usize = 1 + NONCE_BYTES + TAG_BYTES;

/// Encrypts `value` for storage. `place` (associated data, not secret) must be
/// given again to [`open`] it.
#[must_use]
pub fn seal(key: &Key, place: &[u8], value: &[u8]) -> Vec<u8> {
    let cipher = XChaCha20Poly1305::new_from_slice(key).expect("32-byte key");
    let mut nonce = [0u8; NONCE_BYTES];
    rand::fill(&mut nonce);
    let sealed = cipher
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: value,
                aad: place,
            },
        )
        .expect("encryption with a valid key does not fail");
    let mut stored = Vec::with_capacity(SEAL_OVERHEAD + value.len());
    stored.push(FORMAT_V1);
    stored.extend_from_slice(&nonce);
    stored.extend_from_slice(&sealed);
    stored
}

/// Decrypts a value from [`seal`]. `None`: another key, another place, an
/// unknown format version, or damaged data.
#[must_use]
pub fn open(key: &Key, place: &[u8], stored: &[u8]) -> Option<Vec<u8>> {
    let (&FORMAT_V1, rest) = stored.split_first()? else {
        return None;
    };
    let (nonce, sealed) = rest.split_at_checked(NONCE_BYTES)?;
    let nonce: [u8; NONCE_BYTES] = nonce.try_into().ok()?;
    XChaCha20Poly1305::new_from_slice(key)
        .ok()?
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: sealed,
                aad: place,
            },
        )
        .ok()
}

/// A sub-key for one purpose (HKDF-SHA-256 without salt, `label` as info).
#[must_use]
pub fn derive_key(master: &Key, label: &[u8]) -> Key {
    let mut key = [0u8; KEY_BYTES];
    Hkdf::<Sha256>::new(None, master)
        .expand(label, &mut key)
        .expect("32 bytes is a valid HKDF-SHA-256 output length");
    key
}

/// HMAC-SHA-256 under `key` over the parts, each prefixed with its length, so
/// two different lists of parts never give the same message.
#[must_use]
pub fn keyed_hash(key: &Key, parts: &[&[u8]]) -> [u8; 32] {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes keys of any length");
    for part in parts {
        let length = u64::try_from(part.len()).expect("a length fits 64 bits");
        mac.update(&length.to_be_bytes());
        mac.update(part);
    }
    mac.finalize().into_bytes().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: Key = *b"kalibri-TEST-only-not-a-real-key";

    #[test]
    fn sealed_values_open_only_with_key_and_place() {
        let stored = seal(&KEY, b"totp:user-1", b"secret value");
        assert_eq!(stored.len(), SEAL_OVERHEAD + 12);
        assert_eq!(stored[0], 1);
        // A new nonce every time.
        assert_ne!(stored, seal(&KEY, b"totp:user-1", b"secret value"));
        assert_eq!(
            open(&KEY, b"totp:user-1", &stored).as_deref(),
            Some(&b"secret value"[..])
        );
        // Another place, another key, a flipped bit, cut short, another format.
        assert!(open(&KEY, b"totp:user-2", &stored).is_none());
        assert!(open(&[7; 32], b"totp:user-1", &stored).is_none());
        let mut damaged = stored.clone();
        damaged[30] ^= 1;
        assert!(open(&KEY, b"totp:user-1", &damaged).is_none());
        assert!(open(&KEY, b"totp:user-1", &stored[..10]).is_none());
        let mut future = stored.clone();
        future[0] = 2;
        assert!(open(&KEY, b"totp:user-1", &future).is_none());
        assert!(open(&KEY, b"totp:user-1", &[]).is_none());
    }

    #[test]
    fn sub_keys_differ_per_label_and_master() {
        let a = derive_key(&KEY, b"label-a");
        assert_eq!(a, derive_key(&KEY, b"label-a"));
        assert_ne!(a, derive_key(&KEY, b"label-b"));
        assert_ne!(a, derive_key(&[7; 32], b"label-a"));
        assert_ne!(a, KEY);
    }

    #[test]
    fn keyed_hashes_depend_on_key_and_every_part() {
        let a = keyed_hash(&KEY, &[b"user", b"code"]);
        assert_eq!(a, keyed_hash(&KEY, &[b"user", b"code"]));
        assert_ne!(a, keyed_hash(&[7; 32], &[b"user", b"code"]));
        assert_ne!(a, keyed_hash(&KEY, &[b"user", b"codf"]));
        // The parts are framed: moving a byte from one to the other changes it.
        assert_ne!(a, keyed_hash(&KEY, &[b"userc", b"ode"]));
    }
}
