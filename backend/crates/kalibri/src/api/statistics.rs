//! `GET /statistics` (M4.1, R-12, B-13, `concept/data-model.md` 7.6): the numbers of the statistics page in one
//! answer: cost per session and per shot, shots per month and calibre, the price per round of every purchase per
//! product, and the reach of the stock per calibre at the pace of the last 12 months.
//!
//! - [`CurrentInventory`] only; every query is bound to its ID, so another inventory's sessions and boxes never
//!   count.
//! - The cost of a session is the one cost rule (O-20): its movements by their place in the box's ledger, read
//!   through [`db::range_sessions::movement_costs`] like the session's page and the overview.
//! - No class A value and no name: IDs, dates, counts and amounts. Like every API answer it is `no-store`; the
//!   service worker never keeps it (`frontend/src/lib/pwa/cache-rules.ts`).

use std::collections::HashMap;

use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};
use time::{Date, Duration, Month};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    access::CurrentInventory,
    api::{ammo::stock_of, extract::ApiQuery, mounts::today},
    db::{self, items::iso_date},
    error::{ApiError, ProblemDoc},
    web::AppState,
};

/// The months the pace of the reach is taken from.
pub const PACE_MONTHS: u8 = 12;

#[derive(Debug, Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct StatisticsQuery {
    /// A calendar year (1 to 9999). Without: the 12 months up to `today`, this month included.
    pub year: Option<i32>,
    /// The browser's day (`YYYY-MM-DD`), which the last 12 months and the reach end on; the server's (UTC) if not
    /// named.
    #[serde(default, with = "iso_date::option")]
    #[param(value_type = Option<String>, format = Date)]
    pub today: Option<Date>,
}

/// The period the sessions are counted in: a calendar year, or the 12 months up to today.
#[derive(Debug, Serialize, ToSchema)]
pub struct Period {
    /// The year asked for; `null`: the 12 months up to `until`.
    pub year: Option<i32>,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub from: Date,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub until: Date,
}

/// One month of the period.
#[derive(Debug, Serialize, ToSchema)]
pub struct MonthStats {
    pub year: i32,
    /// 1 to 12.
    pub month: u8,
    pub sessions: i64,
    /// Shots of all lines.
    pub shots: i64,
    /// Shots of the lines that took rounds from the stock: what `cost_rappen` paid for.
    pub stock_shots: i64,
    /// What the sessions' rounds from boxes with a price cost.
    pub cost_rappen: i64,
    /// Some rounds are not in the cost: a box without a price, or unallocated rounds.
    pub cost_incomplete: bool,
}

/// The shots of one calibre in the months of the period.
#[derive(Debug, Serialize, ToSchema)]
pub struct CalibreShots {
    /// `null`: foreign ammunition without a calibre.
    pub calibre_id: Option<Uuid>,
    /// All of the period.
    pub shots: i64,
    /// Per month, in the order of `months`.
    pub months: Vec<i64>,
}

/// A session of the period with what it cost.
#[derive(Debug, Serialize, ToSchema)]
pub struct SessionStats {
    pub id: Uuid,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub date: Date,
    pub place_id: Option<Uuid>,
    pub facility_id: Option<Uuid>,
    /// Shots of all lines.
    pub shots: i64,
    /// Shots of the lines that took rounds from the stock.
    pub stock_shots: i64,
    /// Defective rounds of all lines: in the cost, not among the shots.
    pub defective: i64,
    /// As on the session's page; `null`: it took from no box (imported, foreign ammunition only).
    pub cost_rappen: Option<i64>,
    /// Some rounds are not in `cost_rappen`: a box without a price, or unallocated rounds.
    pub cost_incomplete: bool,
    /// `cost_rappen` per stock shot, in thousandths of a franc (`calc::cost_per_shot`); `null` without cost or
    /// stock shots.
    pub cost_per_shot_millis: Option<i64>,
}

/// The sessions of the period added up.
#[derive(Debug, Serialize, ToSchema)]
pub struct StatsTotals {
    pub sessions: i64,
    pub shots: i64,
    pub stock_shots: i64,
    pub defective: i64,
    pub cost_rappen: i64,
    pub cost_incomplete: bool,
    /// `cost_rappen` per stock shot, in thousandths of a franc; `null` without stock shots.
    pub cost_per_shot_millis: Option<i64>,
}

/// The price per round of one purchase of a product.
#[derive(Debug, Serialize, ToSchema)]
pub struct PricePoint {
    pub purchase_id: Uuid,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub date: Date,
    /// Boxes of the product with a price in the purchase.
    pub boxes: i64,
    /// Their rounds.
    pub rounds: i64,
    /// Their prices added up.
    pub price_rappen: i64,
    /// `calc::purchase_price_per_round`, in thousandths of a franc.
    pub per_round_millis: i64,
}

/// The prices of one product over time.
#[derive(Debug, Serialize, ToSchema)]
pub struct ProductPrices {
    pub ammo_type_id: Uuid,
    /// Oldest first.
    pub points: Vec<PricePoint>,
}

/// How long the stock of a calibre lasts.
#[derive(Debug, Serialize, ToSchema)]
pub struct CalibreReach {
    pub calibre_id: Uuid,
    /// Rounds left, as `GET /ammo/stock`.
    pub rounds: i64,
    /// Rounds of the calibre's products the sessions of the pace's months consumed.
    pub consumed: i64,
    /// Rounds per month on average.
    pub per_month: i64,
    /// Whole months the rounds last at least at that pace (`calc::reach`); `null`: nothing consumed.
    pub months: Option<i64>,
}

/// The reach of the stock.
#[derive(Debug, Serialize, ToSchema)]
pub struct StockReach {
    /// The pace is taken from the sessions dated `from` to `until`: the last 12 months.
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub from: Date,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub until: Date,
    /// The calibres with rounds left or consumed, the shortest reach first, then those without a pace.
    pub calibres: Vec<CalibreReach>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Statistics {
    pub period: Period,
    /// The years with sessions, newest first.
    pub years: Vec<i32>,
    /// Every month of the period, oldest first.
    pub months: Vec<MonthStats>,
    /// Shots per calibre and month; calibres with shots in the period only, the most shots first.
    pub calibres: Vec<CalibreShots>,
    /// The sessions of the period, newest first.
    pub sessions: Vec<SessionStats>,
    pub totals: StatsTotals,
    /// Per product with a price, the price per round of each purchase (all time, not only the period).
    pub prices: Vec<ProductPrices>,
    pub reach: StockReach,
}

fn calc(error: kalibri_calc::CalcError) -> ApiError {
    ApiError::internal(error)
}

fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// The same day a year before; 28 February for 29 February.
fn year_before(day: Date) -> Date {
    let year = day.year() - 1;
    day.replace_year(year)
        .or_else(|_| Date::from_calendar_date(year, day.month(), 28))
        .unwrap_or(day)
}

/// The first day of the month `back` months before the month of `day`.
fn month_start(day: Date, back: u8) -> Date {
    let mut year = day.year();
    let mut month = day.month();
    for _ in 0..back {
        if month == Month::January {
            year -= 1;
        }
        month = month.previous();
    }
    Date::from_calendar_date(year, month, 1).unwrap_or(day)
}

/// The period of the query.
fn period(query: &StatisticsQuery, today: Date) -> Result<Period, ApiError> {
    match query.year {
        Some(year) => {
            let bounds = (1..=9999)
                .contains(&year)
                .then(|| {
                    Some((
                        Date::from_calendar_date(year, Month::January, 1).ok()?,
                        Date::from_calendar_date(year, Month::December, 31).ok()?,
                    ))
                })
                .flatten()
                .ok_or_else(|| ApiError::field("year", "invalid"))?;
            Ok(Period {
                year: Some(year),
                from: bounds.0,
                until: bounds.1,
            })
        }
        None => Ok(Period {
            year: None,
            from: month_start(today, PACE_MONTHS - 1),
            until: today,
        }),
    }
}

/// `GET /statistics`: cost per session and shot, shots per calibre and month, prices per round over time, reach.
#[utoipa::path(
    get,
    path = "/statistics",
    operation_id = "get_statistics",
    tag = "inventory",
    params(StatisticsQuery),
    responses(
        (status = 200, description = "The statistics of the inventory for a year or the last 12 months; no class A value, no names", body = Statistics),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`year`: `invalid`; `query`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn get(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiQuery(query): ApiQuery<StatisticsQuery>,
) -> Result<Json<Statistics>, ApiError> {
    let scope = inventory.id();
    let today = query.today.unwrap_or_else(today);
    let period = period(&query, today)?;
    let pace_from = year_before(today)
        .checked_add(Duration::DAY)
        .unwrap_or(today);

    let mut tx = state.pool.begin().await?;
    let years = db::statistics::years(&mut *tx, scope).await?;
    let rows = db::statistics::sessions(&mut *tx, scope, period.from, period.until).await?;
    let movements =
        db::statistics::session_movements(&mut *tx, scope, period.from, period.until).await?;
    let mut box_ids: Vec<Uuid> = movements.iter().map(|m| m.box_id).collect();
    box_ids.sort_unstable();
    box_ids.dedup();
    let (costs, _) = db::range_sessions::movement_costs(&mut tx, scope, &box_ids).await?;
    let by_calibre =
        db::statistics::shots_by_calibre(&mut *tx, scope, period.from, period.until).await?;
    let consumed = db::statistics::consumed_by_calibre(&mut *tx, scope, pace_from, today).await?;
    let stock = stock_of(&mut tx, scope).await?;
    let purchases = db::statistics::priced_purchases(&mut *tx, scope).await?;
    tx.commit().await?;

    // The cost of each session: its movements' costs; a movement of a box without a price makes it incomplete.
    let mut session_costs: HashMap<Uuid, (Vec<i64>, bool)> = HashMap::new();
    for movement in &movements {
        let entry = session_costs.entry(movement.session_id).or_default();
        match costs.get(&movement.id).copied().flatten() {
            Some(cost) => entry.0.push(cost),
            None => entry.1 = true,
        }
    }
    let mut sessions = Vec::with_capacity(rows.len());
    for row in rows {
        let (cost_rappen, without_price) = match session_costs.get(&row.id) {
            Some((parts, without_price)) => (
                Some(kalibri_calc::total(parts).map_err(calc)?),
                *without_price,
            ),
            None => (None, false),
        };
        let cost_per_shot_millis = match cost_rappen {
            Some(cost) => kalibri_calc::cost_per_shot(cost, row.stock_shots).map_err(calc)?,
            None => None,
        };
        sessions.push(SessionStats {
            id: row.id,
            date: row.date,
            place_id: row.place_id,
            facility_id: row.facility_id,
            shots: row.shots,
            stock_shots: row.stock_shots,
            defective: row.defective,
            cost_rappen,
            cost_incomplete: without_price || row.unallocated > 0,
            cost_per_shot_millis,
        });
    }

    let totals = totals(&sessions)?;
    let months = months(&period, &sessions)?;
    let calibres = calibre_shots(&months, by_calibre);
    let prices = prices(purchases)?;
    let reach = reach(&stock.calibres, &consumed, pace_from, today)?;
    Ok(Json(Statistics {
        period,
        years,
        months,
        calibres,
        sessions,
        totals,
        prices,
        reach,
    }))
}

fn totals(sessions: &[SessionStats]) -> Result<StatsTotals, ApiError> {
    let costs: Vec<i64> = sessions.iter().filter_map(|s| s.cost_rappen).collect();
    let cost_rappen = kalibri_calc::total(&costs).map_err(calc)?;
    let stock_shots = sessions.iter().map(|s| s.stock_shots).sum();
    Ok(StatsTotals {
        sessions: count(sessions.len()),
        shots: sessions.iter().map(|s| s.shots).sum(),
        stock_shots,
        defective: sessions.iter().map(|s| s.defective).sum(),
        cost_rappen,
        cost_incomplete: sessions.iter().any(|s| s.cost_incomplete),
        cost_per_shot_millis: kalibri_calc::cost_per_shot(cost_rappen, stock_shots)
            .map_err(calc)?,
    })
}

/// Every month of the period with its sessions added up.
fn months(period: &Period, sessions: &[SessionStats]) -> Result<Vec<MonthStats>, ApiError> {
    let mut result = Vec::new();
    let mut start = month_start(period.from, 0);
    while start <= period.until {
        let of: Vec<&SessionStats> = sessions
            .iter()
            .filter(|s| s.date.year() == start.year() && s.date.month() == start.month())
            .collect();
        let costs: Vec<i64> = of.iter().filter_map(|s| s.cost_rappen).collect();
        result.push(MonthStats {
            year: start.year(),
            month: start.month().into(),
            sessions: count(of.len()),
            shots: of.iter().map(|s| s.shots).sum(),
            stock_shots: of.iter().map(|s| s.stock_shots).sum(),
            cost_rappen: kalibri_calc::total(&costs).map_err(calc)?,
            cost_incomplete: of.iter().any(|s| s.cost_incomplete),
        });
        let (year, month) = if start.month() == Month::December {
            (start.year() + 1, Month::January)
        } else {
            (start.year(), start.month().next())
        };
        match Date::from_calendar_date(year, month, 1) {
            Ok(next) => start = next,
            Err(_) => break,
        }
    }
    Ok(result)
}

fn calibre_shots(
    months: &[MonthStats],
    rows: Vec<db::statistics::CalibreMonth>,
) -> Vec<CalibreShots> {
    let mut calibres: Vec<CalibreShots> = Vec::new();
    for row in rows {
        let Some(index) = months
            .iter()
            .position(|m| m.year == row.month.year() && m.month == u8::from(row.month.month()))
        else {
            continue;
        };
        let at = calibres
            .iter()
            .position(|c| c.calibre_id == row.calibre_id)
            .unwrap_or_else(|| {
                calibres.push(CalibreShots {
                    calibre_id: row.calibre_id,
                    shots: 0,
                    months: vec![0; months.len()],
                });
                calibres.len() - 1
            });
        calibres[at].months[index] += row.shots;
        calibres[at].shots += row.shots;
    }
    // The most shots first; a known calibre before the unknown one, then by ID for a stable order.
    calibres.sort_by(|a, b| {
        b.shots
            .cmp(&a.shots)
            .then(b.calibre_id.is_some().cmp(&a.calibre_id.is_some()))
            .then(a.calibre_id.cmp(&b.calibre_id))
    });
    calibres
}

fn prices(purchases: Vec<db::statistics::PricedPurchase>) -> Result<Vec<ProductPrices>, ApiError> {
    let mut products: Vec<ProductPrices> = Vec::new();
    for purchase in purchases {
        let boxes: Vec<(i64, i64)> = purchase
            .prices
            .iter()
            .zip(&purchase.sizes)
            .map(|(&price, &size)| (price, i64::from(size)))
            .collect();
        let point = PricePoint {
            purchase_id: purchase.purchase_id,
            date: purchase.date,
            boxes: count(boxes.len()),
            rounds: boxes.iter().map(|b| b.1).sum(),
            price_rappen: kalibri_calc::total(&purchase.prices).map_err(calc)?,
            per_round_millis: kalibri_calc::purchase_price_per_round(&boxes).map_err(calc)?,
        };
        match products.last_mut() {
            Some(last) if last.ammo_type_id == purchase.ammo_type_id => last.points.push(point),
            _ => products.push(ProductPrices {
                ammo_type_id: purchase.ammo_type_id,
                points: vec![point],
            }),
        }
    }
    Ok(products)
}

fn reach(
    stock: &[crate::api::ammo::CalibreStock],
    consumed: &[db::statistics::CalibreConsumed],
    from: Date,
    until: Date,
) -> Result<StockReach, ApiError> {
    let mut calibres = Vec::new();
    let mut add = |calibre_id: Uuid, rounds: i64, consumed: i64| -> Result<(), ApiError> {
        let reach = kalibri_calc::reach(rounds, consumed, i64::from(PACE_MONTHS)).map_err(calc)?;
        calibres.push(CalibreReach {
            calibre_id,
            rounds,
            consumed,
            per_month: reach.per_month,
            months: reach.months,
        });
        Ok(())
    };
    for calibre in stock.iter().filter(|c| c.rounds > 0) {
        let used = consumed
            .iter()
            .find(|c| c.calibre_id == calibre.calibre_id)
            .map_or(0, |c| c.consumed);
        add(calibre.calibre_id, calibre.rounds, used)?;
    }
    // Consumed, and nothing left.
    for used in consumed {
        if !stock
            .iter()
            .any(|c| c.calibre_id == used.calibre_id && c.rounds > 0)
        {
            add(used.calibre_id, 0, used.consumed)?;
        }
    }
    // The shortest reach first; those without a pace last, the most rounds first.
    calibres.sort_by(|a, b| {
        match (a.months, b.months) {
            (Some(x), Some(y)) => x.cmp(&y).then(b.consumed.cmp(&a.consumed)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => b.rounds.cmp(&a.rounds),
        }
        .then(a.calibre_id.cmp(&b.calibre_id))
    });
    Ok(StockReach {
        from,
        until,
        calibres,
    })
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;

    #[test]
    fn a_year_before_is_the_same_day_or_the_28th_of_february() {
        assert_eq!(year_before(date!(2027 - 01 - 01)), date!(2026 - 01 - 01));
        assert_eq!(year_before(date!(2028 - 02 - 29)), date!(2027 - 02 - 28));
    }

    #[test]
    fn the_last_12_months_start_on_the_first_of_the_month_11_months_before() {
        assert_eq!(
            month_start(date!(2027 - 01 - 01), 11),
            date!(2026 - 02 - 01)
        );
        assert_eq!(
            month_start(date!(2026 - 12 - 31), 11),
            date!(2026 - 01 - 01)
        );
        assert_eq!(month_start(date!(2026 - 03 - 15), 0), date!(2026 - 03 - 01));
    }

    #[test]
    fn a_year_out_of_range_is_invalid() {
        for year in [0, 10_000, -1] {
            let query = StatisticsQuery {
                year: Some(year),
                today: None,
            };
            assert!(period(&query, date!(2027 - 01 - 01)).is_err());
        }
    }
}
