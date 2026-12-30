//! Which boxes a session line takes its rounds from (`concept/data-model.md` 7.5), what the
//! line consumes by default, and what the rounds of a box cost by their place in its ledger.
//!
//! Boxes and products are named by a key `K` (a UUID on the server, a string in the browser and
//! the vectors), purchase dates by any ordered value `D` (a date on the server, `YYYY-MM-DD`
//! text in the browser).

use crate::money::{CalcError, MAX_COUNT, cost_of_rounds};

/// A box that can give rounds to the lines of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StockBox<K, D> {
    pub id: K,
    /// The product (Munitionssorte) of the box.
    pub product: K,
    /// The purchase date.
    pub purchased: D,
    pub box_no: i64,
    /// Rounds in the full box.
    pub size: i64,
    /// Rounds the session may take: what is in the box now, plus what this session took from it
    /// before (when it is saved again).
    pub available: i64,
}

/// What a line of a session takes from the stock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineDemand<K> {
    pub product: K,
    /// The rounds that leave the stock (`consumed`).
    pub rounds: i64,
    /// The boxes the user chose, with the rounds from each (they add up to `rounds`); `None`:
    /// the app chooses.
    pub chosen: Option<Vec<(K, i64)>>,
    /// The boxes this line took from when it was saved before, in that order: an edit keeps
    /// them as far as they still hold the rounds.
    pub previous: Vec<K>,
}

/// The boxes of one line and what is left over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineAllocation<K> {
    /// (box, rounds) in the order they are taken; no box twice, no zero.
    pub takes: Vec<(K, i64)>,
    /// Rounds no box could give (`unallocated`): shown as an open task.
    pub unallocated: i64,
}

/// What a line consumes (`concept/data-model.md` 7.5): the typed number, else the shots plus
/// the defective rounds, and for reusable ammunition (bolts, arrows) only the defective ones
/// (only what was lost or broken leaves the stock, R-21). Defective rounds always leave the
/// stock, so a typed number below them is refused (`defective`); a sum above the largest count
/// too (`rounds`).
pub fn consumed(
    shots: i64,
    defective: i64,
    typed: Option<i64>,
    reusable: bool,
) -> Result<i64, CalcError> {
    let count = |n: i64| {
        if (0..=MAX_COUNT).contains(&n) {
            Ok(n)
        } else {
            Err(CalcError::Rounds)
        }
    };
    count(shots)?;
    count(defective)?;
    match typed {
        Some(n) if count(n)? < defective => Err(CalcError::Defective),
        Some(n) => Ok(n),
        None if reusable => Ok(defective),
        // Both are at most MAX_COUNT: the sum fits an i64.
        None => count(shots + defective),
    }
}

/// The order "oldest first" among boxes with rounds left: open boxes before sealed ones (a
/// started box is finished first), then purchase date, then number, then ID. `left` is what
/// each box holds at this point.
fn oldest_first<K: Ord, D: Ord>(
    boxes: &[StockBox<K, D>],
    left: &[i64],
    of: &[usize],
) -> Vec<usize> {
    let mut order: Vec<usize> = of.iter().copied().filter(|&i| left[i] > 0).collect();
    order.sort_by(|&a, &b| {
        let (x, y) = (&boxes[a], &boxes[b]);
        (left[a] >= x.size)
            .cmp(&(left[b] >= y.size))
            .then_with(|| x.purchased.cmp(&y.purchased))
            .then_with(|| x.box_no.cmp(&y.box_no))
            .then_with(|| x.id.cmp(&y.id))
    });
    order
}

fn checked<K, D>(boxes: &[StockBox<K, D>], lines: &[LineDemand<K>]) -> Result<(), CalcError>
where
    K: Ord,
{
    for b in boxes {
        if !(1..=MAX_COUNT).contains(&b.size) {
            return Err(CalcError::BoxSize);
        }
        if !(0..=b.size).contains(&b.available) {
            return Err(CalcError::Rounds);
        }
    }
    for line in lines {
        if !(0..=MAX_COUNT).contains(&line.rounds) {
            return Err(CalcError::Rounds);
        }
        if let Some(chosen) = &line.chosen {
            let mut sum = 0;
            for (index, (key, rounds)) in chosen.iter().enumerate() {
                if !(1..=MAX_COUNT).contains(rounds) {
                    return Err(CalcError::Rounds);
                }
                if chosen[..index].iter().any(|(other, _)| other == key) {
                    return Err(CalcError::ChosenTwice);
                }
                sum += rounds;
            }
            if sum != line.rounds {
                return Err(CalcError::ChosenSum);
            }
        }
    }
    Ok(())
}

/// The boxes of every line of a session.
///
/// - Lines with chosen boxes come first, in their order: each box gives what was chosen, as far
///   as it holds it; the rest is unallocated (a box emptied by a later session in the meantime).
/// - Then the other lines, in their order: first the boxes the line took before, in that order,
///   then the product's other boxes oldest first, as they are at that point (a box an earlier
///   line started counts as open). What no box of the product holds is unallocated.
///
/// A chosen box that is not among `boxes` (another product, or gone) gives nothing.
pub fn allocate<K, D>(
    boxes: &[StockBox<K, D>],
    lines: &[LineDemand<K>],
) -> Result<Vec<LineAllocation<K>>, CalcError>
where
    K: Ord + Clone,
    D: Ord,
{
    checked(boxes, lines)?;
    let mut left: Vec<i64> = boxes.iter().map(|b| b.available).collect();
    let mut result: Vec<Option<LineAllocation<K>>> = vec![None; lines.len()];
    let find = |key: &K, product: &K| {
        boxes
            .iter()
            .position(|b| &b.id == key && &b.product == product)
    };
    for (index, line) in lines.iter().enumerate() {
        let Some(chosen) = &line.chosen else {
            continue;
        };
        let mut takes = Vec::new();
        let mut unallocated = 0;
        for (key, rounds) in chosen {
            let take = find(key, &line.product).map_or(0, |i| {
                let take = (*rounds).min(left[i]);
                left[i] -= take;
                take
            });
            if take > 0 {
                takes.push((key.clone(), take));
            }
            unallocated += rounds - take;
        }
        result[index] = Some(LineAllocation { takes, unallocated });
    }
    for (index, line) in lines.iter().enumerate() {
        if line.chosen.is_some() {
            continue;
        }
        let mut sequence: Vec<usize> = Vec::new();
        for key in &line.previous {
            if let Some(i) = find(key, &line.product)
                && !sequence.contains(&i)
            {
                sequence.push(i);
            }
        }
        let rest: Vec<usize> = (0..boxes.len())
            .filter(|i| boxes[*i].product == line.product && !sequence.contains(i))
            .collect();
        sequence.extend(oldest_first(boxes, &left, &rest));
        let mut need = line.rounds;
        let mut takes = Vec::new();
        for i in sequence {
            if need == 0 {
                break;
            }
            let take = need.min(left[i]);
            if take > 0 {
                left[i] -= take;
                need -= take;
                takes.push((boxes[i].id.clone(), take));
            }
        }
        result[index] = Some(LineAllocation {
            takes,
            unallocated: need,
        });
    }
    Ok(result.into_iter().flatten().collect())
}

/// For the hint "#61 ist älter": the oldest box of the same product that holds rounds, is not
/// among `chosen`, and comes before `box_id` oldest first. Choosing a newer box never blocks
/// (F-3).
pub fn older_box<K, D>(boxes: &[StockBox<K, D>], chosen: &[K], box_id: &K) -> Option<K>
where
    K: Ord + Clone,
    D: Ord,
{
    let at = boxes.iter().position(|b| &b.id == box_id)?;
    let left: Vec<i64> = boxes.iter().map(|b| b.available).collect();
    let same: Vec<usize> = (0..boxes.len())
        .filter(|&i| boxes[i].product == boxes[at].product)
        .collect();
    let mut with_chosen = left.clone();
    // The chosen box itself counts with its rounds, also when it holds none any more.
    with_chosen[at] = with_chosen[at].max(1);
    let order = oldest_first(boxes, &with_chosen, &same);
    order
        .into_iter()
        .take_while(|&i| i != at)
        .find(|&i| !chosen.contains(&boxes[i].id))
        .map(|i| boxes[i].id.clone())
}

/// The cost of each movement of a box, by its place in the box's ledger (`concept/data-model.md`
/// 7.1): `rounds` are the movements in the order of the ledger (date, then booking), signed. A
/// movement that takes `n` rounds after the earlier ones took `before` costs
/// `first(before + n) − first(before)`; `before` is held within the box, so a ledger that runs
/// out of order still gives every movement a cost. A movement that puts rounds back costs 0.
///
/// Together the parts of a box add up to its price. Taking out an earlier part (deleting or
/// editing a session) moves each later part by at most one Rappen.
pub fn ledger_costs(price_rappen: i64, size: i64, rounds: &[i64]) -> Result<Vec<i64>, CalcError> {
    // The price and the size are checked first, also for a ledger without movements.
    cost_of_rounds(price_rappen, size, 0, 0)?;
    let mut costs = Vec::with_capacity(rounds.len());
    let mut used: i64 = 0;
    for &moved in rounds {
        if moved < -size || moved > size {
            return Err(CalcError::Rounds);
        }
        if moved < 0 {
            let n = -moved;
            let before = used.clamp(0, size - n);
            costs.push(cost_of_rounds(price_rappen, size, before, n)?);
        } else {
            costs.push(0);
        }
        used -= moved;
    }
    Ok(costs)
}
