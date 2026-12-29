//! The fingerprint of a file row: what makes a row "the same row" when a file is imported
//! again.
//!
//! The row's cells with a value, each named by its column's header (as a name key, so
//! "MODELL" and "Modell" are one header), in the order of the headers; the kind of sheet in
//! front. So the same row is recognised whatever its position, the order of the columns, the
//! mapping chosen, or other rows around it; a changed, added or removed value makes it another
//! row. A column without a header is named by its position. The hash is keyed with the data
//! key ([`kalibri_crypto::FieldKeys::row_fingerprint`]), since a row may hold a serial number.

use kalibri_crypto::FieldKeys;

use super::SheetKind;
use crate::lists::name_key;

/// The parts that are hashed: the kind, then header and value of every cell with a value,
/// sorted by header (and column, for two columns of one header).
#[must_use]
pub fn parts(kind: SheetKind, headers: &[String], row: &[String]) -> Vec<Vec<u8>> {
    let mut cells: Vec<(String, usize, &str)> = row
        .iter()
        .enumerate()
        .filter(|(_, value)| !value.is_empty())
        .map(|(column, value)| {
            let header = headers.get(column).map_or_default(|h| name_key(h));
            let header = if header.is_empty() {
                format!("#{column}")
            } else {
                header
            };
            (header, column, value.as_str())
        })
        .collect();
    cells.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
    let mut parts = vec![kind.as_str().as_bytes().to_vec()];
    for (header, _, value) in cells {
        parts.push(header.into_bytes());
        parts.push(value.as_bytes().to_vec());
    }
    parts
}

/// The keyed hash of [`parts`].
#[must_use]
pub fn fingerprint(
    keys: &FieldKeys,
    kind: SheetKind,
    headers: &[String],
    row: &[String],
) -> [u8; 32] {
    let parts = parts(kind, headers, row);
    let parts: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
    keys.row_fingerprint(&parts)
}

#[cfg(test)]
mod tests {
    use kalibri_crypto::DataKey;

    use super::*;

    fn strings(cells: &[&str]) -> Vec<String> {
        cells.iter().map(|c| (*c).to_owned()).collect()
    }

    #[test]
    fn the_same_row_has_the_same_fingerprint_wherever_its_columns_are() {
        let keys = DataKey::generate().field_keys();
        let print = |headers: &[&str], row: &[&str]| {
            fingerprint(&keys, SheetKind::Items, &strings(headers), &strings(row))
        };
        let row = print(
            &["Art", "Modell", "Seriennummer"],
            &["Messer", "M 1", "DEMO-1"],
        );
        assert_eq!(
            row,
            print(
                &["Art", "Modell", "Seriennummer"],
                &["Messer", "M 1", "DEMO-1"]
            )
        );
        // Other column order, other spelling of a header, an extra empty column.
        assert_eq!(
            row,
            print(
                &["SERIENNUMMER", "Leer", "Art", "modell"],
                &["DEMO-1", "", "Messer", "M 1"]
            )
        );
        // A changed, added or removed value is another row.
        assert_ne!(
            row,
            print(
                &["Art", "Modell", "Seriennummer"],
                &["Messer", "M 1", "DEMO-2"]
            )
        );
        assert_ne!(
            row,
            print(
                &["Art", "Modell", "Seriennummer", "Preis"],
                &["Messer", "M 1", "DEMO-1", "10"]
            )
        );
        assert_ne!(
            row,
            print(&["Art", "Modell", "Seriennummer"], &["Messer", "M 1", ""])
        );
        // The same value under another header is another row.
        assert_ne!(
            row,
            print(
                &["Art", "Typ", "Seriennummer"],
                &["Messer", "M 1", "DEMO-1"]
            )
        );
        // Another data key gives another hash.
        assert_ne!(
            row,
            fingerprint(
                &DataKey::generate().field_keys(),
                SheetKind::Items,
                &strings(&["Art", "Modell", "Seriennummer"]),
                &strings(&["Messer", "M 1", "DEMO-1"])
            )
        );
    }

    #[test]
    fn columns_without_a_header_are_named_by_position() {
        let headers = strings(&["Modell", ""]);
        assert_eq!(
            parts(SheetKind::Items, &headers, &strings(&["M", "x", "y"])),
            [
                b"items".to_vec(),
                b"#1".to_vec(),
                b"x".to_vec(),
                b"#2".to_vec(),
                b"y".to_vec(),
                b"modell".to_vec(),
                b"M".to_vec(),
            ]
        );
    }
}
