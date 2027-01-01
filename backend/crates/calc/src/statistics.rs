//! The numbers of the statistics page (`concept/data-model.md` 7.6): cost per shot, the price per round of a
//! purchase, and how long the stock lasts at the pace of the last months.
//!
//! Sums of counts (shots of a year, the stock of a calibre) may be larger than one `integer` column, so counts here
//! are 0 to [`MAX_RAPPEN`], like amounts. Products and sums are made in `i128`.

use crate::money::{CalcError, MAX_COUNT, MAX_RAPPEN, amount, result, round_half_up};

fn sum_count(value: i64) -> Result<i128, CalcError> {
    if (0..=MAX_RAPPEN).contains(&value) {
        Ok(value.into())
    } else {
        Err(CalcError::Rounds)
    }
}

/// What one shot cost, in thousandths of a franc (as a price per round is shown):
/// `round_half_up(cost × 10 / shots)`. `None` without shots: nothing to divide by.
///
/// The cost is that of the rounds taken from boxes (the cost of a session, defective rounds included), the shots are
/// those of the lines that took them; the caller leaves out what has no cost (foreign ammunition, imported history).
pub fn cost_per_shot(cost_rappen: i64, shots: i64) -> Result<Option<i64>, CalcError> {
    let cost = amount(cost_rappen)?;
    let shots = sum_count(shots)?;
    if shots == 0 {
        return Ok(None);
    }
    result(round_half_up(cost * 10, shots)).map(Some)
}

/// The price per round of the boxes of one product in one purchase, in thousandths of a franc: all their prices
/// over all their rounds, `round_half_up(Σ price × 10 / Σ size)`. Each box is `(price_rappen, size)`; boxes without a
/// price are not given. For boxes of one price it is [`crate::price_per_round`] of one box.
pub fn purchase_price_per_round(boxes: &[(i64, i64)]) -> Result<i64, CalcError> {
    if boxes.is_empty() {
        return Err(CalcError::BoxSize);
    }
    let mut price: i128 = 0;
    let mut size: i128 = 0;
    for &(box_price, box_size) in boxes {
        price += amount(box_price)?;
        if !(1..=MAX_COUNT).contains(&box_size) {
            return Err(CalcError::BoxSize);
        }
        size += i128::from(box_size);
        if price > i128::from(MAX_RAPPEN) {
            return Err(CalcError::Amount);
        }
    }
    result(round_half_up(price * 10, size))
}

/// How long the stock lasts at the pace of a period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reach {
    /// Rounds per month on average: `round_half_up(consumed / months)`.
    pub per_month: i64,
    /// Whole months the stock lasts at least: `floor(stock × months / consumed)`; `None` when nothing was consumed
    /// (no pace to go by).
    pub months: Option<i64>,
}

/// The reach of `stock` rounds when `consumed` rounds left the stock in the last `months` months.
pub fn reach(stock: i64, consumed: i64, months: i64) -> Result<Reach, CalcError> {
    let stock = sum_count(stock)?;
    let consumed = sum_count(consumed)?;
    if !(1..=MAX_COUNT).contains(&months) {
        return Err(CalcError::Weight);
    }
    let window = i128::from(months);
    let per_month = result(round_half_up(consumed, window))?;
    let months = if consumed == 0 {
        None
    } else {
        Some(result(stock * window / consumed)?)
    };
    Ok(Reach { per_month, months })
}
