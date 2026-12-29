//! The field encryption of the inventory (`concept/security-and-privacy.md`
//! 3.2): the data key, the two key slots that hold it wrapped, the recovery
//! code of the kit, and the sub-keys for class A columns.
//!
//! - [`DataKey`]: 32 random bytes, made once per instance, never stored in
//!   clear. It lives in a buffer that is wiped when dropped.
//! - Key slots: the data key sealed under a wrapping key, one slot per way to
//!   open it. `file`: the key file (`secrets/data_key` or `DATA_KEY`, 32
//!   bytes). `recovery`: the [`RecoveryCode`] of the kit (160 random bits).
//!   Both secrets are random and long, so the wrapping key is derived with
//!   HKDF-SHA-256, no password hash. Changing a slot re-wraps the same data
//!   key: the stored values stay as they are.
//! - [`FieldKeys`]: `field-v1` (HKDF of the data key) seals a value with the
//!   [`Place`] as associated data, so a value moved to another row, column,
//!   table or inventory does not open; `index-v1` keys the exact-match hash
//!   of serial numbers ([`FieldKeys::serial_index`]).
//!
//! Nothing here prints a key: `Debug` is redacted, there is no `Display`.

use std::fmt;

use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::{KEY_BYTES, Key, derive_key, keyed_hash, open, seal};

/// The label of the HKDF sub-key that seals class A values.
const FIELD_LABEL: &[u8] = b"field-v1";
/// The label of the HKDF sub-key of the exact-match hashes.
const INDEX_LABEL: &[u8] = b"index-v1";
/// The first part of the associated data of a field value.
const FIELD_CONTEXT: &[u8] = b"kalibri field v1";

/// Length of a wrapped data key: format byte, nonce, the 32-byte key, tag.
pub const WRAPPED_KEY_BYTES: usize = crate::SEAL_OVERHEAD + KEY_BYTES;

/// The data key. Not `Clone`: there is one copy, wiped when dropped.
pub struct DataKey(Zeroizing<Key>);

impl DataKey {
    /// A new random data key (the first start, or a lost key replaced).
    #[must_use]
    pub fn generate() -> Self {
        let mut key = Zeroizing::new([0_u8; KEY_BYTES]);
        rand::fill(&mut key[..]);
        Self(key)
    }

    /// The sub-keys for class A columns.
    #[must_use]
    pub fn field_keys(&self) -> FieldKeys {
        FieldKeys {
            field: Zeroizing::new(derive_key(&self.0, FIELD_LABEL)),
            index: Zeroizing::new(derive_key(&self.0, INDEX_LABEL)),
        }
    }

    fn from_opened(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != KEY_BYTES {
            return None;
        }
        let mut key = Zeroizing::new([0_u8; KEY_BYTES]);
        key.copy_from_slice(bytes);
        Some(Self(key))
    }
}

impl fmt::Debug for DataKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DataKey([redacted])")
    }
}

/// The ways to open the data key; one slot each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotKind {
    /// Wrapped with the key file (`secrets/data_key` or `DATA_KEY`).
    File,
    /// Wrapped with the recovery code of the kit.
    Recovery,
}

impl SlotKind {
    /// The value of `key_slots.kind`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Recovery => "recovery",
        }
    }

    /// HKDF info and associated data: a slot of one kind never opens as the other.
    fn label(self) -> &'static [u8] {
        match self {
            Self::File => b"kalibri key slot v1: file",
            Self::Recovery => b"kalibri key slot v1: recovery",
        }
    }
}

fn wrapping_key(kind: SlotKind, secret: &[u8]) -> Zeroizing<Key> {
    let mut key = Zeroizing::new([0_u8; KEY_BYTES]);
    Hkdf::<Sha256>::new(None, secret)
        .expand(kind.label(), &mut key[..])
        .expect("32 bytes is a valid HKDF-SHA-256 output length");
    key
}

fn wrap(data_key: &DataKey, kind: SlotKind, secret: &[u8]) -> Vec<u8> {
    seal(&wrapping_key(kind, secret), kind.label(), &data_key.0[..])
}

fn unwrap(wrapped: &[u8], kind: SlotKind, secret: &[u8]) -> Option<DataKey> {
    let opened = Zeroizing::new(open(&wrapping_key(kind, secret), kind.label(), wrapped)?);
    DataKey::from_opened(&opened)
}

/// The `file` slot: the data key wrapped with the key file's 32 bytes.
#[must_use]
pub fn wrap_with_key_file(data_key: &DataKey, key_file: &Key) -> Vec<u8> {
    wrap(data_key, SlotKind::File, key_file)
}

/// Opens the `file` slot. `None`: another key file, or a damaged slot.
#[must_use]
pub fn unwrap_with_key_file(wrapped: &[u8], key_file: &Key) -> Option<DataKey> {
    unwrap(wrapped, SlotKind::File, key_file)
}

/// The `recovery` slot: the data key wrapped with the recovery code.
#[must_use]
pub fn wrap_with_recovery_code(data_key: &DataKey, code: &RecoveryCode) -> Vec<u8> {
    wrap(data_key, SlotKind::Recovery, &code.0[..])
}

/// Opens the `recovery` slot. `None`: another code, or a damaged slot.
#[must_use]
pub fn unwrap_with_recovery_code(wrapped: &[u8], code: &RecoveryCode) -> Option<DataKey> {
    unwrap(wrapped, SlotKind::Recovery, &code.0[..])
}

/// Random bytes of a recovery code: 160 bits, 32 Crockford base32 characters.
pub const RECOVERY_CODE_BYTES: usize = 20;
const RECOVERY_CODE_CHARS: usize = RECOVERY_CODE_BYTES * 8 / 5;
/// Crockford's base32: no I, L, O or U.
const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// The recovery code of the kit: shown and downloaded once, never stored in
/// clear (only the slot it wraps). Written as 8 groups of 4 characters.
pub struct RecoveryCode(Zeroizing<[u8; RECOVERY_CODE_BYTES]>);

impl RecoveryCode {
    #[must_use]
    pub fn generate() -> Self {
        let mut bytes = Zeroizing::new([0_u8; RECOVERY_CODE_BYTES]);
        rand::fill(&mut bytes[..]);
        Self(bytes)
    }

    /// Reads a typed code: case does not matter, spaces and dashes are
    /// ignored, `O` counts as `0`, `I` and `L` as `1`. `None`: not 32 valid
    /// characters.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut bytes = Zeroizing::new([0_u8; RECOVERY_CODE_BYTES]);
        let mut buffer: u64 = 0;
        let mut bits = 0_u32;
        let mut chars = 0_usize;
        let mut out = 0_usize;
        for c in text.chars() {
            if c.is_whitespace() || c == '-' {
                continue;
            }
            let value = match c.to_ascii_uppercase() {
                'O' => 0,
                'I' | 'L' => 1,
                upper => CROCKFORD
                    .iter()
                    .position(|&symbol| char::from(symbol) == upper)?,
            };
            chars += 1;
            if chars > RECOVERY_CODE_CHARS {
                return None;
            }
            buffer = (buffer << 5) | u64::try_from(value).expect("below 32");
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                bytes[out] = u8::try_from((buffer >> bits) & 0xff).expect("masked to a byte");
                out += 1;
            }
        }
        (chars == RECOVERY_CODE_CHARS).then(|| Self(bytes))
    }

    /// The code as written in the kit, e.g. `ABCD-EFGH-…` (8 groups of 4).
    #[must_use]
    pub fn to_text(&self) -> Zeroizing<String> {
        let mut text = Zeroizing::new(String::with_capacity(RECOVERY_CODE_CHARS + 7));
        let mut buffer: u64 = 0;
        let mut bits = 0_u32;
        let mut written = 0_usize;
        for &byte in self.0.iter() {
            buffer = (buffer << 8) | u64::from(byte);
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                let index = usize::try_from((buffer >> bits) & 0x1f).expect("below 32");
                if written > 0 && written.is_multiple_of(4) {
                    text.push('-');
                }
                text.push(char::from(CROCKFORD[index]));
                written += 1;
            }
        }
        text
    }
}

impl fmt::Debug for RecoveryCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryCode([redacted])")
    }
}

/// Where a class A value is stored: table, column, row ID and inventory ID
/// (UUIDs as their 16 bytes). Bound to the value as associated data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place<'a> {
    pub table: &'a str,
    pub column: &'a str,
    pub row: [u8; 16],
    pub inventory: [u8; 16],
}

impl Place<'_> {
    /// Each part prefixed with its length, so two places never give the same bytes.
    fn associated_data(&self) -> Vec<u8> {
        let mut data = Vec::new();
        for part in [
            FIELD_CONTEXT,
            self.table.as_bytes(),
            self.column.as_bytes(),
            &self.row,
            &self.inventory,
        ] {
            let length = u64::try_from(part.len()).expect("a length fits 64 bits");
            data.extend_from_slice(&length.to_be_bytes());
            data.extend_from_slice(part);
        }
        data
    }
}

/// The sub-keys of the data key for class A columns; wiped when dropped.
pub struct FieldKeys {
    field: Zeroizing<Key>,
    index: Zeroizing<Key>,
}

impl FieldKeys {
    /// Seals a class A value for its place. The stored value is the format
    /// byte, a random nonce, the ciphertext and the tag.
    #[must_use]
    pub fn encrypt(&self, place: &Place<'_>, value: &str) -> Vec<u8> {
        seal(&self.field, &place.associated_data(), value.as_bytes())
    }

    /// Opens a value from [`FieldKeys::encrypt`]. `None` ("nicht
    /// entschlüsselbar"): another data key, another place, damaged data.
    #[must_use]
    pub fn decrypt(&self, place: &Place<'_>, stored: &[u8]) -> Option<Zeroizing<String>> {
        let opened = Zeroizing::new(open(&self.field, &place.associated_data(), stored)?);
        std::str::from_utf8(&opened)
            .ok()
            .map(|text| Zeroizing::new(text.to_owned()))
    }

    /// `serial_bidx`: HMAC-SHA-256 under `index-v1` over the normalised serial
    /// number ([`normalise_serial`]). It shows only that two numbers are
    /// equal. `None` when nothing is left after normalising.
    #[must_use]
    pub fn serial_index(&self, serial: &str) -> Option<[u8; 32]> {
        let normal = normalise_serial(serial);
        (!normal.is_empty()).then(|| keyed_hash(&self.index, &[b"serial", normal.as_bytes()]))
    }

    /// The fingerprint of a row of an imported file (`import_rows.fingerprint`): HMAC-SHA-256
    /// under `index-v1` over the row's parts, apart from the serial hash by its first part. A
    /// row may hold a serial number, so it is keyed like one: the database alone cannot be
    /// searched for a guessed row.
    #[must_use]
    pub fn row_fingerprint(&self, parts: &[&[u8]]) -> [u8; 32] {
        let mut all: Vec<&[u8]> = Vec::with_capacity(parts.len() + 1);
        all.push(b"import-row");
        all.extend_from_slice(parts);
        keyed_hash(&self.index, &all)
    }
}

impl fmt::Debug for FieldKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FieldKeys([redacted])")
    }
}

/// A serial number as compared: upper case, without white space and dashes
/// (`-` and the Unicode dashes and minus sign).
#[must_use]
pub fn normalise_serial(serial: &str) -> Zeroizing<String> {
    let mut normal = Zeroizing::new(String::with_capacity(serial.len()));
    for c in serial.chars() {
        if c.is_whitespace() || matches!(c, '-' | '\u{2010}'..='\u{2015}' | '\u{2212}') {
            continue;
        }
        normal.extend(c.to_uppercase());
    }
    normal
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_FILE: Key = *b"kalibri-TEST-key-file-not-a-key!";
    const OTHER_KEY_FILE: Key = *b"kalibri-TEST-other-key-file-123!";

    fn place(column: &str, row: u8) -> Place<'_> {
        Place {
            table: "items",
            column,
            row: [row; 16],
            inventory: [9; 16],
        }
    }

    /// The same data key, seen from outside: one opens what the other sealed.
    fn same_key(a: &DataKey, b: &DataKey) -> bool {
        let here = place("notes_enc", 1);
        let sealed = a.field_keys().encrypt(&here, "probe");
        b.field_keys()
            .decrypt(&here, &sealed)
            .as_deref()
            .map(String::as_str)
            == Some("probe")
    }

    #[test]
    fn a_value_round_trips_and_gets_a_new_nonce_each_time() {
        let keys = DataKey::generate().field_keys();
        let here = place("serial_number_enc", 1);
        for value in ["DEMO-0001", "", "Notiz mit Umlauten: äöü, und 🎯"] {
            let stored = keys.encrypt(&here, value);
            assert_eq!(stored[0], 1, "format version byte");
            assert_eq!(stored.len(), crate::SEAL_OVERHEAD + value.len());
            assert_ne!(stored, keys.encrypt(&here, value), "a new nonce each time");
            assert_eq!(
                keys.decrypt(&here, &stored).as_deref().map(String::as_str),
                Some(value)
            );
        }
    }

    #[test]
    fn a_tampered_value_does_not_open() {
        let keys = DataKey::generate().field_keys();
        let here = place("serial_number_enc", 1);
        let stored = keys.encrypt(&here, "DEMO-0001");
        // Every bit of every byte: version, nonce, ciphertext and tag.
        for byte in 0..stored.len() {
            for bit in 0..8 {
                let mut damaged = stored.clone();
                damaged[byte] ^= 1 << bit;
                assert!(
                    keys.decrypt(&here, &damaged).is_none(),
                    "byte {byte} bit {bit}"
                );
            }
        }
        for length in 0..stored.len() {
            assert!(
                keys.decrypt(&here, &stored[..length]).is_none(),
                "cut to {length}"
            );
        }
        let mut longer = stored.clone();
        longer.push(0);
        assert!(keys.decrypt(&here, &longer).is_none());
    }

    #[test]
    fn another_data_key_does_not_open_a_value() {
        let here = place("serial_number_enc", 1);
        let stored = DataKey::generate().field_keys().encrypt(&here, "DEMO-0001");
        assert!(
            DataKey::generate()
                .field_keys()
                .decrypt(&here, &stored)
                .is_none()
        );
    }

    #[test]
    fn a_value_moved_to_another_row_column_table_or_inventory_does_not_open() {
        let keys = DataKey::generate().field_keys();
        let here = place("serial_number_enc", 1);
        let stored = keys.encrypt(&here, "DEMO-0001");
        let elsewhere = [
            place("serial_number_enc", 2),
            place("notes_enc", 1),
            Place {
                table: "boxes",
                ..here
            },
            Place {
                inventory: [8; 16],
                ..here
            },
            // The parts are framed: moving a byte from one part to the next is another place.
            Place {
                table: "item",
                column: "sserial_number_enc",
                ..here
            },
        ];
        for other in elsewhere {
            assert!(keys.decrypt(&other, &stored).is_none(), "{other:?}");
        }
        assert!(keys.decrypt(&here, &stored).is_some());
    }

    #[test]
    fn sub_keys_are_neither_the_data_key_nor_each_other() {
        let data_key = DataKey::generate();
        let keys = data_key.field_keys();
        assert_ne!(*keys.field, *data_key.0);
        assert_ne!(*keys.index, *data_key.0);
        assert_ne!(*keys.field, *keys.index);
        // The labels of the concept.
        assert_eq!(*keys.field, derive_key(&data_key.0, b"field-v1"));
        assert_eq!(*keys.index, derive_key(&data_key.0, b"index-v1"));
    }

    #[test]
    fn the_key_file_slot_unwraps_and_rewraps() {
        let data_key = DataKey::generate();
        let wrapped = wrap_with_key_file(&data_key, &KEY_FILE);
        assert_eq!(wrapped.len(), WRAPPED_KEY_BYTES);
        let opened = unwrap_with_key_file(&wrapped, &KEY_FILE).unwrap();
        assert!(same_key(&data_key, &opened));
        assert!(unwrap_with_key_file(&wrapped, &OTHER_KEY_FILE).is_none());

        // A new key file: the same data key wrapped again; the values stay as they are.
        let here = place("notes_enc", 3);
        let stored = data_key.field_keys().encrypt(&here, "a private note");
        let rewrapped = wrap_with_key_file(&opened, &OTHER_KEY_FILE);
        let reopened = unwrap_with_key_file(&rewrapped, &OTHER_KEY_FILE).unwrap();
        assert!(unwrap_with_key_file(&rewrapped, &KEY_FILE).is_none());
        assert_eq!(
            reopened
                .field_keys()
                .decrypt(&here, &stored)
                .as_deref()
                .map(String::as_str),
            Some("a private note")
        );
    }

    #[test]
    fn the_recovery_slot_unwraps_with_its_code_only() {
        let data_key = DataKey::generate();
        let code = RecoveryCode::generate();
        let wrapped = wrap_with_recovery_code(&data_key, &code);
        assert_eq!(wrapped.len(), WRAPPED_KEY_BYTES);
        // As typed from paper: lower case, other grouping.
        let typed = code.to_text().to_lowercase().replace('-', " ");
        let opened = unwrap_with_recovery_code(&wrapped, &RecoveryCode::parse(&typed).unwrap());
        assert!(same_key(&data_key, &opened.unwrap()));
        assert!(unwrap_with_recovery_code(&wrapped, &RecoveryCode::generate()).is_none());

        // Restored from the recovery slot, the data key gets a new key-file slot.
        let file_slot = wrap_with_key_file(
            &unwrap_with_recovery_code(&wrapped, &code).unwrap(),
            &KEY_FILE,
        );
        assert!(same_key(
            &data_key,
            &unwrap_with_key_file(&file_slot, &KEY_FILE).unwrap()
        ));

        // A new kit replaces the slot: the old code no longer opens it.
        let new_code = RecoveryCode::generate();
        let replaced = wrap_with_recovery_code(&data_key, &new_code);
        assert!(unwrap_with_recovery_code(&replaced, &code).is_none());
        assert!(unwrap_with_recovery_code(&replaced, &new_code).is_some());
    }

    #[test]
    fn a_slot_never_opens_as_the_other_kind_or_when_damaged() {
        let data_key = DataKey::generate();
        // The same 20 bytes as key file prefix and as code still give other wrapping keys.
        let code = RecoveryCode::parse("00000000000000000000000000000000").unwrap();
        let recovery = wrap_with_recovery_code(&data_key, &code);
        let file = wrap_with_key_file(&data_key, &KEY_FILE);
        assert!(unwrap(&recovery, SlotKind::File, &code.0[..]).is_none());
        assert!(unwrap(&file, SlotKind::Recovery, &KEY_FILE).is_none());
        for byte in 0..file.len() {
            let mut damaged = file.clone();
            damaged[byte] ^= 0x80;
            assert!(
                unwrap_with_key_file(&damaged, &KEY_FILE).is_none(),
                "byte {byte}"
            );
        }
        // A sealed value of another length is no data key.
        let short = seal(
            &wrapping_key(SlotKind::File, &KEY_FILE),
            SlotKind::File.label(),
            &[1; 16],
        );
        assert!(unwrap_with_key_file(&short, &KEY_FILE).is_none());
    }

    #[test]
    fn recovery_codes_are_written_in_groups_and_read_back_leniently() {
        let code = RecoveryCode::generate();
        let text = code.to_text();
        assert_eq!(text.len(), 39);
        assert_eq!(text.split('-').count(), 8);
        assert!(text.split('-').all(|group| group.len() == 4));
        assert!(text.bytes().all(|c| c == b'-' || CROCKFORD.contains(&c)));
        assert_eq!(*RecoveryCode::parse(&text).unwrap().0, *code.0);
        assert_ne!(*RecoveryCode::generate().0, *code.0);

        let all_ones = RecoveryCode::parse("ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ").unwrap();
        assert_eq!(*all_ones.0, [0xff; RECOVERY_CODE_BYTES]);
        // O for 0, I and L for 1, any case, spaces.
        let one = RecoveryCode::parse("oooo oooo oooo oooo oooo oooo oooo oooi").unwrap();
        let mut expected = [0_u8; RECOVERY_CODE_BYTES];
        expected[RECOVERY_CODE_BYTES - 1] = 1;
        assert_eq!(*one.0, expected);
        assert_eq!(
            *RecoveryCode::parse("0000000000000000000000000000000L")
                .unwrap()
                .0,
            expected
        );
        assert_eq!(
            one.to_text().as_str(),
            "0000-0000-0000-0000-0000-0000-0000-0001"
        );

        for wrong in [
            "",
            "ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZ",
            "ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZZ",
            "UZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ",
            "ZZZZ_ZZZZ_ZZZZ_ZZZZ_ZZZZ_ZZZZ_ZZZZ_ZZZZ",
            "ÄZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ",
        ] {
            assert!(RecoveryCode::parse(wrong).is_none(), "{wrong:?}");
        }
    }

    #[test]
    fn serial_numbers_match_after_normalising_only_under_the_same_key() {
        let keys = DataKey::generate().field_keys();
        let a = keys.serial_index("demo-12 34").unwrap();
        assert_eq!(a, keys.serial_index("DEMO1234").unwrap());
        assert_eq!(a, keys.serial_index(" Demo\u{2013}12\u{00a0}34 ").unwrap());
        assert_ne!(a, keys.serial_index("DEMO1235").unwrap());
        assert_ne!(
            a,
            DataKey::generate()
                .field_keys()
                .serial_index("DEMO1234")
                .unwrap()
        );
        // Not the sealing key: the index is no HMAC under field-v1.
        assert_ne!(a, keyed_hash(&keys.field, &[b"serial", b"DEMO1234"]));
        assert!(keys.serial_index(" - ").is_none());
        assert_eq!(normalise_serial("ab-c d\u{2212}é").as_str(), "ABCDÉ");
    }

    #[test]
    fn a_row_fingerprint_is_keyed_and_apart_from_the_serial_index() {
        let keys = DataKey::generate().field_keys();
        let row = keys.row_fingerprint(&[b"items", b"model", b"DEMO1234"]);
        assert_eq!(
            row,
            keys.row_fingerprint(&[b"items", b"model", b"DEMO1234"])
        );
        assert_ne!(
            row,
            keys.row_fingerprint(&[b"items", b"model", b"DEMO1235"])
        );
        // The parts are length-prefixed: moving a boundary changes the hash.
        assert_ne!(
            row,
            keys.row_fingerprint(&[b"items", b"modelDEMO", b"1234"])
        );
        assert_ne!(
            row,
            DataKey::generate()
                .field_keys()
                .row_fingerprint(&[b"items", b"model", b"DEMO1234"])
        );
        // A serial number alone never gives its serial index.
        assert_ne!(
            keys.row_fingerprint(&[b"DEMO1234"]),
            keys.serial_index("DEMO1234").unwrap()
        );
    }

    #[test]
    fn nothing_prints_a_key() {
        let data_key = DataKey::generate();
        assert_eq!(format!("{data_key:?}"), "DataKey([redacted])");
        assert_eq!(
            format!("{:?}", data_key.field_keys()),
            "FieldKeys([redacted])"
        );
        assert_eq!(
            format!("{:?}", RecoveryCode::generate()),
            "RecoveryCode([redacted])"
        );
    }
}
