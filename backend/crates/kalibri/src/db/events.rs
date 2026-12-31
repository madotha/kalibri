//! Events (Anlässe, M3.2, `concept/data-model.md` 6 and 7.3): an event with its participants,
//! its sessions, the preparation amount per weapon, the cost lines and their shares, the prices
//! typed for one event, and the settlement calculated from them with `calc::settle`. Every
//! query takes the [`InventoryId`] of the session. The routes are in [`crate::api::events`].
//!
//! - The settlement is calculated when read from the live sessions of the event (their lines
//!   and the boxes their movements took from) and is never stored, except as the snapshot of a
//!   final event: then it is read from there, so later changes of prices, boxes or lists do not
//!   change it.
//! - Participants and boxes are handed to `calc` by their place in lists: participants in
//!   their order on the event, boxes by product and number.
//! - [`sessions_changed`] keeps `event_prep_rates` in step with the weapons used and gives the
//!   event a new `version` after every write of one of its sessions.

use std::collections::HashMap;

use kalibri_calc::{AmmoSource, CalcError};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgExecutor};
use time::{Date, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::InventoryId,
    db::{
        items::iso_date,
        range_sessions::{self, SessionSummary},
    },
    error::ApiError,
};

/// `draft` (Entwurf: editable, the settlement is calculated when read) or `final`
/// (abgeschlossen: read-only, the settlement is the snapshot).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum EventStatus {
    Draft,
    Final,
}

/// The section of a cost line: `service` (Dienstleistungen, the range rent and similar) or
/// `other` (Sonstiges).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum CostSection {
    Service,
    Other,
}

/// How a cost line is shared: `by_shots` (the default), `equal` among the ticked participants,
/// or `direct` (amounts typed per participant).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum CostSplit {
    #[default]
    ByShots,
    Equal,
    Direct,
}

/// An event as lists show it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EventSummary {
    pub id: Uuid,
    pub name: String,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub date: Date,
    pub place_id: Option<Uuid>,
    pub facility_id: Option<Uuid>,
    pub status: EventStatus,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finalised_at: Option<OffsetDateTime>,
    /// How many participants, the user included.
    pub participants: i64,
    /// Sessions of the event that are not in the trash.
    pub sessions: i64,
    /// Shots of all their lines.
    pub shots: i64,
    /// A final event: the participants other than the user who have something to pay.
    pub payers: Option<i64>,
    /// A final event: those of them not yet ticked "bezahlt" ("offen: 2 von 3").
    pub unpaid: Option<i64>,
    /// Only for an event in the trash: since when.
    #[serde(with = "time::serde::rfc3339::option")]
    pub deleted_at: Option<OffsetDateTime>,
    pub version: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

struct SummaryRow {
    id: Uuid,
    name: String,
    date: Date,
    place_id: Option<Uuid>,
    facility_id: Option<Uuid>,
    status: EventStatus,
    finalised_at: Option<OffsetDateTime>,
    participants: i64,
    sessions: i64,
    shots: i64,
    deleted_at: Option<OffsetDateTime>,
    version: i32,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

/// Live events (`trash = false`, newest first) or those in the trash (not older than 30 days,
/// the last deleted first); one of them with `id`.
pub async fn summaries(
    conn: &mut PgConnection,
    scope: InventoryId,
    trash: bool,
    id: Option<Uuid>,
) -> Result<Vec<EventSummary>, ApiError> {
    let rows = sqlx::query_as!(
        SummaryRow,
        r#"SELECT e.id, e.name, e.date, e.place_id, e.facility_id,
                  e.status AS "status: EventStatus", e.finalised_at,
                  (SELECT count(*) FROM event_participants p WHERE p.event_id = e.id)
                      AS "participants!",
                  (SELECT count(*) FROM range_sessions s
                   WHERE s.event_id = e.id AND s.deleted_at IS NULL) AS "sessions!",
                  (SELECT coalesce(sum(l.shots), 0)::int8 FROM session_lines l
                   JOIN range_sessions s ON s.id = l.session_id
                   WHERE s.event_id = e.id AND s.deleted_at IS NULL) AS "shots!",
                  e.deleted_at, e.version, e.created_at, e.updated_at
           FROM events e
           WHERE e.inventory_id = $1
             AND CASE WHEN $2 THEN e.deleted_at > now() - interval '30 days'
                      ELSE e.deleted_at IS NULL END
             AND ($3::uuid IS NULL OR e.id = $3)
           ORDER BY CASE WHEN $2 THEN e.deleted_at END DESC, e.date DESC, e.created_at DESC,
                    e.id DESC"#,
        scope.get(),
        trash,
        id,
    )
    .fetch_all(&mut *conn)
    .await?;
    let finals: Vec<Uuid> = rows
        .iter()
        .filter(|r| r.status == EventStatus::Final)
        .map(|r| r.id)
        .collect();
    let mut open: HashMap<Uuid, (i64, i64)> = HashMap::new();
    if !finals.is_empty() {
        let snapshots = sqlx::query!(
            r#"SELECT id, snapshot AS "snapshot!" FROM events
               WHERE inventory_id = $1 AND id = ANY($2) AND snapshot IS NOT NULL"#,
            scope.get(),
            &finals,
        )
        .fetch_all(&mut *conn)
        .await?;
        let participants = sqlx::query!(
            "SELECT event_id, id, is_self, paid_on FROM event_participants
             WHERE inventory_id = $1 AND event_id = ANY($2)",
            scope.get(),
            &finals,
        )
        .fetch_all(&mut *conn)
        .await?;
        for row in snapshots {
            let view: SettlementView =
                serde_json::from_value(row.snapshot).map_err(ApiError::internal)?;
            let mut payers = 0;
            let mut unpaid = 0;
            for (index, participant) in view.participant_ids.iter().enumerate() {
                let Some(p) = participants
                    .iter()
                    .find(|p| p.event_id == row.id && p.id == *participant)
                else {
                    continue;
                };
                if !p.is_self && view.total.shares.get(index).is_some_and(|&s| s > 0) {
                    payers += 1;
                    if p.paid_on.is_none() {
                        unpaid += 1;
                    }
                }
            }
            open.insert(row.id, (payers, unpaid));
        }
    }
    Ok(rows
        .into_iter()
        .map(|r| {
            let counts = open.get(&r.id).copied();
            EventSummary {
                id: r.id,
                name: r.name,
                date: r.date,
                place_id: r.place_id,
                facility_id: r.facility_id,
                status: r.status,
                finalised_at: r.finalised_at,
                participants: r.participants,
                sessions: r.sessions,
                shots: r.shots,
                payers: counts.map(|c| c.0),
                unpaid: counts.map(|c| c.1),
                deleted_at: r.deleted_at,
                version: r.version,
                created_at: r.created_at,
                updated_at: r.updated_at,
            }
        })
        .collect())
}

/// A participant of an event, in the order of the columns.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Participant {
    pub id: Uuid,
    /// `null` for the user ("Ich").
    pub name: Option<String>,
    pub is_self: bool,
    /// "bezahlt": when the money arrived.
    #[serde(with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub paid_on: Option<Date>,
    /// Session lines that name the participant (also in the trash): while there are any, the
    /// participant cannot be removed.
    pub lines: i64,
}

/// The preparation amount of a weapon of the inventory used at the event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PrepRate {
    pub item_id: Uuid,
    /// 0 to 2^53 − 1.
    pub rate_rappen: i64,
}

/// A price typed for one event for a box ("Preis für diesen Anlass").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct BoxPrice {
    pub box_id: Uuid,
    /// The box price in Rappen for this event, 0 to 2^53 − 1.
    pub price_rappen: i64,
}

/// A cost line of the sections "Dienstleistungen" and "Sonstiges".
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CostLine {
    pub id: Uuid,
    pub section: CostSection,
    pub description: String,
    /// Thousandths (1.5 h is 1500).
    pub quantity_milli: i64,
    pub unit_price_rappen: i64,
    /// `quantity × unit price` to the Rappen; for `direct` the sum of the amounts.
    pub total_rappen: i64,
    pub split: CostSplit,
    /// `equal`: ticked, one per participant in their order.
    pub included: Vec<bool>,
    /// `direct`: the typed amounts, one per participant in their order.
    pub amounts: Vec<i64>,
}

/// An event with everything it is settled from, and its settlement.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Event {
    pub id: Uuid,
    pub name: String,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub date: Date,
    pub place_id: Option<Uuid>,
    pub facility_id: Option<Uuid>,
    pub note: Option<String>,
    pub status: EventStatus,
    /// "Mich einbeziehen": whether the user's shots count when the preparation is split.
    pub prep_include_self: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finalised_at: Option<OffsetDateTime>,
    pub client_id: Option<Uuid>,
    pub participants: Vec<Participant>,
    /// One per weapon of the inventory that has a line with shots in the event.
    pub prep_rates: Vec<PrepRate>,
    pub cost_lines: Vec<CostLine>,
    pub box_prices: Vec<BoxPrice>,
    /// The sessions of the event that are not in the trash.
    pub sessions: Vec<SessionSummary>,
    /// Calculated from the sessions and lines (a draft), or as frozen when the event was
    /// finalised (a final event). `null` when it cannot be calculated (`settlement_error`).
    pub settlement: Option<SettlementView>,
    /// Why the settlement cannot be calculated at all (a number out of bounds): `amount`,
    /// `rounds`, `weight`, `reference`.
    pub settlement_error: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub deleted_at: Option<OffsetDateTime>,
    pub version: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// A line of the settlement: its total and one share per participant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct LineShares {
    pub total_rappen: i64,
    /// One per participant, in their order.
    pub shares: Vec<i64>,
    /// Sum of the shares minus the total: 0, unless the line has an error.
    pub checksum: i64,
    /// `no_weight`: nobody to split among (nobody with a weight shot, nobody ticked); the
    /// shares are 0 and the page asks for another split.
    pub error: Option<String>,
}

/// A subtotal or the total: per participant and in all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SumShares {
    pub total_rappen: i64,
    pub shares: Vec<i64>,
}

/// The ammunition of one box at the event, with the box as the old sheet showed it (Stück,
/// Verschleiss, Noch verfügbar).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SettlementBox {
    pub box_id: Uuid,
    pub box_no: i32,
    pub product: String,
    pub manufacturer: String,
    pub calibre: String,
    /// Stück.
    pub rounds_initial: i32,
    /// Verschleiss: used so far, by every session.
    pub rounds_used: i32,
    /// Noch verfügbar.
    pub rounds_remaining: i32,
    /// The price the settlement counts: typed for the event, else the box's; `null`: none.
    pub price_rappen: Option<i64>,
    /// The price was typed for this event.
    pub price_typed: bool,
    /// Rounds each participant took from the box at the event (defective ones included).
    pub rounds: Vec<i64>,
    /// Rounds were taken and the box has no price: it costs 0 here until a price is typed.
    pub without_price: bool,
    pub line: LineShares,
}

/// A line of foreign ammunition: its price goes to the line's participant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SettlementForeign {
    pub session_id: Uuid,
    pub line_id: Uuid,
    pub foreign_ammo: String,
    pub line: LineShares,
}

/// A cost line as it was settled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SettlementCostLine {
    pub cost_line_id: Uuid,
    pub section: CostSection,
    pub description: String,
    pub quantity_milli: i64,
    pub unit_price_rappen: i64,
    pub split: CostSplit,
    pub line: LineShares,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SettlementSubtotals {
    /// Munition.
    pub ammunition: SumShares,
    /// Material bereitstellen / Reinigung.
    pub preparation: SumShares,
    /// Dienstleistungen.
    pub services: SumShares,
    /// Sonstiges.
    pub other: SumShares,
}

/// The settlement of an event (`concept/data-model.md` 7.3), and what it was calculated from;
/// the snapshot of a final event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SettlementView {
    /// The participants of the columns, in their order.
    pub participant_ids: Vec<Uuid>,
    /// "mich einbeziehen" as it was.
    pub prep_include_self: bool,
    /// Shots per participant (foreign ammunition included, defective rounds not).
    pub shots: Vec<i64>,
    pub boxes: Vec<SettlementBox>,
    pub foreign: Vec<SettlementForeign>,
    /// The amounts per weapon that the preparation adds up.
    pub preparation_rates: Vec<PrepRate>,
    /// `null` when no weapon has an amount row.
    pub preparation: Option<LineShares>,
    pub cost_lines: Vec<SettlementCostLine>,
    pub subtotals: SettlementSubtotals,
    pub total: SumShares,
    /// Sum of all shares minus the total: 0 when every line could be split.
    pub checksum: i64,
    /// Rounds of the event's lines that no box gave: they have no cost here.
    pub unallocated: i64,
    /// No line has an error and no rounds are unallocated.
    pub complete: bool,
}

struct EventRow {
    id: Uuid,
    name: String,
    date: Date,
    place_id: Option<Uuid>,
    facility_id: Option<Uuid>,
    note: Option<String>,
    status: EventStatus,
    prep_include_self: bool,
    finalised_at: Option<OffsetDateTime>,
    snapshot: Option<serde_json::Value>,
    client_id: Option<Uuid>,
    deleted_at: Option<OffsetDateTime>,
    version: i32,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

/// The participants of an event, in their order.
pub async fn participants(
    conn: &mut PgConnection,
    scope: InventoryId,
    event: Uuid,
) -> Result<Vec<Participant>, sqlx::Error> {
    sqlx::query_as!(
        Participant,
        r#"SELECT p.id, p.name, p.is_self, p.paid_on,
                  (SELECT count(*) FROM session_lines l WHERE l.participant_id = p.id) AS "lines!"
           FROM event_participants p
           WHERE p.event_id = $1 AND p.inventory_id = $2
           ORDER BY p.sort, p.id"#,
        event,
        scope.get(),
    )
    .fetch_all(conn)
    .await
}

async fn prep_rates(
    conn: &mut PgConnection,
    scope: InventoryId,
    event: Uuid,
) -> Result<Vec<PrepRate>, sqlx::Error> {
    sqlx::query_as!(
        PrepRate,
        "SELECT item_id, rate_rappen FROM event_prep_rates
         WHERE event_id = $1 AND inventory_id = $2
         ORDER BY created_at, item_id",
        event,
        scope.get(),
    )
    .fetch_all(conn)
    .await
}

struct CostLineRow {
    id: Uuid,
    section: CostSection,
    description: String,
    quantity_milli: i64,
    unit_price_rappen: i64,
    total_rappen: i64,
    split: CostSplit,
}

/// The cost lines of an event in their order, with one tick and amount per participant.
pub async fn cost_lines(
    conn: &mut PgConnection,
    scope: InventoryId,
    event: Uuid,
    participants: &[Participant],
) -> Result<Vec<CostLine>, sqlx::Error> {
    let rows = sqlx::query_as!(
        CostLineRow,
        r#"SELECT id, section AS "section: CostSection", description,
                  (quantity * 1000)::int8 AS "quantity_milli!", unit_price_rappen, total_rappen,
                  split AS "split: CostSplit"
           FROM cost_lines WHERE event_id = $1 AND inventory_id = $2
           ORDER BY sort, id"#,
        event,
        scope.get(),
    )
    .fetch_all(&mut *conn)
    .await?;
    let shares = sqlx::query!(
        "SELECT line_id, participant_id, included, amount_rappen FROM cost_shares
         WHERE event_id = $1 AND inventory_id = $2",
        event,
        scope.get(),
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let share = |p: &Participant| {
                shares
                    .iter()
                    .find(|s| s.line_id == row.id && s.participant_id == p.id)
            };
            CostLine {
                included: participants
                    .iter()
                    .map(|p| share(p).is_some_and(|s| s.included))
                    .collect(),
                amounts: participants
                    .iter()
                    .map(|p| share(p).and_then(|s| s.amount_rappen).unwrap_or(0))
                    .collect(),
                id: row.id,
                section: row.section,
                description: row.description,
                quantity_milli: row.quantity_milli,
                unit_price_rappen: row.unit_price_rappen,
                total_rappen: row.total_rappen,
                split: row.split,
            }
        })
        .collect())
}

/// One event with everything it is settled from and its settlement, also one in the trash
/// (`trash`: only there, not older than 30 days; else only a live one). `None`: no such event
/// of the inventory.
pub async fn detail(
    conn: &mut PgConnection,
    scope: InventoryId,
    id: Uuid,
    trash: Option<bool>,
) -> Result<Option<Event>, ApiError> {
    let Some(row) = sqlx::query_as!(
        EventRow,
        r#"SELECT id, name, date, place_id, facility_id, note, status AS "status: EventStatus",
                  prep_include_self, finalised_at, snapshot, client_id, deleted_at, version,
                  created_at, updated_at
           FROM events
           WHERE id = $1 AND inventory_id = $2
             AND CASE WHEN $3::bool IS NULL THEN true
                      WHEN $3 THEN deleted_at > now() - interval '30 days'
                      ELSE deleted_at IS NULL END"#,
        id,
        scope.get(),
        trash,
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let participants = participants(&mut *conn, scope, id).await?;
    let prep_rates = prep_rates(&mut *conn, scope, id).await?;
    let cost_lines = cost_lines(&mut *conn, scope, id, &participants).await?;
    let box_prices = sqlx::query_as!(
        BoxPrice,
        "SELECT box_id, price_rappen FROM event_box_prices
         WHERE event_id = $1 AND inventory_id = $2 ORDER BY box_id",
        id,
        scope.get(),
    )
    .fetch_all(&mut *conn)
    .await?;
    let sessions = range_sessions::summaries(&mut *conn, scope, false, None, Some(id)).await?;
    let (settlement, settlement_error) = match row.snapshot {
        Some(snapshot) => (
            Some(serde_json::from_value(snapshot).map_err(ApiError::internal)?),
            None,
        ),
        None => match calculate(
            &mut *conn,
            scope,
            id,
            row.prep_include_self,
            &participants,
            &prep_rates,
            &cost_lines,
        )
        .await?
        {
            Ok(view) => (Some(view), None),
            Err(error) => (None, Some(error.code().to_owned())),
        },
    };
    Ok(Some(Event {
        id: row.id,
        name: row.name,
        date: row.date,
        place_id: row.place_id,
        facility_id: row.facility_id,
        note: row.note,
        status: row.status,
        prep_include_self: row.prep_include_self,
        finalised_at: row.finalised_at,
        client_id: row.client_id,
        participants,
        prep_rates,
        cost_lines,
        box_prices,
        sessions,
        settlement,
        settlement_error,
        deleted_at: row.deleted_at,
        version: row.version,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }))
}

/// A line of a live session of the event.
struct EventLine {
    id: Uuid,
    session_id: Uuid,
    participant_id: Option<Uuid>,
    shots: i32,
    foreign_ammo: Option<String>,
    foreign_price_rappen: Option<i64>,
    unallocated: i32,
}

struct Take {
    line: Uuid,
    box_id: Uuid,
    rounds: i32,
}

struct BoxRow {
    id: Uuid,
    box_no: i32,
    rounds_initial: i32,
    rounds_remaining: i32,
    price_rappen: Option<i64>,
    typed: Option<i64>,
    product: String,
    manufacturer: String,
    calibre: String,
}

fn shares(line: &kalibri_calc::Shares) -> LineShares {
    LineShares {
        total_rappen: line.total,
        shares: line.shares.clone(),
        checksum: line.checksum,
        error: line.error.map(|e| e.code().to_owned()),
    }
}

fn sum(sum: &kalibri_calc::Sum) -> SumShares {
    SumShares {
        total_rappen: sum.total,
        shares: sum.shares.clone(),
    }
}

/// The settlement of an event from its live sessions, with `calc::settle` (the one rule). The
/// outer error is the database's; the inner one says why it cannot be calculated at all.
pub async fn calculate(
    conn: &mut PgConnection,
    scope: InventoryId,
    event: Uuid,
    include_self: bool,
    participants: &[Participant],
    prep: &[PrepRate],
    cost_lines: &[CostLine],
) -> Result<Result<SettlementView, CalcError>, ApiError> {
    let lines = sqlx::query_as!(
        EventLine,
        "SELECT l.id, l.session_id, l.participant_id, l.shots, l.foreign_ammo,
                l.foreign_price_rappen, l.unallocated
         FROM session_lines l JOIN range_sessions s ON s.id = l.session_id
         WHERE s.event_id = $1 AND s.inventory_id = $2 AND s.deleted_at IS NULL
         ORDER BY s.date, s.created_at, s.id, l.sort, l.id",
        event,
        scope.get(),
    )
    .fetch_all(&mut *conn)
    .await?;
    let takes = sqlx::query_as!(
        Take,
        r#"SELECT m.session_line_id AS "line!", m.box_id, m.rounds
           FROM ammo_movements m
           JOIN session_lines l ON l.id = m.session_line_id
           JOIN range_sessions s ON s.id = l.session_id
           WHERE s.event_id = $1 AND s.inventory_id = $2 AND s.deleted_at IS NULL
           ORDER BY m.id"#,
        event,
        scope.get(),
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut box_ids: Vec<Uuid> = takes.iter().map(|t| t.box_id).collect();
    box_ids.sort_unstable();
    box_ids.dedup();
    let boxes = sqlx::query_as!(
        BoxRow,
        r#"SELECT b.id, b.box_no, b.rounds_initial, b.rounds_remaining, b.price_rappen,
                  p.price_rappen AS "typed?", t.name AS product, m.name AS manufacturer,
                  c.name AS calibre
           FROM ammo_boxes b
           JOIN ammo_types t ON t.id = b.ammo_type_id
           JOIN manufacturers m ON m.id = t.manufacturer_id
           JOIN calibres c ON c.id = t.calibre_id
           LEFT JOIN event_box_prices p ON p.box_id = b.id AND p.event_id = $3
           WHERE b.inventory_id = $1 AND b.id = ANY($2)
           ORDER BY c.name, m.name, t.name, b.box_no, b.id"#,
        scope.get(),
        &box_ids,
        event,
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(settle(
        include_self,
        participants,
        prep,
        cost_lines,
        &lines,
        &takes,
        &boxes,
    ))
}

/// What `calc::settle` is given: participants and boxes by their place in the lists.
fn calc_input(
    include_self: bool,
    participants: &[Participant],
    prep: &[PrepRate],
    cost_lines: &[CostLine],
    lines: &[EventLine],
    takes: &[Take],
    boxes: &[BoxRow],
) -> Result<kalibri_calc::Event, CalcError> {
    let self_index = participants
        .iter()
        .position(|p| p.is_self)
        .ok_or(CalcError::Reference)?;
    let at = |participant: Option<Uuid>| match participant {
        None => Ok(self_index),
        Some(id) => participants
            .iter()
            .position(|p| p.id == id)
            .ok_or(CalcError::Reference),
    };
    let mut shot_lines = Vec::with_capacity(lines.len());
    for line in lines {
        let source = if line.foreign_ammo.is_some() {
            AmmoSource::Foreign(line.foreign_price_rappen)
        } else {
            let mut from = Vec::new();
            for take in takes.iter().filter(|t| t.line == line.id) {
                let index = boxes
                    .iter()
                    .position(|b| b.id == take.box_id)
                    .ok_or(CalcError::Reference)?;
                from.push((index, -i64::from(take.rounds)));
            }
            AmmoSource::Stock(from)
        };
        shot_lines.push(kalibri_calc::ShotLine {
            participant: at(line.participant_id)?,
            shots: i64::from(line.shots),
            source,
        });
    }
    Ok(kalibri_calc::Event {
        participants: participants.len(),
        self_index,
        include_self,
        boxes: boxes
            .iter()
            .map(|b| kalibri_calc::SettlementBox {
                price_rappen: b.typed.or(b.price_rappen),
                size: i64::from(b.rounds_initial),
            })
            .collect(),
        lines: shot_lines,
        prep_rates: prep.iter().map(|r| r.rate_rappen).collect(),
        cost_lines: cost_lines
            .iter()
            .map(|c| kalibri_calc::CostLine {
                section: match c.section {
                    CostSection::Service => kalibri_calc::Section::Service,
                    CostSection::Other => kalibri_calc::Section::Other,
                },
                quantity_milli: c.quantity_milli,
                unit_price_rappen: c.unit_price_rappen,
                split: match c.split {
                    CostSplit::ByShots => kalibri_calc::Split::ByShots,
                    CostSplit::Equal => kalibri_calc::Split::Equal(c.included.clone()),
                    CostSplit::Direct => kalibri_calc::Split::Direct(c.amounts.clone()),
                },
            })
            .collect(),
    })
}

fn settle(
    include_self: bool,
    participants: &[Participant],
    prep: &[PrepRate],
    cost_lines: &[CostLine],
    lines: &[EventLine],
    takes: &[Take],
    boxes: &[BoxRow],
) -> Result<SettlementView, CalcError> {
    let input = calc_input(
        include_self,
        participants,
        prep,
        cost_lines,
        lines,
        takes,
        boxes,
    )?;
    let settled = kalibri_calc::settle(&input)?;
    let unallocated: i64 = lines.iter().map(|l| i64::from(l.unallocated)).sum();
    Ok(SettlementView {
        participant_ids: participants.iter().map(|p| p.id).collect(),
        prep_include_self: include_self,
        shots: settled.shots.clone(),
        boxes: boxes
            .iter()
            .zip(&settled.boxes)
            .map(|(b, s)| SettlementBox {
                box_id: b.id,
                box_no: b.box_no,
                product: b.product.clone(),
                manufacturer: b.manufacturer.clone(),
                calibre: b.calibre.clone(),
                rounds_initial: b.rounds_initial,
                rounds_used: b.rounds_initial - b.rounds_remaining,
                rounds_remaining: b.rounds_remaining,
                price_rappen: b.typed.or(b.price_rappen),
                price_typed: b.typed.is_some(),
                rounds: s.rounds.clone(),
                without_price: s.without_price,
                line: shares(&s.line),
            })
            .collect(),
        foreign: settled
            .foreign
            .iter()
            .map(|(index, line)| SettlementForeign {
                session_id: lines[*index].session_id,
                line_id: lines[*index].id,
                foreign_ammo: lines[*index].foreign_ammo.clone().unwrap_or_default(),
                line: shares(line),
            })
            .collect(),
        preparation_rates: prep.to_vec(),
        preparation: settled.preparation.as_ref().map(shares),
        cost_lines: cost_lines
            .iter()
            .zip(&settled.cost_lines)
            .map(|(c, s)| SettlementCostLine {
                cost_line_id: c.id,
                section: c.section,
                description: c.description.clone(),
                quantity_milli: c.quantity_milli,
                unit_price_rappen: c.unit_price_rappen,
                split: c.split,
                line: shares(s),
            })
            .collect(),
        subtotals: SettlementSubtotals {
            ammunition: sum(&settled.subtotals.ammunition),
            preparation: sum(&settled.subtotals.preparation),
            services: sum(&settled.subtotals.services),
            other: sum(&settled.subtotals.other),
        },
        total: sum(&settled.total),
        checksum: settled.checksum,
        unallocated,
        complete: settled.complete && unallocated == 0,
    })
}

/// What a session needs to know of its event.
pub struct SessionEvent {
    pub status: EventStatus,
    pub trashed: bool,
    /// The user's participant: a line that names nobody is theirs.
    pub self_id: Uuid,
}

/// The event of a session, also one in the trash; `None`: no such event of the inventory.
pub async fn for_session(
    conn: &mut PgConnection,
    scope: InventoryId,
    event: Uuid,
) -> Result<Option<SessionEvent>, sqlx::Error> {
    Ok(sqlx::query!(
        r#"SELECT e.status AS "status: EventStatus", e.deleted_at IS NOT NULL AS "trashed!",
                  p.id AS self_id
           FROM events e JOIN event_participants p ON p.event_id = e.id AND p.is_self
           WHERE e.id = $1 AND e.inventory_id = $2"#,
        event,
        scope.get(),
    )
    .fetch_optional(conn)
    .await?
    .map(|row| SessionEvent {
        status: row.status,
        trashed: row.trashed,
        self_id: row.self_id,
    }))
}

/// After a write of one of its sessions: the preparation rows follow the weapons used (a
/// weapon of the inventory with a line with shots in a live session gets a row with its
/// default amount, or 0; a weapon without such a line loses its row), and the event gets a new
/// `version`, so a settlement read before is stale (finalising it is refused).
pub async fn sessions_changed(
    conn: &mut PgConnection,
    scope: InventoryId,
    event: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM event_prep_rates r
         WHERE r.event_id = $1 AND r.inventory_id = $2
           AND NOT EXISTS (SELECT 1 FROM session_lines l
                           JOIN range_sessions s ON s.id = l.session_id
                           WHERE s.event_id = $1 AND s.deleted_at IS NULL
                             AND l.item_id = r.item_id AND l.shots > 0)",
        event,
        scope.get(),
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "INSERT INTO event_prep_rates (inventory_id, event_id, item_id, rate_rappen)
         SELECT DISTINCT $2::uuid, $1::uuid, i.id, coalesce(i.prep_rate_rappen, 0)
         FROM session_lines l
         JOIN range_sessions s ON s.id = l.session_id
         JOIN items i ON i.id = l.item_id
         WHERE s.event_id = $1 AND s.inventory_id = $2 AND s.deleted_at IS NULL
           AND l.shots > 0
         ON CONFLICT (event_id, item_id) DO NOTHING",
        event,
        scope.get(),
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "UPDATE events SET version = version + 1 WHERE id = $1 AND inventory_id = $2",
        event,
        scope.get(),
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Names of participants of earlier events (not in the trash), each once by its key, the most
/// recent first: the form completes from them.
pub async fn participant_names(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT name AS "name!" FROM (
               SELECT DISTINCT ON (p.name_key) p.name, e.date, e.created_at
               FROM event_participants p JOIN events e ON e.id = p.event_id
               WHERE p.inventory_id = $1 AND p.name IS NOT NULL AND e.deleted_at IS NULL
               ORDER BY p.name_key, e.date DESC, e.created_at DESC
           ) n
           ORDER BY n.date DESC, n.created_at DESC, n.name
           LIMIT 200"#,
        scope.get(),
    )
    .fetch_all(executor)
    .await
}

/// Deletes for good the events that have been in the trash for more than 30 days, with their
/// participants, lines and the sessions still in the trash with them. Runs whenever an event
/// goes to the trash.
pub async fn purge_trash(conn: &mut PgConnection, scope: InventoryId) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM events WHERE inventory_id = $1 AND deleted_at <= now() - interval '30 days'",
        scope.get(),
    )
    .execute(conn)
    .await?;
    Ok(())
}
