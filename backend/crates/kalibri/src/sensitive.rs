//! Class A values of the inventory on their way in and out (`concept/security-and-privacy.md`
//! 3.2, 4.3): every one is sealed with the data key, bound to its table, column, row ID and
//! inventory ID ([`Place`]), and revealed only by the `/sensitive` route of its row.
//!
//! [`DATA_KEY_COLUMNS`] lists every column sealed with the data key; `kalibri admin
//! rotate-data-key` encrypts exactly these again, and a test compares the list with the
//! schema (every `…_enc` column but the second factors', which are keyed from `SECRET_KEY`).
//!
//! Nothing here logs. The types that carry a value in clear print `[redacted]` for `Debug`.

use std::fmt;

use kalibri_crypto::{FieldKeys, Place, Zeroizing};
use serde::{Deserialize, Deserializer, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// A column sealed with the data key, and the column that holds its keyed hash, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Column {
    pub table: &'static str,
    pub column: &'static str,
    /// The exact-match hash kept next to it (`serial_bidx`).
    pub index: Option<&'static str>,
}

pub const ITEMS: &str = "items";
pub const SERIAL_NUMBER: Column = Column {
    table: ITEMS,
    column: "serial_number_enc",
    index: Some("serial_bidx"),
};
pub const NOTES: Column = Column {
    table: ITEMS,
    column: "notes_enc",
    index: None,
};
pub const LENDER: Column = Column {
    table: ITEMS,
    column: "lender_enc",
    index: None,
};
pub const DISPOSAL_BUYER: Column = Column {
    table: ITEMS,
    column: "disposal_buyer_enc",
    index: None,
};
pub const DISPOSAL_NOTE: Column = Column {
    table: ITEMS,
    column: "disposal_note_enc",
    index: None,
};

/// Every column sealed with the data key.
pub const DATA_KEY_COLUMNS: &[Column] =
    &[SERIAL_NUMBER, NOTES, LENDER, DISPOSAL_BUYER, DISPOSAL_NOTE];

impl Column {
    /// Where a value of this column in row `row` of inventory `inventory` is stored.
    #[must_use]
    pub fn place(self, row: Uuid, inventory: Uuid) -> Place<'static> {
        Place {
            table: self.table,
            column: self.column,
            row: row.into_bytes(),
            inventory: inventory.into_bytes(),
        }
    }

    /// Seals `value` for its place.
    #[must_use]
    pub fn seal(self, keys: &FieldKeys, row: Uuid, inventory: Uuid, value: &str) -> Vec<u8> {
        keys.encrypt(&self.place(row, inventory), value)
    }

    /// Opens a stored value: `Unreadable` without the data key, with another one, or when
    /// the value was moved or damaged.
    #[must_use]
    pub fn reveal(
        self,
        keys: Option<&FieldKeys>,
        row: Uuid,
        inventory: Uuid,
        stored: &[u8],
    ) -> Revealed {
        keys.and_then(|keys| keys.decrypt(&self.place(row, inventory), stored))
            .map_or(Revealed::Unreadable, |value| Revealed::Readable {
                value: value.as_str().to_owned(),
            })
    }
}

/// A class A value as `GET …/sensitive` shows it.
#[derive(Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Revealed {
    Readable {
        value: String,
    },
    /// "nicht entschlüsselbar": the data key is closed (`kalibri admin recover-data-key`), or
    /// the value does not open with it. It can be typed again.
    Unreadable,
}

impl fmt::Debug for Revealed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Readable { .. } => f.write_str("Readable([redacted])"),
            Self::Unreadable => f.write_str("Unreadable"),
        }
    }
}

/// A class A field of an update: left out, it stays as it is (the page never has the value,
/// lists and details do not carry it); `null` or blank removes it; a text replaces it.
#[derive(Default)]
pub enum Change {
    #[default]
    Keep,
    Clear,
    Set(Zeroizing<String>),
}

impl Change {
    /// Whether a value is to be written (which needs the data key).
    #[must_use]
    pub fn is_set(&self) -> bool {
        matches!(self, Self::Set(_))
    }
}

impl fmt::Debug for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Keep => f.write_str("Keep"),
            Self::Clear => f.write_str("Clear"),
            Self::Set(_) => f.write_str("Set([redacted])"),
        }
    }
}

impl<'de> Deserialize<'de> for Change {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Option::<String>::deserialize(deserializer)? {
            None => Self::Clear,
            Some(text) if text.trim().is_empty() => Self::Clear,
            Some(text) => Self::Set(Zeroizing::new(text)),
        })
    }
}

#[cfg(test)]
mod tests {
    use kalibri_crypto::DataKey;

    use super::*;

    #[test]
    fn a_value_opens_only_in_its_place() {
        let keys = DataKey::generate().field_keys();
        let (row, inventory) = (Uuid::now_v7(), Uuid::now_v7());
        let sealed = SERIAL_NUMBER.seal(&keys, row, inventory, "DEMO-0001");
        assert_eq!(
            SERIAL_NUMBER.reveal(Some(&keys), row, inventory, &sealed),
            Revealed::Readable {
                value: "DEMO-0001".to_owned()
            }
        );
        for (column, row, inventory) in [
            (NOTES, row, inventory),
            (SERIAL_NUMBER, Uuid::now_v7(), inventory),
            (SERIAL_NUMBER, row, Uuid::now_v7()),
        ] {
            assert_eq!(
                column.reveal(Some(&keys), row, inventory, &sealed),
                Revealed::Unreadable
            );
        }
        assert_eq!(
            SERIAL_NUMBER.reveal(None, row, inventory, &sealed),
            Revealed::Unreadable
        );
        let other = DataKey::generate().field_keys();
        assert_eq!(
            SERIAL_NUMBER.reveal(Some(&other), row, inventory, &sealed),
            Revealed::Unreadable
        );
    }

    #[test]
    fn a_change_reads_keep_clear_and_set_and_never_prints_the_value() {
        #[derive(Deserialize)]
        struct Body {
            #[serde(default)]
            serial: Change,
        }
        let read = |json: &str| serde_json::from_str::<Body>(json).unwrap().serial;
        assert!(matches!(read("{}"), Change::Keep));
        assert!(matches!(read(r#"{"serial":null}"#), Change::Clear));
        assert!(matches!(read(r#"{"serial":"  "}"#), Change::Clear));
        let set = read(r#"{"serial":"DEMO-0002"}"#);
        assert!(set.is_set());
        assert!(!format!("{set:?}").contains("DEMO"));
        let shown = Revealed::Readable {
            value: "DEMO-0002".to_owned(),
        };
        assert!(!format!("{shown:?}").contains("DEMO"));
    }
}
