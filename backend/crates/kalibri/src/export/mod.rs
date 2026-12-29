//! Export files (`concept/flows.md` 7): a table of cells written as CSV or XLSX. Pure
//! functions without I/O; the routes are in [`crate::api::export`].
//!
//! - Text that starts like a formula (`=`, `+`, `-`, `@`, tab, carriage return) is made inert
//!   ([`starts_like_formula`]): in CSV it gets a leading `'`; in XLSX it stays as it is and its
//!   cell is marked as text with Excel's quote prefix, so it is neither evaluated nor turned
//!   into a formula when the cell is edited. Numbers and dates are written by the app and are
//!   never text.
//! - Amounts are whole Rappen, prices per round thousandths of a franc, bullet weights tenths
//!   of a grain: [`Cell::Decimal`] writes them as decimal text built from the integer, never
//!   through floating point. XLSX needs a number type for its cells: the same decimal text is
//!   parsed into one, the closest a spreadsheet can hold, and nothing is calculated with it.
//! - CSV: UTF-8 with a byte order mark (so spreadsheet programs read the umlauts), `;` between
//!   the fields (what a spreadsheet program set to German or Swiss German expects; `.` stays
//!   the decimal point, as in Switzerland), CRLF at the end of each line, fields quoted where
//!   needed (RFC 4180). Dates as ISO `YYYY-MM-DD`.
//!
//! Nothing here logs; a cell may hold a class A value when the export was asked for with the
//! sensitive fields.

pub mod xlsx;

use std::{borrow::Cow, fmt::Write as _};

use time::Date;

/// One cell of an export.
#[derive(Clone, PartialEq, Eq)]
pub enum Cell {
    Empty,
    /// Text, as typed or as the app names something; made inert when it starts like a formula.
    Text(String),
    /// A whole number (a count, a box number; may be negative in the ledger).
    Integer(i64),
    /// `value / 10^scale`, e.g. Rappen with scale 2 (`1250` is `12.50`).
    Decimal {
        value: i64,
        scale: u8,
    },
    Date(Date),
}

impl std::fmt::Debug for Cell {
    /// Without the contents: a cell may hold a serial number.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Empty => "Empty",
            Self::Text(_) => "Text([redacted])",
            Self::Integer(_) => "Integer",
            Self::Decimal { .. } => "Decimal",
            Self::Date(_) => "Date",
        })
    }
}

impl Cell {
    #[must_use]
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text(value.into())
    }

    /// Text, or an empty cell.
    #[must_use]
    pub fn opt_text(value: Option<impl Into<String>>) -> Self {
        value.map_or(Self::Empty, |value| Self::Text(value.into()))
    }

    /// Whole Rappen as francs with two decimals.
    #[must_use]
    pub fn money(rappen: Option<i64>) -> Self {
        rappen.map_or(Self::Empty, |value| Self::Decimal { value, scale: 2 })
    }

    #[must_use]
    pub fn integer(value: impl Into<i64>) -> Self {
        Self::Integer(value.into())
    }

    #[must_use]
    pub fn date(value: Option<Date>) -> Self {
        value.map_or(Self::Empty, Self::Date)
    }
}

/// A sheet: a title (the XLSX sheet's name), the header row and the rows.
#[derive(Debug)]
pub struct Table {
    pub title: &'static str,
    pub headers: Vec<&'static str>,
    pub rows: Vec<Vec<Cell>>,
}

/// Whether a text would be read as a formula by a spreadsheet program (OWASP "CSV
/// injection"): it starts with `=`, `+`, `-`, `@`, a tab or a carriage return.
#[must_use]
pub fn starts_like_formula(text: &str) -> bool {
    text.starts_with(['=', '+', '-', '@', '\t', '\r'])
}

/// The text as a CSV field may hold it: a leading `'` when it starts like a formula.
#[must_use]
pub fn neutralise(text: &str) -> Cow<'_, str> {
    if starts_like_formula(text) {
        Cow::Owned(format!("'{text}"))
    } else {
        Cow::Borrowed(text)
    }
}

/// `value / 10^scale` as decimal text with exactly `scale` decimals (`1250`, 2: `12.50`;
/// `-5`, 2: `-0.05`), from the integer alone.
#[must_use]
pub fn decimal_text(value: i64, scale: u8) -> String {
    let digits = value.unsigned_abs().to_string();
    let scale = usize::from(scale);
    let padded = format!("{digits:0>width$}", width = scale + 1);
    let (whole, fraction) = padded.split_at(padded.len() - scale);
    let sign = if value < 0 { "-" } else { "" };
    if scale == 0 {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{fraction}")
    }
}

/// `YYYY-MM-DD`.
#[must_use]
pub fn iso_date(date: Date) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

/// The value of a cell as CSV text, before quoting.
fn csv_value(cell: &Cell) -> Cow<'_, str> {
    match cell {
        Cell::Empty => Cow::Borrowed(""),
        Cell::Text(text) => neutralise(text),
        Cell::Integer(value) => Cow::Owned(value.to_string()),
        Cell::Decimal { value, scale } => Cow::Owned(decimal_text(*value, *scale)),
        Cell::Date(date) => Cow::Owned(iso_date(*date)),
    }
}

const SEPARATOR: char = ';';

fn push_field(out: &mut String, value: &str) {
    let quote = value.contains([SEPARATOR, '"', '\r', '\n'])
        || value.starts_with(' ')
        || value.ends_with(' ');
    if quote {
        out.push('"');
        out.push_str(&value.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(value);
    }
}

fn push_line<'a>(out: &mut String, values: impl Iterator<Item = Cow<'a, str>>) {
    for (index, value) in values.enumerate() {
        if index > 0 {
            out.push(SEPARATOR);
        }
        push_field(out, &value);
    }
    out.push_str("\r\n");
}

/// The table as a CSV file (see the module).
#[must_use]
pub fn to_csv(table: &Table) -> Vec<u8> {
    let mut out = String::from('\u{feff}');
    push_line(&mut out, table.headers.iter().map(|h| neutralise(h)));
    for row in &table.rows {
        push_line(&mut out, row.iter().map(csv_value));
    }
    out.into_bytes()
}

/// A file name of the form `kalibri-<what>-<day>.<extension>`: no name of a person, no
/// instance, nothing of the contents.
#[must_use]
pub fn file_name(what: &str, day: Date, extension: &str) -> String {
    let mut name = String::from("kalibri-");
    let _ = write!(name, "{what}-{}.{extension}", iso_date(day));
    name
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;

    #[test]
    fn formula_starts_are_recognised() {
        for text in [
            "=1+1",
            "+41 79",
            "-2",
            "@SUM(A1)",
            "\tx",
            "\rx",
            "=HYPERLINK(\"x\")",
        ] {
            assert!(starts_like_formula(text), "{text:?}");
            assert_eq!(neutralise(text), format!("'{text}"));
        }
        for text in [
            "",
            "Glock 17",
            "9mm Luger",
            " =1",
            "a=b",
            "'quoted",
            "W-012",
            "50%",
        ] {
            assert!(!starts_like_formula(text), "{text:?}");
            assert_eq!(neutralise(text), text);
        }
    }

    #[test]
    fn decimals_are_built_from_integers() {
        assert_eq!(decimal_text(0, 2), "0.00");
        assert_eq!(decimal_text(5, 2), "0.05");
        assert_eq!(decimal_text(1250, 2), "12.50");
        assert_eq!(decimal_text(89_900, 2), "899.00");
        assert_eq!(decimal_text(345, 3), "0.345");
        assert_eq!(decimal_text(1240, 1), "124.0");
        assert_eq!(decimal_text(-5, 2), "-0.05");
        assert_eq!(decimal_text(-1234, 2), "-12.34");
        assert_eq!(decimal_text(7, 0), "7");
        assert_eq!(decimal_text(9_007_199_254_740_991, 2), "90071992547409.91");
        assert_eq!(decimal_text(i64::MIN, 2), "-92233720368547758.08");
    }

    #[test]
    fn csv_quotes_neutralises_and_formats() {
        let table = Table {
            title: "Test",
            headers: vec!["Modell", "Preis"],
            rows: vec![
                vec![Cell::text("=cmd|' /C calc'!A0"), Cell::money(Some(89_900))],
                vec![Cell::text("a;b \"c\"\nd"), Cell::money(None)],
                vec![Cell::Integer(-5), Cell::Date(date!(2026 - 03 - 01))],
                vec![
                    Cell::text("-"),
                    Cell::Decimal {
                        value: 345,
                        scale: 3,
                    },
                ],
            ],
        };
        let text = String::from_utf8(to_csv(&table)).unwrap();
        assert_eq!(
            text,
            "\u{feff}Modell;Preis\r\n\
             '=cmd|' /C calc'!A0;899.00\r\n\
             \"a;b \"\"c\"\"\nd\";\r\n\
             -5;2026-03-01\r\n\
             '-;0.345\r\n"
        );
    }

    #[test]
    fn file_names_say_what_and_when_only() {
        assert_eq!(
            file_name("inventar", date!(2026 - 12 - 29), "csv"),
            "kalibri-inventar-2026-12-29.csv"
        );
    }

    #[test]
    fn debug_output_hides_text() {
        let cell = Cell::text("DEMO-1234");
        assert!(!format!("{cell:?}").contains("DEMO"));
    }
}
