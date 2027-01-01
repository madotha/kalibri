//! The calculations: pure functions, no I/O, no floating point (`scripts/float-check.sh` refuses it here).
//!
//! The rules are those of `concept/data-model.md` 7. The browser has a copy for its previews
//! (`frontend/src/lib/calc/money.ts`, `allocation.ts`, `settlement.ts`); both run the vectors in `testdata/calc/`.
//! The statistics (`statistics.rs`) have no preview: only the server computes them, against their vectors.

#![forbid(clippy::float_arithmetic)]

mod allocation;
mod money;
mod settlement;
mod statistics;

pub use allocation::{
    LineAllocation, LineDemand, StockBox, allocate, consumed, ledger_costs, older_box,
};
pub use money::{
    CalcError, MAX_COUNT, MAX_RAPPEN, box_price, cost_of_rounds, price_per_round, split, total,
};
pub use settlement::{
    AmmoSource, BoxShares, CostLine, Event, Section, Settlement, SettlementBox, Shares, ShotLine,
    Split, Subtotals, Sum, line_total, settle,
};
pub use statistics::{Reach, cost_per_shot, purchase_price_per_round, reach};
