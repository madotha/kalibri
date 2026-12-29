//! An uploaded file as sheets of text cells, within [`Limits`].
//!
//! - The type comes from the content: a zip with `xl/workbook.xml` is XLSX, the old binary
//!   format (`.xls`), other zip files (`.ods`) and files with NUL bytes are refused, anything
//!   else is read as CSV text.
//! - XLSX: the parts are unpacked once and measured before the workbook is opened (a small file
//!   that unpacks to gigabytes stops there); then each sheet is read cell by cell, so a limit
//!   stops the reading before the memory is used. Formulas are never evaluated: a formula cell
//!   gives the value the spreadsheet program saved with it.
//! - CSV: UTF-8 (with or without a byte order mark), else Windows-1252 (what Excel in
//!   Switzerland saves as "CSV"); `;`, `,` or a tab between the fields, whichever the first
//!   line has most of; quotes as in RFC 4180.
//! - Every cell is trimmed; `\r\n` becomes `\n`. Empty cells and rows stay empty.

use std::io::{self, Cursor, Read};

use calamine::{DataRef, Reader, Xlsx};
use zeroize::Zeroize;

use super::{FileType, Limits};

/// Why a file is refused: the code of the `422` (field `file`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    Empty,
    TooLarge,
    UnsupportedType,
    Unreadable,
    UnpackedTooLarge,
    TooManySheets,
    TooManyRows,
    TooManyColumns,
    TooManyCells,
    CellTooLong,
    TooMuchText,
}

impl ReadError {
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::TooLarge => "too_large",
            Self::UnsupportedType => "unsupported_type",
            Self::Unreadable => "unreadable",
            Self::UnpackedTooLarge => "unpacked_too_large",
            Self::TooManySheets => "too_many_sheets",
            Self::TooManyRows => "too_many_rows",
            Self::TooManyColumns => "too_many_columns",
            Self::TooManyCells => "too_many_cells",
            Self::CellTooLong => "cell_too_long",
            Self::TooMuchText => "too_much_text",
        }
    }
}

/// One sheet: `rows[r][c]`, both from 0, up to the last value; shorter rows are empty at the
/// end. Wiped from memory when dropped (a cell may hold a serial number).
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
}

impl Sheet {
    /// The text of a cell, empty outside the sheet.
    #[must_use]
    pub fn cell(&self, row: usize, column: usize) -> &str {
        self.rows
            .get(row)
            .and_then(|cells| cells.get(column))
            .map_or("", String::as_str)
    }

    /// Columns up to the last value of any row.
    #[must_use]
    pub fn width(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }

    /// Whether the row has no value.
    #[must_use]
    pub fn is_empty_row(&self, row: usize) -> bool {
        self.rows
            .get(row)
            .is_none_or(|cells| cells.iter().all(String::is_empty))
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        self.name.zeroize();
        for row in &mut self.rows {
            for cell in row.iter_mut() {
                cell.zeroize();
            }
        }
    }
}

impl std::fmt::Debug for Sheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Sheet([redacted], {} rows)", self.rows.len())
    }
}

/// A file as read.
#[derive(Debug)]
pub struct Workbook {
    pub file_type: FileType,
    pub sheets: Vec<Sheet>,
}

/// Reads a file within the limits.
pub fn read(bytes: &[u8], limits: &Limits) -> Result<Workbook, ReadError> {
    if bytes.len() > limits.file_bytes {
        return Err(ReadError::TooLarge);
    }
    let file_type = sniff(bytes)?;
    let sheets = match file_type {
        FileType::Xlsx => read_xlsx(bytes, limits)?,
        FileType::Csv => vec![read_csv(bytes, limits)?],
    };
    if sheets.iter().all(|sheet| sheet.rows.is_empty()) {
        return Err(ReadError::Empty);
    }
    Ok(Workbook { file_type, sheets })
}

/// The type by the content.
fn sniff(bytes: &[u8]) -> Result<FileType, ReadError> {
    if bytes.is_empty() {
        Err(ReadError::Empty)
    } else if bytes.starts_with(b"PK\x03\x04") {
        Ok(FileType::Xlsx)
    } else if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0])
        || bytes.iter().take(8192).any(|b| *b == 0)
    {
        Err(ReadError::UnsupportedType)
    } else {
        Ok(FileType::Csv)
    }
}

/// What has been read so far, against the limits.
struct Budget<'a> {
    limits: &'a Limits,
    rows_before: usize,
    cells: usize,
    text: usize,
}

impl Budget<'_> {
    /// Puts a cell's text into `rows`, or refuses the file.
    fn place(
        &mut self,
        rows: &mut Vec<Vec<String>>,
        row: usize,
        column: usize,
        text: String,
    ) -> Result<(), ReadError> {
        let mut text = clean(text);
        if text.is_empty() {
            return Ok(());
        }
        if column >= self.limits.columns {
            text.zeroize();
            return Err(ReadError::TooManyColumns);
        }
        if self.rows_before + row >= self.limits.rows {
            text.zeroize();
            return Err(ReadError::TooManyRows);
        }
        if text.chars().count() > self.limits.cell_chars {
            text.zeroize();
            return Err(ReadError::CellTooLong);
        }
        self.cells += 1;
        self.text += text.len();
        if self.cells > self.limits.cells {
            text.zeroize();
            return Err(ReadError::TooManyCells);
        }
        if self.text > self.limits.text_bytes {
            text.zeroize();
            return Err(ReadError::TooMuchText);
        }
        if rows.len() <= row {
            rows.resize_with(row + 1, Vec::new);
        }
        let cells = &mut rows[row];
        if cells.len() <= column {
            cells.resize_with(column + 1, String::new);
        }
        cells[column] = text;
        Ok(())
    }

    /// A sheet is done: its rows count for the next ones.
    fn sheet_done(&mut self, rows: &[Vec<String>]) {
        self.rows_before += rows.len();
    }
}

/// Trimmed, with `\n` for every line break.
fn clean(text: String) -> String {
    let trimmed = text.trim();
    if trimmed.len() == text.len() && !text.contains('\r') {
        return text;
    }
    let cleaned = trimmed.replace("\r\n", "\n").replace('\r', "\n");
    let mut text = text;
    text.zeroize();
    cleaned
}

/// Unpacks every part once, without keeping it, and stops past the limits.
fn measure_zip(bytes: &[u8], limits: &Limits) -> Result<(), ReadError> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| ReadError::Unreadable)?;
    if archive.len() > limits.zip_entries {
        return Err(ReadError::UnpackedTooLarge);
    }
    if archive.index_for_name("xl/workbook.xml").is_none() {
        return Err(ReadError::UnsupportedType);
    }
    let mut total: u64 = 0;
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).map_err(|_| ReadError::Unreadable)?;
        let left = limits.unpacked_bytes - total;
        let read = io::copy(&mut (&mut part).take(left + 1), &mut io::sink())
            .map_err(|_| ReadError::Unreadable)?;
        total += read;
        if total > limits.unpacked_bytes {
            return Err(ReadError::UnpackedTooLarge);
        }
    }
    Ok(())
}

fn read_xlsx(bytes: &[u8], limits: &Limits) -> Result<Vec<Sheet>, ReadError> {
    measure_zip(bytes, limits)?;
    let mut book = Xlsx::new(Cursor::new(bytes)).map_err(|_| ReadError::Unreadable)?;
    let names = book.sheet_names();
    if names.len() > limits.sheets {
        return Err(ReadError::TooManySheets);
    }
    let mut budget = Budget {
        limits,
        rows_before: 0,
        cells: 0,
        text: 0,
    };
    let mut sheets = Vec::with_capacity(names.len());
    for name in names {
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut cells = book
            .worksheet_cells_reader(&name)
            .map_err(|_| ReadError::Unreadable)?;
        let mut outcome = Ok(());
        loop {
            match cells.next_cell() {
                Ok(Some(cell)) => {
                    let (row, column) = cell.get_position();
                    let (Ok(row), Ok(column)) = (usize::try_from(row), usize::try_from(column))
                    else {
                        outcome = Err(ReadError::TooManyRows);
                        break;
                    };
                    if let Err(error) =
                        budget.place(&mut rows, row, column, text_of(cell.get_value()))
                    {
                        outcome = Err(error);
                        break;
                    }
                }
                Ok(None) => break,
                Err(_) => {
                    outcome = Err(ReadError::Unreadable);
                    break;
                }
            }
        }
        // The sheet wipes what it holds also when the file is refused.
        let sheet = Sheet { name, rows };
        outcome?;
        budget.sheet_done(&sheet.rows);
        sheets.push(sheet);
    }
    Ok(sheets)
}

/// A cell as text: numbers as the shortest text that is the same number, dates as
/// `YYYY-MM-DD`, booleans as `TRUE`/`FALSE`, errors as Excel writes them (`#DIV/0!`).
fn text_of(value: &DataRef<'_>) -> String {
    match value {
        DataRef::Int(number) => number.to_string(),
        DataRef::Float(number) => float_text(*number),
        DataRef::String(text) | DataRef::DateTimeIso(text) | DataRef::DurationIso(text) => {
            text.clone()
        }
        DataRef::SharedString(text) => (*text).to_owned(),
        DataRef::Bool(true) => "TRUE".to_owned(),
        DataRef::Bool(false) => "FALSE".to_owned(),
        DataRef::DateTime(moment) => {
            if moment.is_datetime() {
                let (year, month, day, ..) = moment.to_ymd_hms_milli();
                format!("{year:04}-{month:02}-{day:02}")
            } else {
                float_text(moment.as_f64())
            }
        }
        DataRef::Error(error) => error.to_string(),
        DataRef::Empty => String::new(),
    }
}

/// Rust prints the shortest text that reads back as the same number, without an exponent
/// (`12.5`, `3`, `0.1`); nothing is calculated.
fn float_text(number: f64) -> String {
    if number.is_finite() {
        format!("{number}")
    } else {
        String::new()
    }
}

fn read_csv(bytes: &[u8], limits: &Limits) -> Result<Sheet, ReadError> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => zeroize::Zeroizing::new(text.to_owned()),
        Err(_) => zeroize::Zeroizing::new(
            encoding_rs::WINDOWS_1252
                .decode_without_bom_handling(bytes)
                .0
                .into_owned(),
        ),
    };
    let separator = separator(&text);
    let mut budget = Budget {
        limits,
        rows_before: 0,
        cells: 0,
        text: 0,
    };
    let mut rows: Vec<Vec<String>> = Vec::new();
    let outcome = parse_csv(&text, separator, |row, column, field| {
        budget.place(&mut rows, row, column, field)
    });
    let sheet = Sheet {
        name: "CSV".to_owned(),
        rows,
    };
    outcome?;
    Ok(sheet)
}

/// `;`, `,` or a tab: whichever the first line has most of outside quotes (`;` on a tie, also
/// when there is none: one column).
fn separator(text: &str) -> char {
    let mut counts = [0_usize; 3];
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            '\n' | '\r' if !quoted => break,
            ';' if !quoted => counts[0] += 1,
            ',' if !quoted => counts[1] += 1,
            '\t' if !quoted => counts[2] += 1,
            _ => {}
        }
    }
    let candidates = [';', ',', '\t'];
    let mut best = 0;
    for (index, count) in counts.iter().enumerate() {
        if *count > counts[best] {
            best = index;
        }
    }
    candidates[best]
}

/// RFC 4180 fields: quotes around a field, `""` for a quote inside one, line breaks inside
/// quotes are part of the field; a line ends with `\r\n`, `\n` or `\r`. An unclosed quote runs
/// to the end of the file.
fn parse_csv(
    text: &str,
    separator: char,
    mut field_done: impl FnMut(usize, usize, String) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let mut row = 0;
    let mut column = 0;
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => quoted = true,
            c if c == separator => {
                field_done(row, column, std::mem::take(&mut field))?;
                column += 1;
            }
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                field_done(row, column, std::mem::take(&mut field))?;
                row += 1;
                column = 0;
            }
            c => field.push(c),
        }
    }
    if !field.is_empty() || column > 0 {
        field_done(row, column, field)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use rust_xlsxwriter::{Formula, Workbook as XlsxBook};

    use super::*;
    use crate::import::LIMITS;

    fn csv(text: &str) -> Vec<Vec<String>> {
        let book = read(text.as_bytes(), &LIMITS).unwrap();
        assert_eq!(book.file_type, FileType::Csv);
        book.sheets[0].rows.clone()
    }

    fn row(cells: &[&str]) -> Vec<String> {
        cells.iter().map(|c| (*c).to_owned()).collect()
    }

    fn small(change: impl FnOnce(&mut Limits)) -> Limits {
        let mut limits = LIMITS;
        change(&mut limits);
        limits
    }

    fn xlsx(fill: impl FnOnce(&mut XlsxBook)) -> Vec<u8> {
        let mut book = XlsxBook::new();
        fill(&mut book);
        book.save_to_buffer().unwrap()
    }

    #[test]
    fn csv_takes_the_separator_of_the_first_line_and_quotes() {
        assert_eq!(
            csv("Art;Modell;Preis\r\nMesser;\"A; B\";\"1'250.00\"\r\n"),
            [
                row(&["Art", "Modell", "Preis"]),
                row(&["Messer", "A; B", "1'250.00"])
            ]
        );
        assert_eq!(
            csv("a,b\n\"x \"\"y\"\"\",\"two\nlines\"\n"),
            [row(&["a", "b"]), row(&["x \"y\"", "two\nlines"])]
        );
        assert_eq!(csv("a\tb\rc\td"), [row(&["a", "b"]), row(&["c", "d"])]);
        // One column.
        assert_eq!(csv("Modell\nP 1\n"), [row(&["Modell"]), row(&["P 1"])]);
    }

    #[test]
    fn csv_reads_utf8_with_a_bom_and_windows_1252() {
        assert_eq!(
            csv("\u{feff}Grösse;Stück\n9 mm;50\n"),
            [row(&["Grösse", "Stück"]), row(&["9 mm", "50"])]
        );
        let (latin, _, _) = encoding_rs::WINDOWS_1252.encode("Grösse;Zubehör\nä;€ 5\n");
        let book = read(&latin, &LIMITS).unwrap();
        assert_eq!(
            book.sheets[0].rows,
            [row(&["Grösse", "Zubehör"]), row(&["ä", "€ 5"])]
        );
    }

    #[test]
    fn cells_are_trimmed_and_empty_rows_stay_empty() {
        assert_eq!(
            csv(" a ;  \n\n;b\r\n"),
            [row(&["a"]), row(&[]), row(&["", "b"])]
        );
    }

    #[test]
    fn text_that_starts_like_a_formula_stays_text() {
        let rows =
            csv("Modell;Bemerkung\n=1+1;\"=HYPERLINK(\"\"http://x\"\")\"\n+41 00;@SUM(A1)\n");
        assert_eq!(rows[1], row(&["=1+1", "=HYPERLINK(\"http://x\")"]));
        assert_eq!(rows[2], row(&["+41 00", "@SUM(A1)"]));
        let bytes = xlsx(|book| {
            let sheet = book.add_worksheet();
            sheet.write_string(0, 0, "Modell").unwrap();
            sheet.write_string(1, 0, "=1+1").unwrap();
        });
        let book = read(&bytes, &LIMITS).unwrap();
        assert_eq!(book.sheets[0].rows[1], row(&["=1+1"]));
    }

    #[test]
    fn a_formula_cell_gives_its_saved_value_and_is_never_evaluated() {
        let bytes = xlsx(|book| {
            let sheet = book.add_worksheet();
            sheet.write_number(0, 0, 50).unwrap();
            sheet.write_number(0, 1, 12).unwrap();
            sheet
                .write_formula(0, 2, Formula::new("=A1-B1").set_result("38"))
                .unwrap();
            // A saved value that is not what the formula gives: the saved one counts.
            sheet
                .write_formula(0, 3, Formula::new("=A1*2").set_result("7"))
                .unwrap();
        });
        let book = read(&bytes, &LIMITS).unwrap();
        assert_eq!(book.sheets[0].rows[0], row(&["50", "12", "38", "7"]));
    }

    #[test]
    fn xlsx_cells_become_text() {
        let date = rust_xlsxwriter::ExcelDateTime::from_ymd(2024, 3, 15).unwrap();
        let format = rust_xlsxwriter::Format::new().set_num_format("dd.mm.yyyy");
        let bytes = xlsx(|book| {
            let sheet = book.add_worksheet().set_name("Weapons & Tools").unwrap();
            sheet.write_string(2, 1, "  Pistole ").unwrap();
            sheet.write_number(2, 2, 1250.5).unwrap();
            sheet.write_number(2, 3, 3).unwrap();
            sheet
                .write_datetime_with_format(2, 4, &date, &format)
                .unwrap();
            sheet.write_boolean(2, 5, true).unwrap();
            book.add_worksheet().set_name("Leer").unwrap();
        });
        let book = read(&bytes, &LIMITS).unwrap();
        assert_eq!(book.file_type, FileType::Xlsx);
        assert_eq!(book.sheets.len(), 2);
        assert_eq!(book.sheets[0].name, "Weapons & Tools");
        assert_eq!(
            book.sheets[0].rows,
            [
                row(&[]),
                row(&[]),
                row(&["", "Pistole", "1250.5", "3", "2024-03-15", "TRUE"])
            ]
        );
        assert_eq!(book.sheets[1].rows.len(), 0);
    }

    #[test]
    fn other_types_are_refused_by_their_content() {
        let refused = |bytes: &[u8]| read(bytes, &LIMITS).unwrap_err();
        assert_eq!(refused(b""), ReadError::Empty);
        assert_eq!(refused(b"\n\n ; \n"), ReadError::Empty);
        assert_eq!(
            refused(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]),
            ReadError::UnsupportedType
        );
        assert_eq!(refused(b"a;b\n\0\x01"), ReadError::UnsupportedType);
        assert_eq!(refused(b"PK\x03\x04 not a zip"), ReadError::Unreadable);
        // A zip that is no workbook (an OpenDocument file, say).
        let mut other = zip::ZipWriter::new(Cursor::new(Vec::new()));
        other
            .start_file("content.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        other.write_all(b"<x/>").unwrap();
        let other = other.finish().unwrap().into_inner();
        assert_eq!(refused(&other), ReadError::UnsupportedType);
    }

    #[test]
    fn every_limit_refuses_the_file() {
        let text = "a;b;c\n1;2;3\n4;5;6\n";
        let refused = |limits: Limits, bytes: &[u8]| read(bytes, &limits).map(|_| ()).unwrap_err();
        assert!(read(text.as_bytes(), &LIMITS).is_ok());
        assert_eq!(
            refused(small(|l| l.file_bytes = 10), text.as_bytes()),
            ReadError::TooLarge
        );
        assert_eq!(
            refused(small(|l| l.rows = 2), text.as_bytes()),
            ReadError::TooManyRows
        );
        assert_eq!(
            refused(small(|l| l.columns = 2), text.as_bytes()),
            ReadError::TooManyColumns
        );
        assert_eq!(
            refused(small(|l| l.cells = 8), text.as_bytes()),
            ReadError::TooManyCells
        );
        assert_eq!(
            refused(small(|l| l.text_bytes = 8), text.as_bytes()),
            ReadError::TooMuchText
        );
        assert_eq!(
            refused(small(|l| l.cell_chars = 3), "abcd;e\n".as_bytes()),
            ReadError::CellTooLong
        );
        // Exactly at a limit is fine.
        assert!(read(text.as_bytes(), &small(|l| l.rows = 3)).is_ok());
        assert!(read(text.as_bytes(), &small(|l| l.cells = 9)).is_ok());
        assert!(read("abc\n".as_bytes(), &small(|l| l.cell_chars = 3)).is_ok());
    }

    #[test]
    fn rows_count_over_all_sheets_and_sheets_are_limited() {
        let bytes = xlsx(|book| {
            for name in ["A", "B", "C"] {
                let sheet = book.add_worksheet().set_name(name).unwrap();
                sheet.write_string(0, 0, "x").unwrap();
                sheet.write_string(1, 0, "y").unwrap();
            }
        });
        assert!(read(&bytes, &small(|l| l.rows = 6)).is_ok());
        assert_eq!(
            read(&bytes, &small(|l| l.rows = 5)).unwrap_err(),
            ReadError::TooManyRows
        );
        assert_eq!(
            read(&bytes, &small(|l| l.sheets = 2)).unwrap_err(),
            ReadError::TooManySheets
        );
        // A value far down counts the empty rows before it.
        let far = xlsx(|book| {
            book.add_worksheet().write_string(20_000, 0, "x").unwrap();
        });
        assert_eq!(read(&far, &LIMITS).unwrap_err(), ReadError::TooManyRows);
    }

    #[test]
    fn a_file_that_unpacks_too_large_is_refused_before_it_is_parsed() {
        // A workbook with a lot of repetitive text: small packed, large unpacked.
        let bytes = xlsx(|book| {
            let sheet = book.add_worksheet();
            let long = "x".repeat(4000);
            for r in 0..500 {
                sheet.write_string(r, 0, format!("{r}{long}")).unwrap();
            }
        });
        assert!(bytes.len() < 100_000, "{}", bytes.len());
        assert_eq!(
            read(&bytes, &small(|l| l.unpacked_bytes = 1_000_000)).unwrap_err(),
            ReadError::UnpackedTooLarge
        );
        assert_eq!(
            read(&bytes, &small(|l| l.zip_entries = 3)).unwrap_err(),
            ReadError::UnpackedTooLarge
        );
    }
}
