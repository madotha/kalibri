//! Guesses for the wizard: the header row of a sheet, what the sheet is and which column is
//! which field. The user confirms or changes every guess; nothing here decides alone.

use super::{Field, SheetKind, read::Sheet};
use crate::lists::name_key;

/// Rows looked at for the headers (a title and empty rows may come first).
pub const HEADER_SEARCH_ROWS: usize = 20;

/// Sheet names known from the old file and the export, by name key, and what they are. `None`:
/// a sheet that is never imported (Abrechnung); skipped.
pub const KNOWN_SHEETS: &[(&str, Option<SheetKind>)] = &[
    ("weaponstools", Some(SheetKind::Items)),
    ("inventar", Some(SheetKind::Items)),
    ("inventory", Some(SheetKind::Items)),
    ("items", Some(SheetKind::Items)),
    ("amunation", Some(SheetKind::Ammo)),
    ("munition", Some(SheetKind::Ammo)),
    ("ammunition", Some(SheetKind::Ammo)),
    ("waffenverbrauch", Some(SheetKind::Sessions)),
    ("schiessdaten", Some(SheetKind::Sessions)),
    ("verbrauch", Some(SheetKind::Sessions)),
    ("sessions", Some(SheetKind::Sessions)),
    ("shootingsessions", Some(SheetKind::Sessions)),
    ("abrechnung", None),
];

/// Header names of the fields, by name key: the old sheets, the export's German and English
/// headers (M1.10), common other spellings.
pub const HEADERS: &[(Field, &[&str])] = &[
    (Field::Category, &["art", "kategorie", "category"]),
    (
        Field::Subcategory,
        &["unterklasse", "unterkategorie", "subcategory"],
    ),
    (
        Field::Manufacturer,
        &["hersteller", "manufacturer", "brand", "marke"],
    ),
    (Field::Model, &["modell", "model", "typ"]),
    (
        Field::Calibre,
        &["kaliber", "calibre", "caliber", "calibres"],
    ),
    (
        Field::SerialNumber,
        &[
            "seriennummer",
            "seriennr",
            "seriennummern",
            "serialnumber",
            "serialno",
            "sn",
        ],
    ),
    (
        Field::Description,
        &[
            "beschreibung",
            "beschreibungbemerkung",
            "description",
            "descriptionremark",
        ],
    ),
    (
        Field::Remark,
        &["bemerkung", "bemerkungen", "remark", "notiz"],
    ),
    (
        Field::Label,
        &["eigeneskürzel", "kürzel", "label", "ownlabel"],
    ),
    (Field::Quantity, &["anzahl", "quantity", "menge"]),
    (Field::ListPrice, &["katalogpreis", "listprice", "neupreis"]),
    (
        Field::PaidPrice,
        &[
            "preis",
            "bezahlterpreis",
            "kaufpreis",
            "price",
            "paidprice",
            "preistotal",
            "priceofthebox",
        ],
    ),
    (
        Field::PurchaseDate,
        &["kaufdatum", "gekauft", "purchasedate"],
    ),
    (Field::Vendor, &["kaufort", "händler", "vendor", "boughtat"]),
    (Field::Url, &["link", "url", "linkzumkaufort"]),
    (
        Field::ArticleNo,
        &["artikelnummer", "artnr", "articlenumber", "articleno"],
    ),
    (
        Field::BoxNo,
        &[
            "invnr",
            "inventarnummer",
            "boxnumber",
            "boxno",
            "schachtelnr",
        ],
    ),
    (Field::Rounds, &["stück", "stk", "rounds", "schuss"]),
    (Field::RoundsUsed, &["verschleiss", "verbraucht", "used"]),
    (
        Field::RoundsRemaining,
        &["nochverfügbar", "verfügbar", "stillavailable", "remaining"],
    ),
    (
        Field::PricePerRound,
        &["preisprostück", "preisprostk", "priceperround"],
    ),
    (Field::LotNo, &["losnummer", "los", "lotnumber", "lotno"]),
];

/// Header names of a usage sheet ("Waffen Verbrauch") and of the export's sessions (M2.7), by
/// name key; they come before [`HEADERS`] for that kind: there "Marke" is the ammunition's brand
/// (the weapon's maker is "Hersteller"), "Grösse" its calibre and "Verbrauch" the shots.
pub const SESSION_HEADERS: &[(Field, &[&str])] = &[
    (Field::Date, &["datum", "date", "schiessdatum"]),
    (
        Field::Calibre,
        &["grösse", "groesse", "kaliber", "calibre", "caliber"],
    ),
    (
        Field::AmmoBrand,
        &["marke", "munitionsmarke", "brand", "ammunitionbrand"],
    ),
    (
        Field::Description,
        &["beschreibung", "munition", "description", "ammunition"],
    ),
    (Field::Shots, &["verbrauch", "schuss", "shots", "rounds"]),
    (
        Field::Defective,
        &["defekt", "defekte", "davondefekt", "defective"],
    ),
    (
        Field::DefectCause,
        &["ursache", "defektursache", "cause", "defectcause"],
    ),
    (
        Field::Approximate,
        &["ungefähr", "ca", "circa", "approximate", "approximately"],
    ),
    (Field::Place, &["ort", "schiessplatz", "place", "range"]),
    (Field::Facility, &["anlage", "stand", "facility"]),
    (
        Field::SessionNote,
        &[
            "bemerkungzumschiessen",
            "bemerkungschiessen",
            "sessionremark",
            "remarkonthesession",
        ],
    ),
    (
        Field::Remark,
        &["bemerkung", "bemerkungen", "remark", "notiz"],
    ),
];

/// The field a header names for a kind of sheet, if any.
#[must_use]
pub fn field_for(kind: SheetKind, header: &str) -> Option<Field> {
    let key = name_key(header);
    let own: &[(Field, &[&str])] = if kind == SheetKind::Sessions {
        SESSION_HEADERS
    } else {
        &[]
    };
    own.iter()
        .chain(HEADERS)
        .filter(|(field, _)| kind.fields().contains(field))
        .find(|(_, names)| names.contains(&key.as_str()))
        .map(|(field, _)| *field)
}

const KINDS: [SheetKind; 3] = [SheetKind::Items, SheetKind::Ammo, SheetKind::Sessions];

fn known_header(text: &str) -> bool {
    KINDS.iter().any(|kind| field_for(*kind, text).is_some())
}

/// What the wizard proposes for a sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guess {
    /// From 0; `None` for a sheet without any value.
    pub header_row: Option<usize>,
    pub kind: Option<SheetKind>,
    /// Per column of the header row: its field for `kind`.
    pub columns: Vec<Option<Field>>,
}

/// The header row: among the first [`HEADER_SEARCH_ROWS`] rows the one with the most known
/// headers (at least two; the first on a tie), else the first row with a value.
#[must_use]
pub fn header_row(sheet: &Sheet) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None;
    for (row, cells) in sheet.rows.iter().enumerate().take(HEADER_SEARCH_ROWS) {
        let score = cells.iter().filter(|cell| known_header(cell)).count();
        if score >= 2 && best.is_none_or(|(_, top)| score > top) {
            best = Some((row, score));
        }
    }
    best.map(|(row, _)| row)
        .or_else(|| (0..sheet.rows.len()).find(|row| !sheet.is_empty_row(*row)))
}

/// What the sheet is: a known name decides, else its headers (the required fields of a kind and
/// one more of its fields).
#[must_use]
pub fn kind(name: &str, headers: &[String]) -> Option<SheetKind> {
    let key = name_key(name);
    if let Some((_, kind)) = KNOWN_SHEETS.iter().find(|(known, _)| *known == key) {
        return *kind;
    }
    KINDS.into_iter().find(|kind| {
        let found: Vec<Field> = headers.iter().filter_map(|h| field_for(*kind, h)).collect();
        kind.required().iter().all(|field| found.contains(field))
            && found
                .iter()
                .filter(|field| kind.fields().contains(field))
                .count()
                > kind.required().len()
    })
}

/// The columns of the header row with the field each names, for `kind`: the first column of a
/// field takes it (a remark may take several).
#[must_use]
pub fn columns(headers: &[String], kind: Option<SheetKind>) -> Vec<Option<Field>> {
    let Some(kind) = kind else {
        return vec![None; headers.len()];
    };
    let mut taken: Vec<Field> = Vec::new();
    headers
        .iter()
        .map(|header| {
            let field = field_for(kind, header)?;
            if taken.contains(&field) && !field.repeatable() {
                return None;
            }
            taken.push(field);
            Some(field)
        })
        .collect()
}

/// Everything at once.
#[must_use]
pub fn guess(sheet: &Sheet) -> Guess {
    let header_row = header_row(sheet);
    let headers = header_row.map_or_else(Vec::new, |row| sheet.rows[row].clone());
    let kind = header_row.and_then(|_| kind(&sheet.name, &headers));
    Guess {
        header_row,
        kind,
        columns: columns(&headers, kind),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(name: &str, rows: &[&[&str]]) -> Sheet {
        Sheet {
            name: name.to_owned(),
            rows: rows
                .iter()
                .map(|row| row.iter().map(|c| (*c).to_owned()).collect())
                .collect(),
        }
    }

    const ITEMS: &[&str] = &[
        "Art",
        "Unterklasse",
        "Hersteller",
        "Modell",
        "Kaliber",
        "Seriennummer",
        "Beschreibung",
        "Kaufdatum",
        "Preis",
        "Kaufort",
        "Link",
    ];

    #[test]
    fn the_header_row_may_follow_a_title_and_empty_rows() {
        let found = guess(&sheet(
            "Weapons & Tools",
            &[
                &["Inventar (Beispiel)"],
                &[],
                ITEMS,
                &["Schusswaffe", "Pistole", "Muster Arms", "P 1"],
            ],
        ));
        assert_eq!(found.header_row, Some(2));
        assert_eq!(found.kind, Some(SheetKind::Items));
        assert_eq!(
            found.columns,
            [
                Some(Field::Category),
                Some(Field::Subcategory),
                Some(Field::Manufacturer),
                Some(Field::Model),
                Some(Field::Calibre),
                Some(Field::SerialNumber),
                Some(Field::Description),
                Some(Field::PurchaseDate),
                Some(Field::PaidPrice),
                Some(Field::Vendor),
                Some(Field::Url),
            ]
        );
    }

    #[test]
    fn headers_match_by_name_key_and_the_first_column_of_a_field_wins() {
        let headers: Vec<String> = [
            "MODELL",
            "Art. Nr.",
            "Bemerkung",
            "Modell",
            "bemerkung",
            "Farbe",
            "Eigenes Kürzel",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            columns(&headers, Some(SheetKind::Items)),
            [
                Some(Field::Model),
                Some(Field::ArticleNo),
                Some(Field::Remark),
                None,
                Some(Field::Remark),
                None,
                Some(Field::Label),
            ]
        );
        assert_eq!(columns(&headers, None), vec![None; 7]);
    }

    #[test]
    fn a_known_sheet_name_decides_else_the_headers() {
        let headers: Vec<String> = ITEMS.iter().map(|h| (*h).to_owned()).collect();
        assert_eq!(kind("Weapons & Tools", &[]), Some(SheetKind::Items));
        // The usage sheet has Hersteller, Modell and Seriennummer, but is not items.
        assert_eq!(
            kind("Waffen Verbrauch", &headers),
            Some(SheetKind::Sessions)
        );
        assert_eq!(kind("Abrechnung", &headers), None);
        assert_eq!(kind("Amunation", &headers), Some(SheetKind::Ammo));
        assert_eq!(kind("Tabelle1", &headers), Some(SheetKind::Items));
        // The boxes of the old sheet and of the export, by their headers.
        let boxes: Vec<String> = [
            "Art",
            "Kaliber",
            "Marke",
            "Beschreibung",
            "InvNr",
            "Stück",
            "Verschleiss",
            "Kaufdatum",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(kind("Tabelle1", &boxes), Some(SheetKind::Ammo));
        assert_eq!(
            columns(&boxes, Some(SheetKind::Ammo)),
            [
                Some(Field::Category),
                Some(Field::Calibre),
                Some(Field::Manufacturer),
                Some(Field::Description),
                Some(Field::BoxNo),
                Some(Field::Rounds),
                Some(Field::RoundsUsed),
                Some(Field::PurchaseDate),
            ]
        );
        // Without a model it is not items.
        let no_model: Vec<String> = ["Art", "Kaliber", "Marke", "InvNr", "Stück"]
            .map(String::from)
            .to_vec();
        assert_eq!(kind("Tabelle1", &no_model), None);
        // A model alone is not enough.
        assert_eq!(kind("Tabelle1", &["Modell".to_owned()]), None);
    }

    #[test]
    fn a_usage_sheet_is_known_by_its_headers_and_marke_is_the_ammunition() {
        let usage: Vec<String> = [
            "Datum",
            "Hersteller",
            "Modell",
            "Seriennummer",
            "Grösse",
            "Marke",
            "Beschreibung",
            "Verbrauch",
            "Ort",
            "Anlage",
            "Bemerkung",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(kind("Tabelle1", &usage), Some(SheetKind::Sessions));
        assert_eq!(
            columns(&usage, Some(SheetKind::Sessions)),
            [
                Some(Field::Date),
                Some(Field::Manufacturer),
                Some(Field::Model),
                Some(Field::SerialNumber),
                Some(Field::Calibre),
                Some(Field::AmmoBrand),
                Some(Field::Description),
                Some(Field::Shots),
                Some(Field::Place),
                Some(Field::Facility),
                Some(Field::Remark),
            ]
        );
        // In a sheet of boxes "Marke" stays the brand of the box.
        assert_eq!(
            field_for(SheetKind::Ammo, "Marke"),
            Some(Field::Manufacturer)
        );
    }

    #[test]
    fn without_known_headers_the_first_row_with_a_value_is_taken() {
        let found = guess(&sheet("Tabelle1", &[&[], &["a", "b"], &["1", "2"]]));
        assert_eq!(found.header_row, Some(1));
        assert_eq!(found.kind, None);
        assert_eq!(found.columns, [None, None]);
        assert_eq!(guess(&sheet("Leer", &[])).header_row, None);
        // A row with one known header does not beat the first row.
        let found = guess(&sheet("x", &[&["Titel"], &["Modell", "Farbe"]]));
        assert_eq!(found.header_row, Some(0));
    }
}
