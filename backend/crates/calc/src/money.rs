//! Money in whole Rappen. A price per round is given in thousandths of a franc (a tenth of a Rappen), as it is
//! shown: 0.345 CHF is 345.
//!
//! Every input is checked against the bounds below, so no step can overflow: products and sums are made in `i128`,
//! and a result above [`MAX_RAPPEN`] is refused.

/// The largest amount: 2^53 − 1, the last whole number the browser counts exactly.
pub const MAX_RAPPEN: i64 = 9_007_199_254_740_991;

/// The largest count of rounds or shots, and the largest weight: that of an `integer` column.
pub const MAX_COUNT: i64 = 2_147_483_647;

/// Why something cannot be calculated. [`CalcError::code`] is the same in the browser's copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalcError {
    /// An amount, given or resulting, is below 0 or above [`MAX_RAPPEN`].
    Amount,
    /// A box holds 1 to [`MAX_COUNT`] rounds.
    BoxSize,
    /// Rounds below 0, or more than the box holds.
    Rounds,
    /// A weight below 0 or above [`MAX_COUNT`].
    Weight,
    /// The weights add up to 0 (also: there are none), so there is nobody to split among.
    NoWeight,
    /// The rounds of the chosen boxes do not add up to the line's.
    ChosenSum,
    /// A box chosen twice for one line.
    ChosenTwice,
    /// A line consumes fewer rounds than it names as defective.
    Defective,
    /// A participant or box that is not in the event, or a list per participant of another length.
    Reference,
}

impl CalcError {
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Amount => "amount",
            Self::BoxSize => "box_size",
            Self::Rounds => "rounds",
            Self::Weight => "weight",
            Self::NoWeight => "no_weight",
            Self::ChosenSum => "chosen_sum",
            Self::ChosenTwice => "chosen_twice",
            Self::Defective => "defective",
            Self::Reference => "reference",
        }
    }
}

impl std::fmt::Display for CalcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for CalcError {}

pub(crate) fn amount(value: i64) -> Result<i128, CalcError> {
    if (0..=MAX_RAPPEN).contains(&value) {
        Ok(value.into())
    } else {
        Err(CalcError::Amount)
    }
}

fn box_size(value: i64) -> Result<i128, CalcError> {
    if (1..=MAX_COUNT).contains(&value) {
        Ok(value.into())
    } else {
        Err(CalcError::BoxSize)
    }
}

pub(crate) fn result(value: i128) -> Result<i64, CalcError> {
    match i64::try_from(value) {
        Ok(value) if value <= MAX_RAPPEN => Ok(value),
        _ => Err(CalcError::Amount),
    }
}

/// `numerator / denominator` to the nearest whole number, a half upwards; neither is negative.
pub(crate) fn round_half_up(numerator: i128, denominator: i128) -> i128 {
    (2 * numerator + denominator) / (2 * denominator)
}

/// The cost of `rounds` rounds of a box, after `before` rounds of it have been counted already.
///
/// The first `k` rounds of a box cost `round_half_up(price × k / size)`; a part of the box costs the difference
/// between its end and its start. So parts that follow each other add up to the box price exactly, however the box
/// is cut. `before = 0` is "n rounds of this box" on their own, as a settlement line counts them.
pub fn cost_of_rounds(
    price_rappen: i64,
    size: i64,
    before: i64,
    rounds: i64,
) -> Result<i64, CalcError> {
    let price = amount(price_rappen)?;
    let size = box_size(size)?;
    let before = i128::from(before);
    let rounds = i128::from(rounds);
    // `before > size - rounds` instead of `before + rounds > size`: the bounds come first.
    if before < 0 || rounds < 0 || rounds > size || before > size - rounds {
        return Err(CalcError::Rounds);
    }
    let first = |k: i128| round_half_up(price * k, size);
    result(first(before + rounds) - first(before))
}

/// The box price from a typed price per round (thousandths of a franc), rounded to whole Rappen.
pub fn box_price(per_round: i64, size: i64) -> Result<i64, CalcError> {
    let per_round = amount(per_round)?;
    result(round_half_up(per_round * box_size(size)?, 10))
}

/// The price per round of a box in thousandths of a franc, for the screen; it is never stored. For a box of 10
/// rounds or more it gives back the price per round that [`box_price`] was given.
pub fn price_per_round(price_rappen: i64, size: i64) -> Result<i64, CalcError> {
    let price = amount(price_rappen)?;
    result(round_half_up(price * 10, box_size(size)?))
}

/// The sum of amounts (a value total of the inventory). Every amount and the sum are 0 to [`MAX_RAPPEN`]; none
/// gives 0.
pub fn total(amounts: &[i64]) -> Result<i64, CalcError> {
    let mut sum: i128 = 0;
    for &value in amounts {
        sum += amount(value)?;
        if sum > i128::from(MAX_RAPPEN) {
            return Err(CalcError::Amount);
        }
    }
    result(sum)
}

/// Splits `total` by whole-number weights (largest remainder). The shares are in the order of the weights and add up
/// to `total`.
///
/// Each part gets `floor(total × weight / sum)`; the Rappen left over go one each to the parts with the largest
/// remainder, **ties to the earlier part**. A weight of 0 gets 0. Weights that add up to 0 are an error, also for a
/// total of 0.
pub fn split(total: i64, weights: &[i64]) -> Result<Vec<i64>, CalcError> {
    let total = amount(total)?;
    if weights.iter().any(|w| !(0..=MAX_COUNT).contains(w)) {
        return Err(CalcError::Weight);
    }
    let sum: i128 = weights.iter().map(|&w| i128::from(w)).sum();
    if sum == 0 {
        return Err(CalcError::NoWeight);
    }
    let mut shares = Vec::with_capacity(weights.len());
    let mut remainders = Vec::with_capacity(weights.len());
    let mut left = total;
    for (index, &weight) in weights.iter().enumerate() {
        let product = total * i128::from(weight);
        shares.push(product / sum);
        remainders.push((product % sum, index));
        left -= product / sum;
    }
    // Largest remainder first; the sort is stable, so equal remainders keep their order.
    remainders.sort_by_key(|&(remainder, _)| std::cmp::Reverse(remainder));
    // Fewer Rappen are left than there are parts with a remainder.
    let left = usize::try_from(left).map_err(|_| CalcError::Amount)?;
    for &(_, index) in remainders.iter().take(left) {
        shares[index] += 1;
    }
    shares.into_iter().map(result).collect()
}
