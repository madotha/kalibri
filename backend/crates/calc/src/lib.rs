//! The calculations: pure functions, no I/O, no floating point (`scripts/float-check.sh` refuses it here).
//!
//! The rules are those of `concept/data-model.md` 7. The browser has a copy for its previews
//! (`frontend/src/lib/calc/money.ts`); both run the vectors in `testdata/calc/`.

#![forbid(clippy::float_arithmetic)]

mod money;

pub use money::{
    CalcError, MAX_COUNT, MAX_RAPPEN, box_price, cost_of_rounds, price_per_round, split, total,
};
