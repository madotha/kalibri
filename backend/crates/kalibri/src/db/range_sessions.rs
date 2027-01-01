//! Shooting sessions (M2.2, `concept/data-model.md` 5): a session with its lines, the boxes each
//! line took, their cost by place in the box's ledger, and the booking that keeps the ledger in
//! step with the lines. Every query takes the [`InventoryId`] of the session. The routes are in
//! [`crate::api::range_sessions`].
//!
//! A line's booking is its `session` movements, one per box. [`rebook`] computes them from the
//! lines with `calc::allocate` (chosen boxes, else the boxes the line had, else oldest first)
//! and replaces the session's movements through [`db::ammo::book_all`] in one statement;
//! [`unbook`] removes them (the trash).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgExecutor};
use time::{Date, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::InventoryId,
    db::{
        self,
        ammo::{BookingError, MovementReason},
        items::iso_date,
    },
    error::ApiError,
};

/// A session as lists show it, without its lines.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SessionSummary {
    pub id: Uuid,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub date: Date,
    pub place_id: Option<Uuid>,
    pub facility_id: Option<Uuid>,
    pub note: Option<String>,
    /// The event (Anlass) the session is part of.
    pub event_id: Option<Uuid>,
    /// How many lines.
    pub lines: i64,
    /// The weapons of the inventory that the lines name, each once.
    pub item_ids: Vec<Uuid>,
    /// The products of the stock that the lines name, each once.
    pub ammo_type_ids: Vec<Uuid>,
    /// Shots of all lines.
    pub shots: i64,
    /// Defective rounds of all lines (not among the shots).
    pub defective: i64,
    /// Rounds of all lines that no box could give: an open task.
    pub unallocated: i64,
    /// A session of the past, imported from the usage sheet: its lines book no stock, also
    /// when it is edited.
    pub history: bool,
    /// Only for a session in the trash: since when (it is gone for good 30 days later).
    #[serde(with = "time::serde::rfc3339::option")]
    pub deleted_at: Option<OffsetDateTime>,
    pub version: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// Live sessions (`trash = false`, newest first) or those in the trash (not older than 30
/// days, the last deleted first); one of them with `id`, those of an event with `event`.
pub async fn summaries(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    trash: bool,
    id: Option<Uuid>,
    event: Option<Uuid>,
) -> Result<Vec<SessionSummary>, sqlx::Error> {
    sqlx::query_as!(
        SessionSummary,
        r#"SELECT s.id, s.date, s.place_id, s.facility_id, s.note, s.event_id,
                  count(l.id) AS "lines!",
                  coalesce(array_agg(DISTINCT l.item_id) FILTER (WHERE l.item_id IS NOT NULL),
                           '{}') AS "item_ids!",
                  coalesce(array_agg(DISTINCT l.ammo_type_id)
                               FILTER (WHERE l.ammo_type_id IS NOT NULL),
                           '{}') AS "ammo_type_ids!",
                  coalesce(sum(l.shots), 0)::int8 AS "shots!",
                  coalesce(sum(l.defective), 0)::int8 AS "defective!",
                  coalesce(sum(l.unallocated), 0)::int8 AS "unallocated!",
                  s.history, s.deleted_at, s.version, s.created_at, s.updated_at
           FROM range_sessions s
           LEFT JOIN session_lines l ON l.session_id = s.id
           WHERE s.inventory_id = $1
             AND CASE WHEN $2 THEN s.deleted_at > now() - interval '30 days'
                      ELSE s.deleted_at IS NULL END
             AND ($3::uuid IS NULL OR s.id = $3)
             AND ($4::uuid IS NULL OR s.event_id = $4)
           GROUP BY s.id
           ORDER BY CASE WHEN $2 THEN s.deleted_at END DESC, s.date DESC, s.created_at DESC,
                    s.id DESC"#,
        scope.get(),
        trash,
        id,
        event,
    )
    .fetch_all(executor)
    .await
}

/// A box chosen for a line ("Schachteln wählen"), with the rounds from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ChosenBox {
    pub box_id: Uuid,
    /// 1 to 1 000 000.
    pub rounds: i32,
}

/// A box a line took rounds from.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LineBox {
    pub box_id: Uuid,
    /// The inventory number ("#64").
    pub box_no: i32,
    pub rounds: i32,
    /// What these rounds cost by their place in the box's ledger (`concept/data-model.md`
    /// 7.1); `null`: the box has no price.
    pub cost_rappen: Option<i64>,
    /// For a chosen box: an older box of the product with rounds left that the line did not
    /// choose (the hint "#61 ist älter"; it never blocks).
    pub older_box_id: Option<Uuid>,
}

/// A line of a session.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SessionLine {
    pub id: Uuid,
    /// A weapon of the inventory, own or borrowed: its round count includes `shots`.
    pub item_id: Option<Uuid>,
    /// A one-off weapon that is not in the inventory.
    pub foreign_weapon: Option<String>,
    /// Ammunition from the stock.
    pub ammo_type_id: Option<Uuid>,
    /// Foreign ammunition (brand and description), not in the stock.
    pub foreign_ammo: Option<String>,
    pub foreign_calibre_id: Option<Uuid>,
    pub shots: i32,
    /// The participant of the event who shot the line (only in a session of an event).
    pub participant_id: Option<Uuid>,
    /// The price of the foreign ammunition of the line, for the settlement of an event.
    pub foreign_price_rappen: Option<i64>,
    /// Rounds that did not fire or could not be used: part of `consumed`, not of `shots`.
    pub defective: i32,
    /// Why they failed; `null`: unknown (or no defective rounds).
    pub defect_cause: Option<String>,
    /// Rounds that leave the stock (the defective ones included).
    pub consumed: i32,
    /// The counts are not exact.
    pub approximate: bool,
    /// Whether the line takes rounds from boxes (stock ammunition).
    pub books_stock: bool,
    /// Rounds that no box could give: an open task until the session is edited.
    pub unallocated: i32,
    /// The boxes the user chose; `null`: the app chose, oldest first.
    pub chosen_boxes: Option<Vec<ChosenBox>>,
    /// The boxes the line took rounds from, in that order (none while in the trash).
    pub boxes: Vec<LineBox>,
    /// Cost of the rounds taken from boxes with a price.
    pub cost_rappen: i64,
    /// A box the line took from has no price.
    pub without_price: bool,
    pub note: Option<String>,
}

/// A session with its lines, as the session page shows it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RangeSession {
    pub id: Uuid,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub date: Date,
    pub place_id: Option<Uuid>,
    pub facility_id: Option<Uuid>,
    pub note: Option<String>,
    /// The ID the form made with its draft.
    pub client_id: Option<Uuid>,
    /// The event (Anlass) the session is part of: each line names a participant. While the
    /// event is final, the session is read-only.
    pub event_id: Option<Uuid>,
    /// A session of the past, imported from the usage sheet: its lines book no stock (no
    /// boxes may be chosen), also when it is edited.
    pub history: bool,
    pub lines: Vec<SessionLine>,
    pub shots: i64,
    /// Defective rounds of all lines.
    pub defective: i64,
    pub unallocated: i64,
    /// Cost of all rounds taken from boxes with a price.
    pub cost_rappen: i64,
    /// Lines that took from a box without a price.
    pub lines_without_price: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub deleted_at: Option<OffsetDateTime>,
    pub version: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

struct LineRow {
    id: Uuid,
    item_id: Option<Uuid>,
    foreign_weapon: Option<String>,
    ammo_type_id: Option<Uuid>,
    foreign_ammo: Option<String>,
    foreign_calibre_id: Option<Uuid>,
    shots: i32,
    participant_id: Option<Uuid>,
    foreign_price_rappen: Option<i64>,
    defective: i32,
    defect_cause: Option<String>,
    consumed: i32,
    approximate: bool,
    books_stock: bool,
    unallocated: i32,
    note: Option<String>,
}

/// The lines of a session, in their order.
async fn line_rows(
    conn: &mut PgConnection,
    scope: InventoryId,
    session: Uuid,
) -> Result<Vec<LineRow>, sqlx::Error> {
    sqlx::query_as!(
        LineRow,
        "SELECT id, item_id, foreign_weapon, ammo_type_id, foreign_ammo, foreign_calibre_id,
                shots, participant_id, foreign_price_rappen, defective, defect_cause, consumed,
                approximate, books_stock, unallocated, note
         FROM session_lines WHERE session_id = $1 AND inventory_id = $2
         ORDER BY sort, id",
        session,
        scope.get(),
    )
    .fetch_all(conn)
    .await
}

/// A `session` movement of a line.
struct Taken {
    id: Uuid,
    line: Uuid,
    box_id: Uuid,
    rounds: i32,
}

/// The session's movements, in the order they were booked.
async fn taken(
    conn: &mut PgConnection,
    scope: InventoryId,
    session: Uuid,
) -> Result<Vec<Taken>, sqlx::Error> {
    sqlx::query_as!(
        Taken,
        r#"SELECT m.id, m.session_line_id AS "line!", m.box_id, m.rounds
           FROM ammo_movements m JOIN session_lines l ON l.id = m.session_line_id
           WHERE l.session_id = $1 AND m.inventory_id = $2
           ORDER BY m.id"#,
        session,
        scope.get(),
    )
    .fetch_all(conn)
    .await
}

/// The boxes chosen for the lines of a session, per line in their order.
async fn choices(
    conn: &mut PgConnection,
    scope: InventoryId,
    session: Uuid,
) -> Result<HashMap<Uuid, Vec<ChosenBox>>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT c.session_line_id, c.box_id, c.rounds
         FROM session_line_boxes c JOIN session_lines l ON l.id = c.session_line_id
         WHERE l.session_id = $1 AND c.inventory_id = $2
         ORDER BY c.session_line_id, c.sort",
        session,
        scope.get(),
    )
    .fetch_all(conn)
    .await?;
    let mut chosen: HashMap<Uuid, Vec<ChosenBox>> = HashMap::new();
    for row in rows {
        chosen
            .entry(row.session_line_id)
            .or_default()
            .push(ChosenBox {
                box_id: row.box_id,
                rounds: row.rounds,
            });
    }
    Ok(chosen)
}

/// A live box of the products of a session, as `calc::allocate` sees it.
struct Candidate {
    id: Uuid,
    ammo_type_id: Uuid,
    purchase_date: Date,
    box_no: i32,
    rounds_initial: i32,
    rounds_remaining: i32,
}

/// The live boxes of `products`, with what each holds for the session: the rounds left, plus
/// what the session's movements `own` took from it (they are replaced), at most its size.
async fn candidates(
    conn: &mut PgConnection,
    scope: InventoryId,
    products: &[Uuid],
    own: &[Taken],
) -> Result<Vec<kalibri_calc::StockBox<Uuid, Date>>, sqlx::Error> {
    let rows = sqlx::query_as!(
        Candidate,
        "SELECT b.id, b.ammo_type_id, p.date AS purchase_date, b.box_no, b.rounds_initial,
                b.rounds_remaining
         FROM ammo_boxes b JOIN purchases p ON p.id = b.purchase_id
         WHERE b.inventory_id = $1 AND b.ammo_type_id = ANY($2) AND b.deleted_at IS NULL
         ORDER BY b.id",
        scope.get(),
        products,
    )
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let back: i64 = own
                .iter()
                .filter(|t| t.box_id == row.id)
                .map(|t| -i64::from(t.rounds))
                .sum();
            let size = i64::from(row.rounds_initial);
            kalibri_calc::StockBox {
                id: row.id,
                product: row.ammo_type_id,
                purchased: row.purchase_date,
                box_no: i64::from(row.box_no),
                size,
                available: (i64::from(row.rounds_remaining) + back).clamp(0, size),
            }
        })
        .collect())
}

fn count(value: i64) -> Result<i32, ApiError> {
    i32::try_from(value).map_err(ApiError::internal)
}

/// Books the session again from its lines: computes the boxes of every stock line except those
/// in `skip` (lines about to be deleted) and replaces all `session` movements of the session in
/// one statement, then records each line's unallocated rounds. A line keeps its chosen boxes,
/// else the boxes it took before, as far as they hold the rounds (`calc::allocate`).
///
/// `409 stock_changed`: a box's ledger cannot take the result (a stock count corrected it
/// past what the session gives back).
pub async fn rebook(
    conn: &mut PgConnection,
    scope: InventoryId,
    session: Uuid,
    date: Date,
    skip: &[Uuid],
) -> Result<(), ApiError> {
    let lines: Vec<LineRow> = line_rows(&mut *conn, scope, session)
        .await?
        .into_iter()
        .filter(|l| l.books_stock && !skip.contains(&l.id))
        .collect();
    let old = taken(&mut *conn, scope, session).await?;
    let chosen = choices(&mut *conn, scope, session).await?;
    let mut products: Vec<Uuid> = lines.iter().filter_map(|l| l.ammo_type_id).collect();
    products.sort_unstable();
    products.dedup();
    let boxes = candidates(&mut *conn, scope, &products, &old).await?;
    let demands: Vec<kalibri_calc::LineDemand<Uuid>> = lines
        .iter()
        .map(|line| kalibri_calc::LineDemand {
            product: line.ammo_type_id.unwrap_or_default(),
            rounds: i64::from(line.consumed),
            chosen: chosen.get(&line.id).map(|boxes| {
                boxes
                    .iter()
                    .map(|c| (c.box_id, i64::from(c.rounds)))
                    .collect()
            }),
            previous: old
                .iter()
                .filter(|t| t.line == line.id)
                .map(|t| t.box_id)
                .collect(),
        })
        .collect();
    let allocations = kalibri_calc::allocate(&boxes, &demands).map_err(ApiError::internal)?;
    let mut bookings = Vec::new();
    let mut ids = Vec::new();
    let mut unallocated = Vec::new();
    for (line, allocation) in lines.iter().zip(&allocations) {
        for (box_id, rounds) in &allocation.takes {
            bookings.push(db::ammo::Booking {
                box_id: *box_id,
                reason: MovementReason::Session,
                rounds: -count(*rounds)?,
                date,
                note: None,
                import_batch_id: None,
                session_line_id: Some(line.id),
            });
        }
        ids.push(line.id);
        unallocated.push(count(allocation.unallocated)?);
    }
    let remove: Vec<Uuid> = old.iter().map(|t| t.id).collect();
    db::ammo::book_all(&mut *conn, scope, &remove, &bookings)
        .await
        .map_err(booking_error)?;
    sqlx::query!(
        "UPDATE session_lines l SET unallocated = u.n
         FROM unnest($2::uuid[], $3::int4[]) AS u(id, n)
         WHERE l.id = u.id AND l.inventory_id = $1",
        scope.get(),
        &ids,
        &unallocated,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Removes every `session` movement of the session (it goes to the trash); the rounds are back
/// in their boxes.
pub async fn unbook(
    conn: &mut PgConnection,
    scope: InventoryId,
    session: Uuid,
) -> Result<(), ApiError> {
    let old = taken(&mut *conn, scope, session).await?;
    let remove: Vec<Uuid> = old.iter().map(|t| t.id).collect();
    db::ammo::book_all(&mut *conn, scope, &remove, &[])
        .await
        .map_err(booking_error)
}

fn booking_error(error: BookingError) -> ApiError {
    match error {
        BookingError::NotFound | BookingError::OutOfBox => ApiError::Conflict("stock_changed"),
        BookingError::Database(error) => error.into(),
    }
}

struct SessionRow {
    id: Uuid,
    date: Date,
    place_id: Option<Uuid>,
    facility_id: Option<Uuid>,
    note: Option<String>,
    client_id: Option<Uuid>,
    event_id: Option<Uuid>,
    history: bool,
    deleted_at: Option<OffsetDateTime>,
    version: i32,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

/// A box with its whole ledger, for the cost of its movements.
struct LedgerRow {
    box_id: Uuid,
    box_no: i32,
    rounds_initial: i32,
    price_rappen: Option<i64>,
    ids: Vec<Uuid>,
    rounds: Vec<i32>,
}

/// The cost of every movement in the given boxes (by its place in the box's ledger,
/// `calc::ledger_costs`; `None` without a price) and the number of each box. The one cost rule
/// of a session's rounds (O-20): its page, the overview and the statistics read it here.
pub async fn movement_costs(
    conn: &mut PgConnection,
    scope: InventoryId,
    box_ids: &[Uuid],
) -> Result<(HashMap<Uuid, Option<i64>>, HashMap<Uuid, i32>), ApiError> {
    let ledgers = sqlx::query_as!(
        LedgerRow,
        r#"SELECT b.id AS box_id, b.box_no, b.rounds_initial, b.price_rappen,
                  ARRAY(SELECT m.id FROM ammo_movements m WHERE m.box_id = b.id
                        ORDER BY m.date, m.created_at, m.id) AS "ids!",
                  ARRAY(SELECT m.rounds FROM ammo_movements m WHERE m.box_id = b.id
                        ORDER BY m.date, m.created_at, m.id) AS "rounds!"
           FROM ammo_boxes b WHERE b.inventory_id = $1 AND b.id = ANY($2)"#,
        scope.get(),
        box_ids,
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut costs: HashMap<Uuid, Option<i64>> = HashMap::new();
    let mut numbers: HashMap<Uuid, i32> = HashMap::new();
    for ledger in &ledgers {
        numbers.insert(ledger.box_id, ledger.box_no);
        let rounds: Vec<i64> = ledger.rounds.iter().map(|&r| i64::from(r)).collect();
        let each = match ledger.price_rappen {
            Some(price) => {
                kalibri_calc::ledger_costs(price, i64::from(ledger.rounds_initial), &rounds)
                    .map_err(ApiError::internal)?
                    .into_iter()
                    .map(Some)
                    .collect()
            }
            None => vec![None; rounds.len()],
        };
        for (movement, cost) in ledger.ids.iter().zip(each) {
            costs.insert(*movement, cost);
        }
    }
    Ok((costs, numbers))
}

/// The live boxes of the products of lines with chosen boxes, as the session sees them.
async fn chosen_stock(
    conn: &mut PgConnection,
    scope: InventoryId,
    rows: &[LineRow],
    chosen: &HashMap<Uuid, Vec<ChosenBox>>,
    own: &[Taken],
) -> Result<Vec<kalibri_calc::StockBox<Uuid, Date>>, ApiError> {
    let mut products: Vec<Uuid> = rows
        .iter()
        .filter(|l| chosen.contains_key(&l.id))
        .filter_map(|l| l.ammo_type_id)
        .collect();
    products.sort_unstable();
    products.dedup();
    if products.is_empty() {
        return Ok(Vec::new());
    }
    Ok(candidates(conn, scope, &products, own).await?)
}

/// Shots, defective rounds, unallocated rounds and lines with a box without price, of all lines.
fn totals(lines: &[SessionLine]) -> [i64; 4] {
    let sum = |of: fn(&SessionLine) -> i64| lines.iter().map(of).sum::<i64>();
    [
        sum(|l| l.shots.into()),
        sum(|l| l.defective.into()),
        sum(|l| l.unallocated.into()),
        sum(|l| l.without_price.into()),
    ]
}

async fn session_row(
    conn: &mut PgConnection,
    scope: InventoryId,
    id: Uuid,
    trash: Option<bool>,
) -> Result<Option<SessionRow>, sqlx::Error> {
    sqlx::query_as!(
        SessionRow,
        "SELECT id, date, place_id, facility_id, note, client_id, event_id, history, deleted_at,
                version, created_at, updated_at
         FROM range_sessions
         WHERE id = $1 AND inventory_id = $2
           AND CASE WHEN $3::bool IS NULL THEN true
                    WHEN $3 THEN deleted_at > now() - interval '30 days'
                    ELSE deleted_at IS NULL END",
        id,
        scope.get(),
        trash,
    )
    .fetch_optional(conn)
    .await
}

/// One session with its lines, also one in the trash (`trash`: only there, not older than 30
/// days; else only a live one). `None`: no such session of the inventory.
pub async fn detail(
    conn: &mut PgConnection,
    scope: InventoryId,
    id: Uuid,
    trash: Option<bool>,
) -> Result<Option<RangeSession>, ApiError> {
    let Some(row) = session_row(&mut *conn, scope, id, trash).await? else {
        return Ok(None);
    };
    let rows = line_rows(&mut *conn, scope, id).await?;
    let own = taken(&mut *conn, scope, id).await?;
    let chosen = choices(&mut *conn, scope, id).await?;
    let box_ids: Vec<Uuid> = own.iter().map(|t| t.box_id).collect();
    let (costs, numbers) = movement_costs(&mut *conn, scope, &box_ids).await?;
    // The hint for chosen boxes, against the stock as the session sees it.
    let stock = if row.deleted_at.is_none() {
        chosen_stock(&mut *conn, scope, &rows, &chosen, &own).await?
    } else {
        Vec::new()
    };
    let mut lines = Vec::with_capacity(rows.len());
    let mut session_costs = Vec::new();
    for line in rows {
        let chosen_boxes = chosen.get(&line.id).cloned();
        let chosen_ids: Vec<Uuid> = chosen_boxes.iter().flatten().map(|c| c.box_id).collect();
        let mut boxes = Vec::new();
        let mut line_costs = Vec::new();
        let mut without_price = false;
        for t in own.iter().filter(|t| t.line == line.id) {
            let cost = costs.get(&t.id).copied().flatten();
            match cost {
                Some(cost) => line_costs.push(cost),
                None => without_price = true,
            }
            let older_box_id = if chosen_ids.contains(&t.box_id) {
                kalibri_calc::older_box(&stock, &chosen_ids, &t.box_id)
            } else {
                None
            };
            boxes.push(LineBox {
                box_id: t.box_id,
                box_no: numbers.get(&t.box_id).copied().unwrap_or_default(),
                rounds: -t.rounds,
                cost_rappen: cost,
                older_box_id,
            });
        }
        let cost_rappen = kalibri_calc::total(&line_costs).map_err(ApiError::internal)?;
        session_costs.push(cost_rappen);
        lines.push(SessionLine {
            id: line.id,
            item_id: line.item_id,
            foreign_weapon: line.foreign_weapon,
            ammo_type_id: line.ammo_type_id,
            foreign_ammo: line.foreign_ammo,
            foreign_calibre_id: line.foreign_calibre_id,
            shots: line.shots,
            participant_id: line.participant_id,
            foreign_price_rappen: line.foreign_price_rappen,
            defective: line.defective,
            defect_cause: line.defect_cause,
            consumed: line.consumed,
            approximate: line.approximate,
            books_stock: line.books_stock,
            unallocated: line.unallocated,
            chosen_boxes,
            boxes,
            cost_rappen,
            without_price,
            note: line.note,
        });
    }
    let [shots, defective, unallocated, lines_without_price] = totals(&lines);
    Ok(Some(RangeSession {
        id: row.id,
        date: row.date,
        place_id: row.place_id,
        facility_id: row.facility_id,
        note: row.note,
        client_id: row.client_id,
        event_id: row.event_id,
        history: row.history,
        lines,
        shots,
        defective,
        unallocated,
        cost_rappen: kalibri_calc::total(&session_costs).map_err(ApiError::internal)?,
        lines_without_price,
        deleted_at: row.deleted_at,
        version: row.version,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }))
}

/// Deletes for good the sessions that have been in the trash for more than 30 days (their
/// lines and chosen boxes go with them; their movements went when they were put there). There
/// is no job runner yet: it runs whenever a session goes to the trash.
pub async fn purge_trash(conn: &mut PgConnection, scope: InventoryId) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM range_sessions
         WHERE inventory_id = $1 AND deleted_at <= now() - interval '30 days'",
        scope.get(),
    )
    .execute(conn)
    .await?;
    Ok(())
}
