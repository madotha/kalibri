//! Cell texts as values. Parsing only, nothing is calculated: an amount with more than two
//! decimals (a price per round: more than three) is refused, not rounded.

use time::{Date, Month};

/// A cell text that is not a value of its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Invalid;

/// A price that may be unknown (R-24): empty, or a dash (`-`, `–`, `—`) as the old sheets
/// write it, is `Ok(None)`; else an [`amount`].
pub fn price(text: &str) -> Result<Option<i64>, Invalid> {
    if is_dash(text) {
        Ok(None)
    } else {
        amount(text)
    }
}

fn is_dash(text: &str) -> bool {
    matches!(text.trim(), "-" | "–" | "—")
}

/// A price per round in thousandths of a franc (as `calc` takes it): `0.45` is 450,
/// `0.449` is 449, `CHF 1.2` is 1200. Empty or a dash is `Ok(None)`; more than three decimals,
/// a negative or a too large amount is `Err(Invalid)`.
pub fn per_round(text: &str) -> Result<Option<i64>, Invalid> {
    if is_dash(text) {
        return Ok(None);
    }
    let mut text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    for prefix in ["CHF", "SFr.", "Fr.", "chf", "Fr", "sFr."] {
        if let Some(rest) = text.strip_prefix(prefix) {
            text = rest.trim_start();
            break;
        }
    }
    for suffix in ["CHF", "Fr."] {
        if let Some(rest) = text.strip_suffix(suffix) {
            text = rest.trim_end();
            break;
        }
    }
    let digits: String = text
        .chars()
        .filter(|c| !matches!(c, '\'' | '’' | ' ' | '\u{a0}' | '\u{202f}'))
        .collect();
    let (whole, fraction) = match digits.find(['.', ',']) {
        Some(at) => (&digits[..at], &digits[at + 1..]),
        None => (digits.as_str(), ""),
    };
    let all_digits = |part: &str| part.chars().all(|c| c.is_ascii_digit());
    if whole.is_empty() || !all_digits(whole) || !all_digits(fraction) || fraction.len() > 3 {
        return Err(Invalid);
    }
    let francs: i64 = whole.parse().map_err(|_| Invalid)?;
    let thousandths: i64 = format!("{fraction:0<3}").parse().map_err(|_| Invalid)?;
    let total = francs
        .checked_mul(1000)
        .and_then(|value| value.checked_add(thousandths))
        .ok_or(Invalid)?;
    if total > kalibri_calc::MAX_RAPPEN {
        return Err(Invalid);
    }
    Ok(Some(total))
}

/// A box number as written on the box: `64`, `#64`, `Nr. 64`. Empty is `Ok(None)`; else a whole
/// number from 1 to `max`.
pub fn box_no(text: &str, max: i32) -> Result<Option<i32>, Invalid> {
    let mut text = text.trim();
    for prefix in ["#", "Nr.", "Nr", "nr.", "nr", "No.", "no."] {
        if let Some(rest) = text.strip_prefix(prefix) {
            text = rest.trim_start();
            if text.is_empty() {
                return Err(Invalid);
            }
            break;
        }
    }
    count(text, 1, max)
}

/// An amount in whole Rappen: `1250`, `1250.5`, `1'250.50`, `1 250,50`, `CHF 12.-`,
/// `Fr. 12.50`. Empty is `Ok(None)`; anything else, a negative amount, more than two decimals
/// or more than the largest amount is `Err(Invalid)`.
pub fn amount(text: &str) -> Result<Option<i64>, Invalid> {
    let mut text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    for prefix in ["CHF", "SFr.", "Fr.", "chf", "Fr", "sFr."] {
        if let Some(rest) = text.strip_prefix(prefix) {
            text = rest.trim_start();
            break;
        }
    }
    for suffix in ["CHF", "Fr."] {
        if let Some(rest) = text.strip_suffix(suffix) {
            text = rest.trim_end();
            break;
        }
    }
    for whole in [".-", ".–", ".—", ",-", ",–"] {
        if let Some(rest) = text.strip_suffix(whole) {
            text = rest;
            break;
        }
    }
    let digits: String = text
        .chars()
        .filter(|c| !matches!(c, '\'' | '’' | ' ' | '\u{a0}' | '\u{202f}'))
        .collect();
    let (whole, fraction) = match digits.find(['.', ',']) {
        Some(at) => (&digits[..at], &digits[at + 1..]),
        None => (digits.as_str(), ""),
    };
    let all_digits = |part: &str| part.chars().all(|c| c.is_ascii_digit());
    if whole.is_empty() || !all_digits(whole) || !all_digits(fraction) || fraction.len() > 2 {
        return Err(Invalid);
    }
    let francs: i64 = whole.parse().map_err(|_| Invalid)?;
    let rappen: i64 = format!("{fraction:0<2}").parse().map_err(|_| Invalid)?;
    let total = francs
        .checked_mul(100)
        .and_then(|value| value.checked_add(rappen))
        .ok_or(Invalid)?;
    if total > kalibri_calc::MAX_RAPPEN {
        return Err(Invalid);
    }
    Ok(Some(total))
}

/// A whole number from `min` to `max`: `3`, `1'000`. Empty is `Ok(None)`.
pub fn count(text: &str, min: i32, max: i32) -> Result<Option<i32>, Invalid> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let digits: String = text
        .chars()
        .filter(|c| !matches!(c, '\'' | '’' | '\u{a0}' | '\u{202f}'))
        .collect();
    if !digits.chars().all(|c| c.is_ascii_digit()) {
        return Err(Invalid);
    }
    let value: i32 = digits.parse().map_err(|_| Invalid)?;
    if (min..=max).contains(&value) {
        Ok(Some(value))
    } else {
        Err(Invalid)
    }
}

/// A date: `2024-03-15` (also with a time after it, as an XLSX date cell or an ISO text
/// gives it), `15.03.2024`, `15.3.24` (a two-digit year is 20xx). Empty is `Ok(None)`.
pub fn date(text: &str) -> Result<Option<Date>, Invalid> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let number = |part: &str| -> Result<i32, Invalid> {
        if part.is_empty() || part.len() > 4 || !part.chars().all(|c| c.is_ascii_digit()) {
            return Err(Invalid);
        }
        part.parse().map_err(|_| Invalid)
    };
    let (year, month, day) = if let Some(iso) = text.get(..10).filter(|start| {
        start.len() == 10 && start.as_bytes()[4] == b'-' && start.as_bytes()[7] == b'-'
    }) {
        let rest = &text[10..];
        if !(rest.is_empty() || rest.starts_with('T') || rest.starts_with(' ')) {
            return Err(Invalid);
        }
        (
            number(&iso[..4])?,
            number(&iso[5..7])?,
            number(&iso[8..10])?,
        )
    } else {
        let parts: Vec<&str> = text.split('.').collect();
        let [day, month, year] = parts.as_slice() else {
            return Err(Invalid);
        };
        let year = match year.len() {
            2 => 2000 + number(year)?,
            4 => number(year)?,
            _ => return Err(Invalid),
        };
        (year, number(month)?, number(day)?)
    };
    let month = u8::try_from(month)
        .ok()
        .and_then(|m| Month::try_from(m).ok())
        .ok_or(Invalid)?;
    let day = u8::try_from(day).map_err(|_| Invalid)?;
    Date::from_calendar_date(year, month, day)
        .map(Some)
        .map_err(|_| Invalid)
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;

    #[test]
    fn amounts_are_read_as_written_in_switzerland() {
        for (text, rappen) in [
            ("1250", 125_000),
            ("1250.5", 125_050),
            ("1'250.50", 125_050),
            ("1’250.50", 125_050),
            ("1 250,50", 125_050),
            ("CHF 12.-", 1200),
            ("Fr. 12.50", 1250),
            ("12.50 CHF", 1250),
            ("0.05", 5),
            ("0", 0),
            ("90071992547409.91", 9_007_199_254_740_991),
        ] {
            assert_eq!(amount(text), Ok(Some(rappen)), "{text}");
        }
        assert_eq!(amount(""), Ok(None));
        assert_eq!(amount("  "), Ok(None));
        for text in [
            "-",
            "-5",
            "12.345",
            "1.250,50",
            "abc",
            "12a",
            ".50",
            "90071992547409.92",
            "99999999999999999999",
        ] {
            assert_eq!(amount(text), Err(Invalid), "{text}");
        }
    }

    #[test]
    fn a_dash_or_nothing_is_an_unknown_price() {
        for text in ["", " ", "-", " - ", "–", "—"] {
            assert_eq!(price(text), Ok(None), "{text:?}");
            assert_eq!(per_round(text), Ok(None), "{text:?}");
        }
        assert_eq!(price("24.50"), Ok(Some(2450)));
        assert_eq!(price("CHF 12.-"), Ok(Some(1200)));
        for text in ["--", "-5", "n/a", "12.345"] {
            assert_eq!(price(text), Err(Invalid), "{text}");
        }
    }

    #[test]
    fn a_price_per_round_is_read_to_the_thousandth() {
        for (text, thousandths) in [
            ("0.45", 450),
            ("0.449", 449),
            ("0,5", 500),
            ("1", 1000),
            ("CHF 1.2", 1200),
            ("0.000", 0),
            ("1'000.125", 1_000_125),
        ] {
            assert_eq!(per_round(text), Ok(Some(thousandths)), "{text}");
        }
        for text in ["0.4495", "-0.45", "abc", ".45", "9007199254740.992"] {
            assert_eq!(per_round(text), Err(Invalid), "{text}");
        }
    }

    #[test]
    fn a_box_number_may_carry_its_sign() {
        for (text, number) in [("64", 64), ("#64", 64), ("# 7", 7), ("Nr. 12", 12)] {
            assert_eq!(box_no(text, 999_999), Ok(Some(number)), "{text}");
        }
        assert_eq!(box_no("", 999_999), Ok(None));
        for text in ["0", "1000000", "12a", "1.5", "#"] {
            assert_eq!(box_no(text, 999_999), Err(Invalid), "{text}");
        }
    }

    #[test]
    fn counts_are_whole_numbers_in_range() {
        assert_eq!(count("3", 1, 10), Ok(Some(3)));
        assert_eq!(count("1'000", 1, 1000), Ok(Some(1000)));
        assert_eq!(count("", 1, 10), Ok(None));
        for text in ["0", "11", "2.5", "-1", "x", "99999999999"] {
            assert_eq!(count(text, 1, 10), Err(Invalid), "{text}");
        }
    }

    #[test]
    fn dates_in_iso_and_swiss_form() {
        for (text, day) in [
            ("2024-03-15", date!(2024 - 03 - 15)),
            ("2024-03-15T00:00:00", date!(2024 - 03 - 15)),
            ("2024-03-15 10:30", date!(2024 - 03 - 15)),
            ("15.03.2024", date!(2024 - 03 - 15)),
            ("5.3.2024", date!(2024 - 03 - 05)),
            ("15.3.24", date!(2024 - 03 - 15)),
            ("29.02.2024", date!(2024 - 02 - 29)),
        ] {
            assert_eq!(date(text), Ok(Some(day)), "{text}");
        }
        assert_eq!(date(""), Ok(None));
        for text in [
            "2024-02-30",
            "29.02.2023",
            "15/03/2024",
            "2024-03-15x",
            "15.03.202",
            "45123",
            "März 2024",
            "1.13.2024",
        ] {
            assert_eq!(date(text), Err(Invalid), "{text}");
        }
    }
}
