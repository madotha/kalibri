//! TOTP (RFC 6238) as second factor, and its recovery codes. Ported from Gefuel.
//!
//! - SHA-1, 6 digits, 30-second steps, one step of tolerance either way,
//!   160-bit secrets: what every authenticator app understands.
//! - The secret is class A: sealed with a key derived from `SECRET_KEY`
//!   (XChaCha20-Poly1305 through the `kalibri-crypto` crate, a random nonce per
//!   encryption, the user ID as associated data, so a ciphertext copied to
//!   another user's row does not decrypt), behind a one-byte format version.
//!   It leaves the server once, in the answer to the set-up, and is never
//!   logged.
//! - A time step that was accepted once is never accepted again
//!   (`last_used_step`), so an observed code cannot be replayed.
//! - 10 recovery codes of 60 random bits each, shown once and stored as
//!   HMAC-SHA-256 of the user ID and the code, under another key derived from
//!   `SECRET_KEY`: a database dump alone does not allow guessing them offline.
//!   Each works once in place of a TOTP code.
//! - The clock is part of the state ([`TotpClock`]), so the tests set the time
//!   instead of waiting for it.

use std::{
    fmt::Write as _,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use kalibri_crypto::{Key, derive_key, keyed_hash, open, seal};
use qrcodegen::{QrCode, QrCodeEcc};
use subtle::ConstantTimeEq;
use totp_rs::{Algorithm, Builder, Totp};
use uuid::Uuid;

use crate::secret::Secret;

/// Length of a TOTP secret (160 bits, as RFC 4226 recommends).
pub const SECRET_BYTES: usize = 20;
/// Seconds per time step.
pub const STEP_SECONDS: u64 = 30;
/// Steps accepted before and after the current one (clock drift, typing time).
pub const SKEW_STEPS: u64 = 1;
/// Digits per code.
pub const DIGITS: usize = 6;
/// Recovery codes per enrolment.
pub const RECOVERY_CODES: usize = 10;
/// Characters per recovery code (5 bits each: 60 bits).
pub const RECOVERY_CODE_CHARS: usize = 12;
/// After this many wrong codes since the last accepted second factor, TOTP
/// codes are refused (no pause is permanent, this is): only a recovery code
/// or `kalibri admin reset-totp` opens it again.
pub const LOCK_AFTER_FAILED_CODES: i32 = 100;

/// HKDF labels of the two sub-keys of `SECRET_KEY`.
const SECRET_KEY_LABEL: &[u8] = b"kalibri-totp-secret-v1";
const RECOVERY_KEY_LABEL: &[u8] = b"kalibri-recovery-code-v1";
/// Crockford's base 32 alphabet in lower case: no i, l, o, u, so codes read
/// aloud or copied by hand are not mistaken.
const RECOVERY_ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// The time the code checks go by: the system clock, or a manual one in tests.
#[derive(Debug, Clone, Default)]
pub struct TotpClock(Option<Arc<AtomicU64>>);

impl TotpClock {
    /// The system clock.
    #[must_use]
    pub fn system() -> Self {
        Self(None)
    }

    /// A clock that stands at `unix_seconds` until [`TotpClock::advance`] moves it.
    #[must_use]
    pub fn manual(unix_seconds: u64) -> Self {
        Self(Some(Arc::new(AtomicU64::new(unix_seconds))))
    }

    /// Moves a manual clock on; the system clock cannot be moved.
    pub fn advance(&self, seconds: u64) {
        if let Some(now) = &self.0 {
            now.fetch_add(seconds, Ordering::SeqCst);
        }
    }

    /// The current Unix time in seconds.
    #[must_use]
    pub fn now_unix(&self) -> u64 {
        match &self.0 {
            Some(now) => now.load(Ordering::SeqCst),
            None => std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs()),
        }
    }

    /// The current time step.
    #[must_use]
    pub fn step(&self) -> u64 {
        step_of(self.now_unix())
    }
}

/// A new random secret.
#[must_use]
pub fn new_secret() -> Secret<Vec<u8>> {
    let mut bytes = vec![0u8; SECRET_BYTES];
    rand::fill(&mut bytes[..]);
    Secret::new(bytes)
}

/// Where a user's secret is stored, as associated data: it opens only there.
fn place(user_id: Uuid) -> Vec<u8> {
    let mut place = b"totp_credentials.secret_enc:".to_vec();
    place.extend_from_slice(user_id.as_bytes());
    place
}

/// Encrypts a secret for storage: format version, nonce, ciphertext and tag.
#[must_use]
pub fn encrypt(secret_key: &Key, user_id: Uuid, secret: &Secret<Vec<u8>>) -> Vec<u8> {
    let key = derive_key(secret_key, SECRET_KEY_LABEL);
    seal(&key, &place(user_id), secret.expose())
}

/// Decrypts a stored secret. `None`: wrong key (`SECRET_KEY` was changed),
/// another user's row, an unknown format, or damaged data.
#[must_use]
pub fn decrypt(secret_key: &Key, user_id: Uuid, stored: &[u8]) -> Option<Secret<Vec<u8>>> {
    let key = derive_key(secret_key, SECRET_KEY_LABEL);
    open(&key, &place(user_id), stored).map(Secret::new)
}

fn totp(secret: &[u8]) -> Totp {
    Builder::new()
        .with_algorithm(Algorithm::SHA1)
        .with_digits(6)
        .with_skew(1)
        .with_step_duration(STEP_SECONDS)
        .with_secret(secret.to_vec())
        .build()
        .expect("a 160-bit secret with the RFC parameters is valid")
}

/// The time step of a Unix time.
#[must_use]
pub fn step_of(unix_seconds: u64) -> u64 {
    unix_seconds / STEP_SECONDS
}

/// The code for one time step, as an authenticator app computes it (the tests
/// compute codes this way).
#[must_use]
pub fn code_for_step(secret: &[u8], step: u64) -> String {
    totp(secret).generate(step * STEP_SECONDS).to_string()
}

/// The code for one time step from the secret in base 32 as the set-up shows
/// it; `None` when it is not base 32.
#[must_use]
pub fn code_for_base32(secret_base32: &str, step: u64) -> Option<String> {
    Some(code_for_step(&base32_decode(secret_base32)?, step))
}

/// RFC 4648 base 32 without padding (upper case, as the set-up shows it).
fn base32_decode(text: &str) -> Option<Vec<u8>> {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut bytes = Vec::with_capacity(text.len() * 5 / 8);
    let (mut buffer, mut bits) = (0_u32, 0_u32);
    for symbol in text.bytes() {
        let value = ALPHABET.iter().position(|&a| a == symbol)?;
        buffer = (buffer << 5) | u32::try_from(value).ok()?;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push(u8::try_from((buffer >> bits) & 0xff).ok()?);
        }
    }
    Some(bytes)
}

/// The step whose code `code` is, within one step of `now_step`, and later than
/// `last_used_step` (a step accepted once never counts again). `None`: wrong,
/// too old, or replayed. Compares in constant time.
#[must_use]
pub fn matching_step(
    secret: &[u8],
    code: &str,
    now_step: u64,
    last_used_step: Option<u64>,
) -> Option<u64> {
    if code.len() != DIGITS || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let generator = totp(secret);
    let mut found = None;
    // Every candidate is computed and compared, so the time does not tell which matched.
    for step in now_step.saturating_sub(SKEW_STEPS)..=now_step + SKEW_STEPS {
        let expected = generator.generate(step * STEP_SECONDS).to_string();
        let equal: bool = expected.as_bytes().ct_eq(code.as_bytes()).into();
        let fresh = last_used_step.is_none_or(|last| step > last);
        if equal && fresh && found.is_none() {
            found = Some(step);
        }
    }
    found
}

/// What the user typed into the code field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Code {
    /// Six digits from the authenticator app.
    Totp(String),
    /// A recovery code in normal form (12 characters of the alphabet).
    Recovery(String),
    /// Neither: always wrong.
    Malformed,
}

/// Reads a typed code. Spaces and hyphens are ignored; recovery codes are not
/// case-sensitive, and `i`, `l`, `o` count as `1`, `1`, `0`.
#[must_use]
pub fn parse_code(typed: &str) -> Code {
    let compact: String = typed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if compact.len() == DIGITS && compact.bytes().all(|b| b.is_ascii_digit()) {
        return Code::Totp(compact);
    }
    let normal: Option<String> = compact
        .chars()
        .map(|c| match c.to_ascii_lowercase() {
            'i' | 'l' => Some('1'),
            'o' => Some('0'),
            c if u8::try_from(c).is_ok_and(|b| RECOVERY_ALPHABET.contains(&b)) => Some(c),
            _ => None,
        })
        .collect();
    match normal {
        Some(code) if code.len() == RECOVERY_CODE_CHARS => Code::Recovery(code),
        _ => Code::Malformed,
    }
}

/// New recovery codes as shown to the user (`xxxx-xxxx-xxxx`).
#[must_use]
pub fn new_recovery_codes() -> Vec<Secret<String>> {
    (0..RECOVERY_CODES)
        .map(|_| {
            let mut bytes = [0u8; RECOVERY_CODE_CHARS];
            rand::fill(&mut bytes);
            // 256 is a multiple of 32: every character is equally likely.
            let chars: Vec<char> = bytes
                .iter()
                .map(|b| char::from(RECOVERY_ALPHABET[usize::from(b & 31)]))
                .collect();
            let groups: Vec<String> = chars.chunks(4).map(|g| g.iter().collect()).collect();
            Secret::new(groups.join("-"))
        })
        .collect()
}

/// What is stored for a recovery code (in normal form, see [`parse_code`]):
/// HMAC-SHA-256 under the recovery key. The user ID is part of the message,
/// so equal codes of two users differ.
#[must_use]
pub fn recovery_hash(secret_key: &Key, user_id: Uuid, normal: &str) -> Vec<u8> {
    let key = derive_key(secret_key, RECOVERY_KEY_LABEL);
    keyed_hash(&key, &[user_id.as_bytes(), normal.as_bytes()]).to_vec()
}

/// The secret in base 32 (RFC 4648, no padding), as authenticator apps take it
/// when typed in.
#[must_use]
pub fn secret_base32(secret: &[u8]) -> String {
    totp(secret).secret().to_base32()
}

/// Characters that stay as they are in an `otpauth://` URI.
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// The Key URI an authenticator app reads (from the QR code or a tap on the
/// link): `otpauth://totp/<issuer>:<account>?secret=...&issuer=...`. A colon
/// in the issuer would split the label, so it is dropped.
#[must_use]
pub fn otpauth_uri(issuer: &str, account: &str, secret: &[u8]) -> String {
    let issuer = issuer.replace(':', "");
    let issuer = issuer.trim();
    let issuer = percent_encode(if issuer.is_empty() { "Kalibri" } else { issuer });
    let account = percent_encode(&account.replace(':', ""));
    format!(
        "otpauth://totp/{issuer}:{account}?secret={}&issuer={issuer}&algorithm=SHA1&digits={DIGITS}&period={STEP_SECONDS}",
        secret_base32(secret)
    )
}

/// The QR code of `text` as rows of `0` (light) and `1` (dark), without the
/// quiet zone. The app draws it itself; no image service, no inline markup.
#[must_use]
pub fn qr_rows(text: &str) -> Vec<String> {
    let Ok(code) = QrCode::encode_text(text, QrCodeEcc::Medium) else {
        return Vec::new();
    };
    let size = code.size();
    (0..size)
        .map(|y| {
            (0..size)
                .map(|x| if code.get_module(x, y) { '1' } else { '0' })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: Key = *b"kalibri-TEST-only-not-a-real-key";

    /// RFC 6238, appendix B: the SHA-1 secret is the ASCII digits 1 to 0, twice.
    #[test]
    fn rfc_6238_test_vectors() {
        let secret = b"12345678901234567890";
        // (Unix time, 8-digit code); six digits are its last six.
        for (time, code) in [
            (59, "94287082"),
            (1_111_111_109, "07081804"),
            (1_234_567_890, "89005924"),
            (2_000_000_000, "69279037"),
        ] {
            assert_eq!(code_for_step(secret, step_of(time)), code[2..]);
        }
    }

    #[test]
    fn a_step_is_accepted_once_and_only_near_now() {
        let secret = new_secret();
        let secret = secret.expose();
        let now = 1_000_000;
        let code = code_for_step(secret, now);
        assert_eq!(matching_step(secret, &code, now, None), Some(now));
        // Replay: the same step after it was used.
        assert_eq!(matching_step(secret, &code, now, Some(now)), None);
        // One step of clock skew either way, not two.
        let before = code_for_step(secret, now - 1);
        let after = code_for_step(secret, now + 1);
        assert_eq!(matching_step(secret, &before, now, None), Some(now - 1));
        assert_eq!(matching_step(secret, &after, now, None), Some(now + 1));
        let far_ahead = code_for_step(secret, now + 2);
        if far_ahead != code && far_ahead != after && far_ahead != before {
            assert_eq!(matching_step(secret, &far_ahead, now, None), None);
        }
        let far_behind = code_for_step(secret, now - 2);
        if far_behind != code && far_behind != after && far_behind != before {
            assert_eq!(matching_step(secret, &far_behind, now, None), None);
        }
        // An older step after a newer one was used: refused.
        assert_eq!(matching_step(secret, &before, now, Some(now)), None);
        // The next step after the used one still counts.
        assert_eq!(matching_step(secret, &after, now, Some(now)), Some(now + 1));
        // Wrong shapes.
        assert_eq!(matching_step(secret, "12345", now, None), None);
        assert_eq!(matching_step(secret, "1234567", now, None), None);
        assert_eq!(matching_step(secret, "abcdef", now, None), None);
        // At the start of time there is no step before.
        let first = code_for_step(secret, 0);
        assert_eq!(matching_step(secret, &first, 0, None), Some(0));
    }

    #[test]
    fn the_manual_clock_moves_only_when_told() {
        let clock = TotpClock::manual(1_000_000 * STEP_SECONDS);
        assert_eq!(clock.step(), 1_000_000);
        clock.advance(STEP_SECONDS);
        assert_eq!(clock.step(), 1_000_001);
        let system = TotpClock::system();
        assert!(system.now_unix() > 1_700_000_000);
    }

    #[test]
    fn secrets_are_encrypted_per_user() {
        let user = Uuid::now_v7();
        let other = Uuid::now_v7();
        let secret = new_secret();
        let stored = encrypt(&KEY, user, &secret);
        assert_eq!(stored.len(), kalibri_crypto::SEAL_OVERHEAD + SECRET_BYTES);
        assert_ne!(stored, encrypt(&KEY, user, &secret));
        assert_eq!(
            decrypt(&KEY, user, &stored).unwrap().expose(),
            secret.expose()
        );
        // Another user's row, another key: nothing.
        assert!(decrypt(&KEY, other, &stored).is_none());
        assert!(decrypt(&[7; 32], user, &stored).is_none());
        // Not sealed with SECRET_KEY itself, but with its sub-key.
        assert!(kalibri_crypto::open(&KEY, &place(user), &stored).is_none());
    }

    #[test]
    fn typed_codes_are_read_leniently() {
        assert_eq!(parse_code(" 123 456 "), Code::Totp("123456".into()));
        let code = &new_recovery_codes()[0];
        let shown = code.expose();
        assert_eq!(shown.len(), 14);
        let Code::Recovery(normal) = parse_code(shown) else {
            panic!("a recovery code")
        };
        assert_eq!(normal, shown.replace('-', ""));
        assert_eq!(
            parse_code(&shown.to_uppercase()),
            Code::Recovery(normal.clone())
        );
        assert_eq!(
            parse_code("abcd-efgh-jk1O"),
            Code::Recovery("abcdefghjk10".into())
        );
        assert_eq!(parse_code("abcd-efgh-jku0"), Code::Malformed);
        assert_eq!(parse_code("12345"), Code::Malformed);
        assert_eq!(parse_code("äbcd-efgh-jk10"), Code::Malformed);
        assert_eq!(parse_code(""), Code::Malformed);
    }

    #[test]
    fn recovery_codes_are_random_and_hashed_per_user() {
        let codes = new_recovery_codes();
        assert_eq!(codes.len(), RECOVERY_CODES);
        let mut unique: Vec<&String> = codes.iter().map(Secret::expose).collect();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), RECOVERY_CODES);
        let user = Uuid::now_v7();
        let a = recovery_hash(&KEY, user, "abcdefghjk10");
        assert_eq!(a.len(), 32);
        assert_eq!(a, recovery_hash(&KEY, user, "abcdefghjk10"));
        assert_ne!(a, recovery_hash(&KEY, Uuid::now_v7(), "abcdefghjk10"));
        assert_ne!(a, recovery_hash(&KEY, user, "abcdefghjk11"));
        // Another SECRET_KEY, another hash: a dump without the key does not help.
        assert_ne!(a, recovery_hash(&[7; 32], user, "abcdefghjk10"));
    }

    #[test]
    fn the_key_uri_names_issuer_and_account() {
        let secret = b"12345678901234567890";
        // The RFC 6238 test secret in base 32.
        let base32 = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"; // repo-check: allow (RFC test vector)
        assert_eq!(secret_base32(secret), base32);
        assert_eq!(
            code_for_base32(base32, 42).as_deref(),
            Some(code_for_step(secret, 42).as_str())
        );
        assert!(code_for_base32("not base 32!", 42).is_none());
        assert_eq!(
            otpauth_uri("Schiessen: Muster", "alice", secret),
            format!(
                "otpauth://totp/Schiessen%20Muster:alice?secret={base32}\
                 &issuer=Schiessen%20Muster&algorithm=SHA1&digits=6&period=30"
            )
        );
        assert!(otpauth_uri(" : ", "bob", secret).starts_with("otpauth://totp/Kalibri:bob?"));
    }

    #[test]
    fn the_qr_code_is_square_and_binary() {
        let rows = qr_rows("otpauth://totp/Kalibri:alice?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"); // repo-check: allow (RFC test vector)
        assert!(rows.len() >= 21);
        assert!(rows.iter().all(|row| row.len() == rows.len()));
        assert!(
            rows.iter()
                .all(|row| row.bytes().all(|b| b == b'0' || b == b'1'))
        );
        // The finder pattern in the top left corner.
        assert_eq!(&rows[0][..7], "1111111");
        assert_eq!(&rows[1][..7], "1000001");
    }
}
