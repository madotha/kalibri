//! The settlement of an event (`concept/data-model.md` 7.3): who pays what for the ammunition,
//! the preparation and the other costs, in whole Rappen.
//!
//! Participants and boxes are named by their place in the event's lists: participant `0` is the
//! first column. Every line gives its total and one share per participant; the shares of a line
//! add up to its total, so its checksum is 0. A line that cannot be split (nobody with a weight)
//! carries the error instead of shares: the page asks for another split, and the checksum shows
//! the amount nobody carries yet.

use crate::money::{
    CalcError, MAX_COUNT, amount, cost_of_rounds, result, round_half_up, split, total,
};

/// A box that lines of the event took rounds from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettlementBox {
    /// The box price in Rappen (the purchase price, or one typed for the event); `None`: the box
    /// has no price. It then costs 0 and is flagged, never silently.
    pub price_rappen: Option<i64>,
    /// Rounds in the full box.
    pub size: i64,
}

/// Where the rounds of a line came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AmmoSource {
    /// From boxes of the stock: (place in [`Event::boxes`], rounds), as booked. The rounds are
    /// what the line consumed, defective rounds included.
    Stock(Vec<(usize, i64)>),
    /// Foreign ammunition with its price for the line, if one was typed (else 0).
    Foreign(Option<i64>),
}

/// A line of a session of the event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShotLine {
    pub participant: usize,
    /// The shots, the weight of a split by shots; defective rounds are not among them.
    pub shots: i64,
    pub source: AmmoSource,
}

/// The section of a cost line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    /// "Dienstleistungen": the range rent and similar.
    Service,
    /// "Sonstiges".
    Other,
}

/// How a cost line is shared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Split {
    /// By the shots of all participants (the default).
    ByShots,
    /// In equal parts among the participants ticked here, one tick per participant.
    Equal(Vec<bool>),
    /// Amounts typed per participant; the line's total is their sum.
    Direct(Vec<i64>),
}

/// A cost line of the sections "Dienstleistungen" and "Sonstiges".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CostLine {
    pub section: Section,
    /// The quantity in thousandths (1.5 h is 1500); not used by [`Split::Direct`].
    pub quantity_milli: i64,
    /// The price of one unit in Rappen; not used by [`Split::Direct`].
    pub unit_price_rappen: i64,
    pub split: Split,
}

/// What a settlement is calculated from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// The number of participants, the user included.
    pub participants: usize,
    /// The user's place among them (`is_self`).
    pub self_index: usize,
    /// "Mich einbeziehen": whether the user's shots count when the preparation is split.
    pub include_self: bool,
    pub boxes: Vec<SettlementBox>,
    pub lines: Vec<ShotLine>,
    /// The amount of each weapon of the inventory used at the event (`event_prep_rates`).
    pub prep_rates: Vec<i64>,
    pub cost_lines: Vec<CostLine>,
}

/// A line of the settlement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shares {
    pub total: i64,
    /// One share per participant.
    pub shares: Vec<i64>,
    /// The sum of the shares minus the total: 0, unless the line has an error.
    pub checksum: i64,
    /// Why the line could not be split ([`CalcError::NoWeight`]); its shares are then 0.
    pub error: Option<CalcError>,
}

/// The ammunition of one box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoxShares {
    /// The rounds each participant took from the box at the event.
    pub rounds: Vec<i64>,
    /// The box has no price and rounds were taken from it.
    pub without_price: bool,
    pub line: Shares,
}

/// A sum of lines: a subtotal of a section, or the total.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sum {
    pub total: i64,
    pub shares: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subtotals {
    pub ammunition: Sum,
    pub preparation: Sum,
    pub services: Sum,
    pub other: Sum,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settlement {
    /// The shots of each participant, foreign ammunition included.
    pub shots: Vec<i64>,
    /// One per box of [`Event::boxes`], in that order.
    pub boxes: Vec<BoxShares>,
    /// The lines of foreign ammunition: (place in [`Event::lines`], its line).
    pub foreign: Vec<(usize, Shares)>,
    /// `None` when no weapon has an amount row.
    pub preparation: Option<Shares>,
    /// One per cost line, in the order of [`Event::cost_lines`].
    pub cost_lines: Vec<Shares>,
    pub subtotals: Subtotals,
    pub total: Sum,
    /// The sum of all shares minus the total: 0 when every line could be split.
    pub checksum: i64,
    /// No line has an error.
    pub complete: bool,
}

/// The total of a cost line: `quantity × unit price`, to the nearest Rappen, a half upwards.
pub fn line_total(quantity_milli: i64, unit_price_rappen: i64) -> Result<i64, CalcError> {
    result(round_half_up(
        amount(quantity_milli)? * amount(unit_price_rappen)?,
        1000,
    ))
}

/// A line from its total and shares (the checksum follows from them).
fn line(total: i64, shares: Vec<i64>, error: Option<CalcError>) -> Shares {
    // The shares of a line add up to its total, to a checked sum (direct) or to 0 (an error):
    // no overflow.
    let checksum = shares.iter().sum::<i64>() - total;
    Shares {
        total,
        shares,
        checksum,
        error,
    }
}

/// `total` split by `weights` (7.2); weights that add up to 0 make a line with that error.
fn by_weights(total: i64, weights: &[i64]) -> Result<Shares, CalcError> {
    match split(total, weights) {
        Ok(shares) => Ok(line(total, shares, None)),
        Err(CalcError::NoWeight) => Ok(line(
            total,
            vec![0; weights.len()],
            Some(CalcError::NoWeight),
        )),
        Err(error) => Err(error),
    }
}

/// Adds up rows of (total, shares), column by column.
fn sum<'a>(
    rows: impl IntoIterator<Item = (i64, &'a [i64])>,
    participants: usize,
) -> Result<Sum, CalcError> {
    let mut totals = Vec::new();
    let mut columns = vec![Vec::new(); participants];
    for (row_total, shares) in rows {
        totals.push(row_total);
        for (column, &share) in columns.iter_mut().zip(shares) {
            column.push(share);
        }
    }
    Ok(Sum {
        total: total(&totals)?,
        shares: columns.iter().map(|c| total(c)).collect::<Result<_, _>>()?,
    })
}

fn rows<'a>(lines: impl IntoIterator<Item = &'a Shares>) -> impl Iterator<Item = (i64, &'a [i64])> {
    lines.into_iter().map(|l| (l.total, l.shares.as_slice()))
}

fn checked(event: &Event) -> Result<(), CalcError> {
    let n = event.participants;
    if n == 0 || event.self_index >= n {
        return Err(CalcError::Reference);
    }
    for b in &event.boxes {
        if !(1..=MAX_COUNT).contains(&b.size) {
            return Err(CalcError::BoxSize);
        }
        if let Some(price) = b.price_rappen {
            amount(price)?;
        }
    }
    for l in &event.lines {
        if l.participant >= n {
            return Err(CalcError::Reference);
        }
        if !(0..=MAX_COUNT).contains(&l.shots) {
            return Err(CalcError::Rounds);
        }
        match &l.source {
            AmmoSource::Stock(takes) => {
                for &(at, rounds) in takes {
                    if at >= event.boxes.len() {
                        return Err(CalcError::Reference);
                    }
                    if !(1..=MAX_COUNT).contains(&rounds) {
                        return Err(CalcError::Rounds);
                    }
                }
            }
            AmmoSource::Foreign(Some(price)) => {
                amount(*price)?;
            }
            AmmoSource::Foreign(None) => {}
        }
    }
    for c in &event.cost_lines {
        match &c.split {
            Split::Equal(ticks) if ticks.len() != n => return Err(CalcError::Reference),
            Split::Direct(amounts) if amounts.len() != n => return Err(CalcError::Reference),
            _ => {}
        }
    }
    Ok(())
}

/// The lines of foreign ammunition: (place in [`Event::lines`], its line).
type ForeignLines = Vec<(usize, Shares)>;

/// The ammunition lines: one per box, and one per line of foreign ammunition.
fn ammunition(event: &Event) -> Result<(Vec<BoxShares>, ForeignLines), CalcError> {
    let n = event.participants;
    // Rounds per box and participant; a box holds at most MAX_COUNT, so the sums are checked
    // against its size as they grow.
    let mut rounds = vec![vec![0_i64; n]; event.boxes.len()];
    let mut used = vec![0_i64; event.boxes.len()];
    let mut foreign = Vec::new();
    for (index, l) in event.lines.iter().enumerate() {
        match &l.source {
            AmmoSource::Stock(takes) => {
                for &(at, r) in takes {
                    used[at] += r;
                    if used[at] > event.boxes[at].size {
                        return Err(CalcError::Rounds);
                    }
                    rounds[at][l.participant] += r;
                }
            }
            AmmoSource::Foreign(price) => {
                let price = price.unwrap_or(0);
                let mut shares = vec![0; n];
                shares[l.participant] = price;
                foreign.push((index, line(price, shares, None)));
            }
        }
    }
    let mut boxes = Vec::with_capacity(event.boxes.len());
    for ((b, rounds), &used) in event.boxes.iter().zip(rounds).zip(&used) {
        let line = if used == 0 {
            line(0, vec![0; n], None)
        } else {
            let cost = match b.price_rappen {
                Some(price) => cost_of_rounds(price, b.size, 0, used)?,
                None => 0,
            };
            by_weights(cost, &rounds)?
        };
        boxes.push(BoxShares {
            without_price: b.price_rappen.is_none() && used > 0,
            rounds,
            line,
        });
    }
    Ok((boxes, foreign))
}

/// The settlement of an event.
///
/// - Ammunition, per box: the cost of the rounds taken from it at the event, counted from 0
///   ([`cost_of_rounds`] with `before = 0`, 7.1), split by the rounds each participant took
///   (defective rounds included: the shooter pays them). A box without price costs 0 and is
///   flagged; a box no line took from gives a row of zeros.
/// - Ammunition, foreign: the line's price, or 0, to the line's participant.
/// - Preparation: the sum of the amounts per weapon, split by shots; with "mich einbeziehen" off
///   the user's weight is 0. No line without amounts.
/// - Cost lines: `quantity × unit price` ([`line_total`]) split by shots or equally among the
///   ticked participants, or the typed amounts.
///
/// Weights that add up to 0 (nobody with a weight shot, nobody ticked) are an error of that line
/// only, also for a total of 0 (7.2). Anything outside the bounds refuses the whole settlement.
pub fn settle(event: &Event) -> Result<Settlement, CalcError> {
    checked(event)?;
    let n = event.participants;

    let mut shots = vec![0_i64; n];
    for l in &event.lines {
        // Both are at most MAX_COUNT: the sum fits an i64 and is checked at once.
        shots[l.participant] += l.shots;
        if shots[l.participant] > MAX_COUNT {
            return Err(CalcError::Rounds);
        }
    }

    let (boxes, foreign) = ammunition(event)?;

    let preparation = if event.prep_rates.is_empty() {
        None
    } else {
        let mut weights = shots.clone();
        if !event.include_self {
            weights[event.self_index] = 0;
        }
        Some(by_weights(total(&event.prep_rates)?, &weights)?)
    };

    let mut cost_lines = Vec::with_capacity(event.cost_lines.len());
    for c in &event.cost_lines {
        cost_lines.push(match &c.split {
            Split::Direct(amounts) => line(total(amounts)?, amounts.clone(), None),
            Split::ByShots => {
                by_weights(line_total(c.quantity_milli, c.unit_price_rappen)?, &shots)?
            }
            Split::Equal(ticks) => {
                let weights: Vec<i64> = ticks.iter().map(|&t| i64::from(t)).collect();
                by_weights(line_total(c.quantity_milli, c.unit_price_rappen)?, &weights)?
            }
        });
    }

    let ammunition_lines: Vec<&Shares> = boxes
        .iter()
        .map(|b| &b.line)
        .chain(foreign.iter().map(|(_, l)| l))
        .collect();
    let in_section = |section: Section| {
        event
            .cost_lines
            .iter()
            .zip(&cost_lines)
            .filter(move |(c, _)| c.section == section)
            .map(|(_, l)| l)
    };
    let subtotals = Subtotals {
        ammunition: sum(rows(ammunition_lines.iter().copied()), n)?,
        preparation: sum(rows(preparation.iter()), n)?,
        services: sum(rows(in_section(Section::Service)), n)?,
        other: sum(rows(in_section(Section::Other)), n)?,
    };
    let all = sum(
        [
            &subtotals.ammunition,
            &subtotals.preparation,
            &subtotals.services,
            &subtotals.other,
        ]
        .map(|s| (s.total, s.shares.as_slice())),
        n,
    )?;
    // Each column is at most MAX_RAPPEN, but many of them may not fit an i64 together.
    let checksum = i64::try_from(
        all.shares.iter().map(|&s| i128::from(s)).sum::<i128>() - i128::from(all.total),
    )
    .map_err(|_| CalcError::Amount)?;
    let complete = ammunition_lines
        .iter()
        .copied()
        .chain(preparation.iter())
        .chain(&cost_lines)
        .all(|l| l.error.is_none());
    Ok(Settlement {
        shots,
        boxes,
        foreign,
        preparation,
        cost_lines,
        subtotals,
        total: all,
        checksum,
        complete,
    })
}
