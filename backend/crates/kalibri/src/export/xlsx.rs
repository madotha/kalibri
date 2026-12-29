//! A [`Table`] as an XLSX workbook with one sheet (`rust_xlsxwriter`, made in memory, never
//! written to disk). The header row is bold and frozen, with a filter; amounts have two
//! decimals, prices per round three, dates are date cells shown as `YYYY-MM-DD`. Text that
//! starts like a formula keeps its value and gets Excel's quote prefix (see the module above).
//! The workbook carries no author, company or other personal data in its properties.

use rust_xlsxwriter::{DocProperties, ExcelDateTime, Format, Workbook, XlsxError};

use super::{Cell, Table, decimal_text, iso_date, starts_like_formula};

/// Excel's number format for `scale` decimals.
fn decimal_format(scale: u8) -> Format {
    let pattern = if scale == 0 {
        "0".to_owned()
    } else {
        format!("0.{}", "0".repeat(usize::from(scale)))
    };
    Format::new().set_num_format(pattern)
}

/// The table as the bytes of an XLSX file.
pub fn to_xlsx(table: &Table) -> Result<Vec<u8>, XlsxError> {
    let mut workbook = Workbook::new();
    // Fixed, empty properties: no author or company of the machine that made it.
    workbook.set_properties(&DocProperties::new().set_title(table.title));
    let bold = Format::new().set_bold();
    let quoted = Format::new().set_quote_prefix();
    let date = Format::new().set_num_format("yyyy-mm-dd");
    let sheet = workbook.add_worksheet();
    sheet.set_name(table.title)?;
    for (col, header) in (0u16..).zip(&table.headers) {
        sheet.write_string_with_format(0, col, *header, &bold)?;
    }
    for (row, cells) in (1u32..).zip(&table.rows) {
        for (col, cell) in (0u16..).zip(cells) {
            match cell {
                Cell::Empty => {}
                Cell::Text(text) if starts_like_formula(text) => {
                    sheet.write_string_with_format(row, col, text, &quoted)?;
                }
                Cell::Text(text) => {
                    sheet.write_string(row, col, text)?;
                }
                Cell::Integer(value) => {
                    write_decimal(sheet, row, col, &decimal_text(*value, 0), None)?;
                }
                Cell::Decimal { value, scale } => {
                    let format = decimal_format(*scale);
                    write_decimal(
                        sheet,
                        row,
                        col,
                        &decimal_text(*value, *scale),
                        Some(&format),
                    )?;
                }
                Cell::Date(day) => {
                    let excel = u16::try_from(day.year()).ok().and_then(|year| {
                        ExcelDateTime::from_ymd(year, u8::from(day.month()), day.day()).ok()
                    });
                    match excel {
                        Some(excel) => sheet.write_datetime_with_format(row, col, &excel, &date)?,
                        // A year Excel cannot show: the ISO text.
                        None => sheet.write_string(row, col, iso_date(*day))?,
                    };
                }
            }
        }
    }
    let last_row = u32::try_from(table.rows.len()).unwrap_or(u32::MAX);
    let last_col = u16::try_from(table.headers.len().saturating_sub(1)).unwrap_or(u16::MAX);
    sheet.set_freeze_panes(1, 0)?;
    sheet.autofilter(0, 0, last_row, last_col)?;
    sheet.autofit();
    workbook.save_to_buffer()
}

/// A number cell from its decimal text. Parsing is the one way into the cell's number type;
/// nothing is calculated with it. A text that does not parse (it always does) stays text.
fn write_decimal(
    sheet: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    col: u16,
    text: &str,
    format: Option<&Format>,
) -> Result<(), XlsxError> {
    match (text.parse::<f64>(), format) {
        (Ok(number), Some(format)) => sheet.write_number_with_format(row, col, number, format)?,
        (Ok(number), None) => sheet.write_number(row, col, number)?,
        (Err(_), _) => sheet.write_string(row, col, text)?,
    };
    Ok(())
}
