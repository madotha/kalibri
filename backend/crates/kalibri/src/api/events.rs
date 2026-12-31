//! `/events` (M3.2, `concept/data-model.md` 6 and 7.3, `flows.md` 4): events (Anlässe) with
//! their participants, cost lines and the settlement calculated from their sessions.
//!
//! - Every handler takes [`CurrentInventory`]; an event, participant, place, facility, item or
//!   box of another inventory answers `404` like an unknown one. Every write holds the
//!   inventory's row ([`db::lists::locked`]) and names the `version` it read.
//! - The sessions of an event are made with `POST /range-sessions` and its `event_id`, and
//!   are normal sessions: they book stock and count for the weapons, once.
//! - `PUT` takes the whole editable event: its details, the participants in their order (the
//!   user is the entry with `is_self`; left out, the user is put first), the preparation amount
//!   per weapon, the cost lines with their shares, and prices typed for this event. A
//!   participant that session lines name cannot be left out (`409 participant_in_use`).
//! - Finalising stores the settlement as calculated (the snapshot), refused while it is not
//!   complete; a final event and its sessions are read-only (`409 event_final`) until
//!   reopened, which discards the snapshot. "bezahlt" can be ticked in both states and stays.
//! - The trash: only a draft without live sessions; restoring within 30 days.

use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{CurrentInventory, InventoryId},
    api::{
        ammo::version_matches,
        extract::{ApiJson, ApiPath},
        items::Check,
        lists::one,
        mounts::today,
    },
    db::{
        self,
        events::{
            BoxPrice, CostSection, CostSplit, Event, EventStatus, EventSummary, Participant,
            PrepRate,
        },
    },
    error::{ApiError, ProblemDoc},
    lists::name_key,
    web::AppState,
};

pub const NAME_MAX: usize = 100;
pub const NOTE_MAX: usize = 2000;
pub const PARTICIPANT_NAME_MAX: usize = 50;
/// Most participants of one event, the user included.
pub const PARTICIPANTS_MAX: usize = 50;
pub const COST_LINES_MAX: usize = 50;
pub const DESCRIPTION_MAX: usize = 200;
/// The largest quantity in thousandths (`numeric(9,3)`).
pub const QUANTITY_MAX: i64 = 999_999_999;
/// Most rows of the preparation amounts and of the prices typed for the event.
pub const ROWS_MAX: usize = 200;

/// A participant as the form sends it, in the order of the columns.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ParticipantInput {
    /// A participant of this event (an edit keeps it, with its "bezahlt"); left out: a new one.
    pub id: Option<Uuid>,
    /// 1 to 50 characters, unique within the event by its key; not for the user.
    pub name: Option<String>,
    /// The user ("Ich"), without a name. Left out of the list, the user is put first.
    #[serde(default)]
    pub is_self: bool,
}

/// A cost line as the form sends it.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CostLineInput {
    /// A line of this event (an edit); left out: a new one.
    pub id: Option<Uuid>,
    pub section: CostSection,
    /// 1 to 200 characters ("Standmiete").
    pub description: String,
    /// Thousandths, 0 to 999 999 999 (1.5 h is 1500); not used by `direct`.
    #[serde(default)]
    pub quantity_milli: i64,
    /// Rappen per unit; not used by `direct`.
    #[serde(default)]
    pub unit_price_rappen: i64,
    /// `by_shots` when left out.
    #[serde(default)]
    pub split: CostSplit,
    /// `equal`: one tick per participant (in the order of the event's participants as saved);
    /// left out: everybody.
    pub included: Option<Vec<bool>>,
    /// `direct`: one amount per participant (in the same order); required for it.
    pub amounts: Option<Vec<i64>>,
}

/// A new event (`POST`, with `client_id`), or the whole event (`PUT`, with `version`).
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct EventInput {
    /// Made by the form with its draft: the same ID saves once. Only for a new event.
    pub client_id: Option<Uuid>,
    /// 1 to 100 characters.
    pub name: String,
    /// Today if not named.
    #[serde(default, with = "crate::db::items::iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub date: Option<Date>,
    pub place_id: Option<Uuid>,
    /// A facility of the place; the place follows from it when left out.
    pub facility_id: Option<Uuid>,
    pub note: Option<String>,
    /// "Mich einbeziehen"; on when left out.
    pub prep_include_self: Option<bool>,
    /// The participants in their order, at most 50 with the user.
    #[serde(default)]
    pub participants: Vec<ParticipantInput>,
    /// Amounts for weapons that have a row (the weapons used); the others keep theirs.
    #[serde(default)]
    pub prep_rates: Vec<PrepRate>,
    /// The cost lines in their order, at most 50; left out: none.
    #[serde(default)]
    pub cost_lines: Vec<CostLineInput>,
    /// Prices typed for this event, per box; left out: none.
    #[serde(default)]
    pub box_prices: Vec<BoxPrice>,
    /// Required for `PUT`.
    pub version: Option<i32>,
}

/// The version of the event that the request was made from.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct VersionInput {
    pub version: i32,
}

/// "bezahlt" of a participant.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PaidInput {
    pub paid: bool,
    /// When the money arrived; today if not named. Only with `paid`.
    #[serde(default, with = "crate::db::items::iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub paid_on: Option<Date>,
    pub version: i32,
}

/// A checked [`ParticipantInput`].
struct Entry {
    id: Option<Uuid>,
    is_self: bool,
    name: Option<String>,
}

/// A checked [`CostLineInput`].
struct Line {
    id: Option<Uuid>,
    section: CostSection,
    description: String,
    quantity_milli: i64,
    unit_price_rappen: i64,
    split: CostSplit,
    total_rappen: i64,
    included: Option<Vec<bool>>,
    amounts: Option<Vec<i64>>,
}

/// A checked [`EventInput`].
struct Fields {
    name: String,
    date: Date,
    place_id: Option<Uuid>,
    facility_id: Option<Uuid>,
    note: Option<String>,
    prep_include_self: bool,
    entries: Vec<Entry>,
    prep_rates: Vec<PrepRate>,
    lines: Vec<Line>,
    box_prices: Vec<BoxPrice>,
}

fn checked_line(check: &mut Check, index: usize, input: CostLineInput) -> Line {
    let at = |field: &str| format!("cost_lines[{index}].{field}");
    let description = check.required(&at("description"), &input.description, DESCRIPTION_MAX);
    if !(0..=QUANTITY_MAX).contains(&input.quantity_milli) {
        check.reject(&at("quantity_milli"), "invalid");
    }
    check.amount(&at("unit_price_rappen"), Some(input.unit_price_rappen));
    let mut total_rappen = 0;
    match input.split {
        CostSplit::Direct => match &input.amounts {
            None => check.reject(&at("amounts"), "required"),
            Some(amounts) => {
                for (i, &amount) in amounts.iter().enumerate() {
                    check.amount(&format!("{}[{i}]", at("amounts")), Some(amount));
                }
                match kalibri_calc::total(amounts) {
                    Ok(total) => total_rappen = total,
                    Err(_) => check.reject(&at("amounts"), "invalid"),
                }
            }
        },
        CostSplit::ByShots | CostSplit::Equal => {
            match kalibri_calc::line_total(input.quantity_milli.max(0), input.unit_price_rappen) {
                Ok(total) => total_rappen = total,
                Err(_) => check.reject(&at("unit_price_rappen"), "invalid"),
            }
        }
    }
    Line {
        id: input.id,
        section: input.section,
        description,
        quantity_milli: input.quantity_milli,
        unit_price_rappen: input.unit_price_rappen,
        split: input.split,
        total_rappen,
        included: input.included,
        amounts: input.amounts,
    }
}

impl Fields {
    fn new(input: EventInput) -> Result<Self, ApiError> {
        let mut check = Check::default();
        let name = check.required("name", &input.name, NAME_MAX);
        let note = check.text("note", input.note.as_deref(), NOTE_MAX, true);
        if input.participants.len() > PARTICIPANTS_MAX {
            check.reject("participants", "too_long");
        }
        let mut entries: Vec<Entry> = Vec::with_capacity(input.participants.len());
        let mut keys: Vec<String> = Vec::new();
        for (index, p) in input.participants.into_iter().enumerate() {
            let at = |field: &str| format!("participants[{index}].{field}");
            if let Some(id) = p.id
                && entries.iter().any(|e| e.id == Some(id))
            {
                check.reject(&at("id"), "invalid");
            }
            let name = if p.is_self {
                if entries.iter().any(|e| e.is_self) {
                    check.reject(&at("is_self"), "invalid");
                }
                if p.name.is_some() {
                    check.reject(&at("name"), "invalid");
                }
                None
            } else {
                let name = check.required(
                    &at("name"),
                    p.name.as_deref().unwrap_or(""),
                    PARTICIPANT_NAME_MAX,
                );
                let key = name_key(&name);
                if !name.is_empty() && key.is_empty() {
                    check.reject(&at("name"), "invalid");
                } else if !key.is_empty() && keys.contains(&key) {
                    check.reject(&at("name"), "taken");
                }
                keys.push(key);
                Some(name)
            };
            entries.push(Entry {
                id: p.id,
                is_self: p.is_self,
                name,
            });
        }
        if input.cost_lines.len() > COST_LINES_MAX {
            check.reject("cost_lines", "too_long");
        }
        let mut lines: Vec<Line> = Vec::with_capacity(input.cost_lines.len());
        for (index, line) in input.cost_lines.into_iter().enumerate() {
            let line = checked_line(&mut check, index, line);
            if let Some(id) = line.id
                && lines.iter().any(|l| l.id == Some(id))
            {
                check.reject(&format!("cost_lines[{index}].id"), "invalid");
            }
            lines.push(line);
        }
        if input.prep_rates.len() > ROWS_MAX {
            check.reject("prep_rates", "too_long");
        }
        for (index, rate) in input.prep_rates.iter().enumerate() {
            check.amount(
                &format!("prep_rates[{index}].rate_rappen"),
                Some(rate.rate_rappen),
            );
            if input.prep_rates[..index]
                .iter()
                .any(|r| r.item_id == rate.item_id)
            {
                check.reject(&format!("prep_rates[{index}].item_id"), "invalid");
            }
        }
        if input.box_prices.len() > ROWS_MAX {
            check.reject("box_prices", "too_long");
        }
        for (index, price) in input.box_prices.iter().enumerate() {
            check.amount(
                &format!("box_prices[{index}].price_rappen"),
                Some(price.price_rappen),
            );
            if input.box_prices[..index]
                .iter()
                .any(|p| p.box_id == price.box_id)
            {
                check.reject(&format!("box_prices[{index}].box_id"), "invalid");
            }
        }
        check.done()?;
        Ok(Self {
            name,
            date: input.date.unwrap_or_else(today),
            place_id: input.place_id,
            facility_id: input.facility_id,
            note,
            prep_include_self: input.prep_include_self.unwrap_or(true),
            entries,
            prep_rates: input.prep_rates,
            lines,
            box_prices: input.box_prices,
        })
    }
}

/// Who a column of the event is, once the body is resolved.
enum Who {
    /// The user: the existing row (an edit) or a new one (a new event).
    User(Option<Uuid>),
    Kept(Uuid, String),
    New(String),
}

/// Checks the place and facility against the inventory and fills in the place of a facility.
async fn resolve_place(
    tx: &mut PgConnection,
    scope: InventoryId,
    fields: &mut Fields,
) -> Result<(), ApiError> {
    if let Some(id) = fields.place_id {
        one(db::lists::places(&mut *tx, scope, Some(id)).await?)?;
    }
    if let Some(id) = fields.facility_id {
        let facility = one(db::lists::facilities(&mut *tx, scope, Some(id)).await?)?;
        match fields.place_id {
            None => fields.place_id = Some(facility.place_id),
            Some(place) if place != facility.place_id => {
                return Err(ApiError::field("facility_id", "invalid"));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

/// The columns of the event as the body has them (the user put first when the body leaves
/// them out), checked against the participants it has (`existing`, none for a new event).
async fn resolve_participants(
    tx: &mut PgConnection,
    scope: InventoryId,
    fields: &Fields,
    existing: &[Participant],
) -> Result<Vec<Who>, ApiError> {
    let user = existing.iter().find(|p| p.is_self).map(|p| p.id);
    let mut columns = Vec::with_capacity(fields.entries.len() + 1);
    if !fields.entries.iter().any(|e| e.is_self) {
        columns.push(Who::User(user));
    }
    for (index, entry) in fields.entries.iter().enumerate() {
        let at = |field: &str| format!("participants[{index}].{field}");
        let name = entry.name.clone().unwrap_or_default();
        columns.push(match (entry.is_self, entry.id) {
            (true, Some(id)) if Some(id) != user => {
                return Err(ApiError::field(&at("id"), "invalid"));
            }
            (true, _) => Who::User(user),
            (false, None) => Who::New(name),
            (false, Some(id)) => {
                if existing.iter().any(|p| p.id == id && !p.is_self) {
                    Who::Kept(id, name)
                } else {
                    let known = sqlx::query_scalar!(
                        r#"SELECT EXISTS (SELECT 1 FROM event_participants
                           WHERE id = $1 AND inventory_id = $2) AS "known!""#,
                        id,
                        scope.get(),
                    )
                    .fetch_one(&mut *tx)
                    .await?;
                    return Err(if known {
                        ApiError::field(&at("id"), "invalid")
                    } else {
                        ApiError::NotFound
                    });
                }
            }
        });
    }
    if columns.len() > PARTICIPANTS_MAX {
        return Err(ApiError::field("participants", "too_long"));
    }
    let n = columns.len();
    for (index, line) in fields.lines.iter().enumerate() {
        let at = |field: &str| format!("cost_lines[{index}].{field}");
        match line.split {
            CostSplit::Equal if line.included.as_ref().is_some_and(|i| i.len() != n) => {
                return Err(ApiError::field(&at("included"), "invalid"));
            }
            CostSplit::Direct if line.amounts.as_ref().is_some_and(|a| a.len() != n) => {
                return Err(ApiError::field(&at("amounts"), "invalid"));
            }
            _ => {}
        }
    }
    Ok(columns)
}

/// `404` unless every ID of the rows is one of the inventory's (`table` names whose).
async fn all_known(
    tx: &mut PgConnection,
    scope: InventoryId,
    boxes: &[Uuid],
) -> Result<(), ApiError> {
    if boxes.is_empty() {
        return Ok(());
    }
    let found = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM ammo_boxes WHERE inventory_id = $1 AND id = ANY($2)"#,
        scope.get(),
        boxes,
    )
    .fetch_one(&mut *tx)
    .await?;
    if usize::try_from(found).ok() == Some(boxes.len()) {
        Ok(())
    } else {
        Err(ApiError::NotFound)
    }
}

/// Writes the participants in the order of `columns`; returns their IDs in that order.
async fn write_participants(
    tx: &mut PgConnection,
    scope: InventoryId,
    event: Uuid,
    columns: &[Who],
    existing: &[Participant],
) -> Result<Vec<Uuid>, ApiError> {
    let kept: Vec<Uuid> = columns
        .iter()
        .filter_map(|c| match c {
            Who::Kept(id, _) => Some(*id),
            _ => None,
        })
        .collect();
    let gone: Vec<&Participant> = existing
        .iter()
        .filter(|p| !p.is_self && !kept.contains(&p.id))
        .collect();
    if gone.iter().any(|p| p.lines > 0) {
        return Err(ApiError::Conflict("participant_in_use"));
    }
    let gone: Vec<Uuid> = gone.iter().map(|p| p.id).collect();
    sqlx::query!(
        "DELETE FROM event_participants WHERE event_id = $1 AND inventory_id = $2 AND id = ANY($3)",
        event,
        scope.get(),
        &gone,
    )
    .execute(&mut *tx)
    .await?;
    let mut ids = Vec::with_capacity(columns.len());
    for (index, column) in columns.iter().enumerate() {
        let sort = i32::try_from(index).map_err(ApiError::internal)?;
        let id = match column {
            Who::User(Some(id)) | Who::Kept(id, _) => {
                let name = match column {
                    Who::Kept(_, name) => Some(name.as_str()),
                    _ => None,
                };
                sqlx::query!(
                    "UPDATE event_participants SET sort = $3, name = $4, name_key = $5
                     WHERE id = $1 AND inventory_id = $2",
                    id,
                    scope.get(),
                    sort,
                    name,
                    name.map(name_key),
                )
                .execute(&mut *tx)
                .await?;
                *id
            }
            Who::User(None) | Who::New(_) => {
                let name = match column {
                    Who::New(name) => Some(name.as_str()),
                    _ => None,
                };
                sqlx::query_scalar!(
                    "INSERT INTO event_participants (inventory_id, event_id, name, name_key,
                                                     is_self, sort)
                     VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
                    scope.get(),
                    event,
                    name,
                    name.map(name_key),
                    name.is_none(),
                    sort,
                )
                .fetch_one(&mut *tx)
                .await?
            }
        };
        ids.push(id);
    }
    Ok(ids)
}

/// Writes the cost lines as the body has them, with one share row per participant for the
/// splits `equal` and `direct`; lines left out go with their shares.
async fn write_cost_lines(
    tx: &mut PgConnection,
    scope: InventoryId,
    event: Uuid,
    lines: &[Line],
    participants: &[Uuid],
) -> Result<(), ApiError> {
    known_cost_lines(&mut *tx, scope, event, lines).await?;
    let kept: Vec<Uuid> = lines.iter().filter_map(|l| l.id).collect();
    sqlx::query!(
        "DELETE FROM cost_lines WHERE event_id = $1 AND inventory_id = $2 AND NOT id = ANY($3)",
        event,
        scope.get(),
        &kept,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM cost_shares WHERE event_id = $1 AND inventory_id = $2",
        event,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    for (index, line) in lines.iter().enumerate() {
        let sort = i32::try_from(index).map_err(ApiError::internal)?;
        let id = match line.id {
            Some(id) => {
                sqlx::query!(
                    "UPDATE cost_lines SET section = $3, description = $4,
                            quantity = $5::int8::numeric / 1000, unit_price_rappen = $6,
                            total_rappen = $7, split = $8, sort = $9
                     WHERE id = $1 AND inventory_id = $2",
                    id,
                    scope.get(),
                    line.section as CostSection,
                    line.description,
                    line.quantity_milli,
                    line.unit_price_rappen,
                    line.total_rappen,
                    line.split as CostSplit,
                    sort,
                )
                .execute(&mut *tx)
                .await?;
                id
            }
            None => {
                sqlx::query_scalar!(
                    "INSERT INTO cost_lines (inventory_id, event_id, section, description,
                                             quantity, unit_price_rappen, total_rappen, split,
                                             sort)
                     VALUES ($1, $2, $3, $4, $5::int8::numeric / 1000, $6, $7, $8, $9)
                     RETURNING id",
                    scope.get(),
                    event,
                    line.section as CostSection,
                    line.description,
                    line.quantity_milli,
                    line.unit_price_rappen,
                    line.total_rappen,
                    line.split as CostSplit,
                    sort,
                )
                .fetch_one(&mut *tx)
                .await?
            }
        };
        write_shares(&mut *tx, scope, event, id, line, participants).await?;
    }
    Ok(())
}

/// `404` for a line ID of the body that is not one of the inventory's, `invalid` for one of
/// another event.
async fn known_cost_lines(
    tx: &mut PgConnection,
    scope: InventoryId,
    event: Uuid,
    lines: &[Line],
) -> Result<(), ApiError> {
    let existing = sqlx::query_scalar!(
        "SELECT id FROM cost_lines WHERE event_id = $1 AND inventory_id = $2",
        event,
        scope.get(),
    )
    .fetch_all(&mut *tx)
    .await?;
    for (index, line) in lines.iter().enumerate() {
        if let Some(id) = line.id
            && !existing.contains(&id)
        {
            let known = sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM cost_lines
                   WHERE id = $1 AND inventory_id = $2) AS "known!""#,
                id,
                scope.get(),
            )
            .fetch_one(&mut *tx)
            .await?;
            return Err(if known {
                ApiError::field(&format!("cost_lines[{index}].id"), "invalid")
            } else {
                ApiError::NotFound
            });
        }
    }
    Ok(())
}

/// The share rows of a cost line: one per participant for `equal` (the ticks, everybody when
/// none were sent) and `direct` (the amounts); none for `by_shots`.
async fn write_shares(
    tx: &mut PgConnection,
    scope: InventoryId,
    event: Uuid,
    id: Uuid,
    line: &Line,
    participants: &[Uuid],
) -> Result<(), ApiError> {
    let (included, amounts): (Vec<bool>, Vec<Option<i64>>) = match line.split {
        CostSplit::ByShots => return Ok(()),
        CostSplit::Equal => (
            line.included
                .clone()
                .unwrap_or_else(|| vec![true; participants.len()]),
            vec![None; participants.len()],
        ),
        CostSplit::Direct => (
            vec![false; participants.len()],
            line.amounts
                .clone()
                .unwrap_or_default()
                .into_iter()
                .map(Some)
                .collect(),
        ),
    };
    sqlx::query!(
            "INSERT INTO cost_shares (inventory_id, event_id, line_id, participant_id, included,
                                      amount_rappen)
             SELECT $1, $2, $3, s.participant_id, s.included, s.amount
             FROM unnest($4::uuid[], $5::bool[], $6::int8[]) AS s(participant_id, included, amount)",
            scope.get(),
            event,
            id,
            participants,
            &included,
            &amounts as &[Option<i64>],
        )
        .execute(&mut *tx)
        .await?;
    Ok(())
}

/// Sets the amounts of weapons that have a row; `404` for an item that is not one of the
/// inventory's, `invalid` for one without a row (not used at the event).
async fn write_prep_rates(
    tx: &mut PgConnection,
    scope: InventoryId,
    event: Uuid,
    rates: &[PrepRate],
) -> Result<(), ApiError> {
    for (index, rate) in rates.iter().enumerate() {
        let known = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM items WHERE id = $1 AND inventory_id = $2) AS "known!""#,
            rate.item_id,
            scope.get(),
        )
        .fetch_one(&mut *tx)
        .await?;
        if !known {
            return Err(ApiError::NotFound);
        }
        let done = sqlx::query!(
            "UPDATE event_prep_rates SET rate_rappen = $4
             WHERE event_id = $1 AND inventory_id = $2 AND item_id = $3",
            event,
            scope.get(),
            rate.item_id,
            rate.rate_rappen,
        )
        .execute(&mut *tx)
        .await?;
        if done.rows_affected() == 0 {
            return Err(ApiError::field(
                &format!("prep_rates[{index}].item_id"),
                "invalid",
            ));
        }
    }
    Ok(())
}

/// Replaces the prices typed for the event.
async fn write_box_prices(
    tx: &mut PgConnection,
    scope: InventoryId,
    event: Uuid,
    prices: &[BoxPrice],
) -> Result<(), ApiError> {
    let boxes: Vec<Uuid> = prices.iter().map(|p| p.box_id).collect();
    all_known(&mut *tx, scope, &boxes).await?;
    let amounts: Vec<i64> = prices.iter().map(|p| p.price_rappen).collect();
    sqlx::query!(
        "DELETE FROM event_box_prices WHERE event_id = $1 AND inventory_id = $2",
        event,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "INSERT INTO event_box_prices (inventory_id, event_id, box_id, price_rappen)
         SELECT $1, $2, p.box_id, p.price FROM unnest($3::uuid[], $4::int8[]) AS p(box_id, price)",
        scope.get(),
        event,
        &boxes,
        &amounts,
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

async fn reload(
    tx: &mut PgConnection,
    scope: InventoryId,
    id: Uuid,
    trash: Option<bool>,
) -> Result<Event, ApiError> {
    db::events::detail(tx, scope, id, trash)
        .await?
        .ok_or(ApiError::NotFound)
}

/// The event of a session that is written: its user's participant. `404` for an event that is
/// not one of the inventory's (or, for a new session, in the trash); `409 event_in_trash` for
/// an existing session whose event is in the trash; `409 event_final` while it is final.
pub(crate) async fn session_event(
    tx: &mut PgConnection,
    scope: InventoryId,
    event: Uuid,
    new: bool,
) -> Result<Uuid, ApiError> {
    let found = db::events::for_session(tx, scope, event)
        .await?
        .ok_or(ApiError::NotFound)?;
    if found.trashed {
        return Err(if new {
            ApiError::NotFound
        } else {
            ApiError::Conflict("event_in_trash")
        });
    }
    if found.status == EventStatus::Final {
        return Err(ApiError::Conflict("event_final"));
    }
    Ok(found.self_id)
}

/// The live event as it is now, refused (`409 event_final`) while it is final.
async fn draft(
    tx: &mut PgConnection,
    scope: InventoryId,
    id: Uuid,
    version: i32,
) -> Result<Event, ApiError> {
    let current = reload(tx, scope, id, Some(false)).await?;
    version_matches(&current, current.version, version)?;
    if current.status == EventStatus::Final {
        return Err(ApiError::Conflict("event_final"));
    }
    Ok(current)
}

const UNAUTHORIZED: &str = "`unauthorized`: not signed in";
const BODY_ERRORS: &str = "`name`: `required`, `too_long`, `invalid`; `note`: `too_long`, \
    `invalid`; `participants`: `too_long` (more than 50 with the user); `participants[i].name`: \
    `required`, `too_long`, `invalid` (no letter or digit, or a name for the user), `taken` \
    (twice by its key); `participants[i].is_self`: `invalid` (twice); `participants[i].id`: \
    `invalid` (twice, or a participant of another event, or not the user's with `is_self`); \
    `cost_lines`: `too_long` (more than 50); `cost_lines[i].description`: `required`, \
    `too_long`, `invalid`; `cost_lines[i].quantity_milli`, `cost_lines[i].unit_price_rappen`: \
    `invalid` (out of bounds, also the total); `cost_lines[i].amounts`: `required` (for \
    `direct`), `invalid` (not one per participant, or out of bounds); \
    `cost_lines[i].included`: `invalid` (not one per participant); `cost_lines[i].id`: \
    `invalid` (twice, or a line of another event); `prep_rates[i].item_id`: `invalid` (twice, \
    or a weapon without a row: not used at the event); `prep_rates[i].rate_rappen`, \
    `box_prices[i].price_rappen`: `invalid`; `box_prices[i].box_id`: `invalid` (twice); \
    `facility_id`: `invalid` (of another place)";

/// `GET /events`: the events, newest first.
#[utoipa::path(
    get,
    path = "/events",
    operation_id = "list_events",
    tag = "events",
    responses(
        (status = 200, description = "Events not in the trash, by date, newest first; a final one with its open payments", body = Vec<EventSummary>),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn list(
    State(state): State<AppState>,
    inventory: CurrentInventory,
) -> Result<Json<Vec<EventSummary>>, ApiError> {
    let mut tx = state.pool.begin().await?;
    let events = db::events::summaries(&mut tx, inventory.id(), false, None).await?;
    tx.commit().await?;
    Ok(Json(events))
}

/// `POST /events`: a new event in state draft, with the user as a participant. With a
/// `client_id` that saved an event before, nothing is written and that event is the answer
/// (`200`).
#[utoipa::path(
    post,
    path = "/events",
    operation_id = "create_event",
    tag = "events",
    request_body = EventInput,
    responses(
        (status = 201, description = "The event with its settlement", body = Event),
        (status = 200, description = "The event that this `client_id` saved before; nothing was written", body = Event),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: a place, facility, item or box that is not one of this inventory", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = BODY_ERRORS, body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn create(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiJson(input): ApiJson<EventInput>,
) -> Result<(StatusCode, Json<Event>), ApiError> {
    let client_id = input.client_id;
    if input.version.is_some() {
        return Err(ApiError::field("version", "invalid"));
    }
    let mut fields = Fields::new(input)?;
    if let Some(index) = fields.entries.iter().position(|e| e.id.is_some()) {
        return Err(ApiError::field(
            &format!("participants[{index}].id"),
            "invalid",
        ));
    }
    if let Some(index) = fields.lines.iter().position(|l| l.id.is_some()) {
        return Err(ApiError::field(
            &format!("cost_lines[{index}].id"),
            "invalid",
        ));
    }
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    if let Some(client_id) = client_id {
        let saved = sqlx::query_scalar!(
            "SELECT id FROM events WHERE inventory_id = $1 AND client_id = $2",
            scope.get(),
            client_id,
        )
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(id) = saved {
            let event = reload(&mut tx, scope, id, None).await?;
            tx.commit().await?;
            return Ok((StatusCode::OK, Json(event)));
        }
    }
    resolve_place(&mut tx, scope, &mut fields).await?;
    let columns = resolve_participants(&mut tx, scope, &fields, &[]).await?;
    let id = sqlx::query_scalar!(
        "INSERT INTO events (inventory_id, name, date, place_id, facility_id, note,
                             prep_include_self, client_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
        scope.get(),
        fields.name,
        fields.date,
        fields.place_id,
        fields.facility_id,
        fields.note,
        fields.prep_include_self,
        client_id,
    )
    .fetch_one(&mut *tx)
    .await?;
    let participants = write_participants(&mut tx, scope, id, &columns, &[]).await?;
    write_cost_lines(&mut tx, scope, id, &fields.lines, &participants).await?;
    // A new event has no sessions, so no weapon has a row yet.
    write_prep_rates(&mut tx, scope, id, &fields.prep_rates).await?;
    write_box_prices(&mut tx, scope, id, &fields.box_prices).await?;
    let event = reload(&mut tx, scope, id, Some(false)).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(event)))
}

/// `GET /events/participant-names`: names of participants of earlier events, each once, the
/// most recent first (at most 200), for the form to complete from.
#[utoipa::path(
    get,
    path = "/events/participant-names",
    operation_id = "list_event_participant_names",
    tag = "events",
    responses(
        (status = 200, description = "Names, the most recent first", body = Vec<String>),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn participant_names(
    State(state): State<AppState>,
    inventory: CurrentInventory,
) -> Result<Json<Vec<String>>, ApiError> {
    Ok(Json(
        db::events::participant_names(&state.pool, inventory.id()).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/events/{id}",
    operation_id = "get_event",
    tag = "events",
    params(("id" = Uuid, Path, description = "Event ID")),
    responses(
        (status = 200, description = "The event with its participants, sessions, preparation amounts, cost lines and settlement (a final event: the snapshot)", body = Event),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found` (also in the trash)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn get(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Event>, ApiError> {
    let mut tx = state.pool.begin().await?;
    let event = reload(&mut tx, inventory.id(), id, Some(false)).await?;
    tx.commit().await?;
    Ok(Json(event))
}

/// `PUT /events/{id}`: the whole editable event as the body has it.
#[utoipa::path(
    put,
    path = "/events/{id}",
    operation_id = "update_event",
    tag = "events",
    params(("id" = Uuid, Path, description = "Event ID")),
    request_body = EventInput,
    responses(
        (status = 200, description = "The event with its settlement", body = Event),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: the event (also in the trash), or an ID of the body", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`version_conflict`, with the event as it is; `event_final`: read-only until reopened; `participant_in_use`: a participant left out is named by session lines (reassign them first)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "As for a new event; `version`: `required`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn update(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<EventInput>,
) -> Result<Json<Event>, ApiError> {
    let Some(version) = input.version else {
        return Err(ApiError::field("version", "required"));
    };
    if input.client_id.is_some() {
        return Err(ApiError::field("client_id", "invalid"));
    }
    let mut fields = Fields::new(input)?;
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let current = draft(&mut tx, scope, id, version).await?;
    resolve_place(&mut tx, scope, &mut fields).await?;
    let columns = resolve_participants(&mut tx, scope, &fields, &current.participants).await?;
    let participants =
        write_participants(&mut tx, scope, id, &columns, &current.participants).await?;
    write_cost_lines(&mut tx, scope, id, &fields.lines, &participants).await?;
    write_prep_rates(&mut tx, scope, id, &fields.prep_rates).await?;
    write_box_prices(&mut tx, scope, id, &fields.box_prices).await?;
    sqlx::query!(
        "UPDATE events SET name = $3, date = $4, place_id = $5, facility_id = $6, note = $7,
                prep_include_self = $8, version = version + 1
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
        fields.name,
        fields.date,
        fields.place_id,
        fields.facility_id,
        fields.note,
        fields.prep_include_self,
    )
    .execute(&mut *tx)
    .await?;
    let event = reload(&mut tx, scope, id, Some(false)).await?;
    tx.commit().await?;
    Ok(Json(event))
}

/// `DELETE /events/{id}`: to the trash, restorable for 30 days. Only a draft without sessions
/// (its sessions in the trash stay with it and go with it for good).
#[utoipa::path(
    delete,
    path = "/events/{id}",
    operation_id = "trash_event",
    tag = "events",
    params(("id" = Uuid, Path, description = "Event ID")),
    responses(
        (status = 204, description = "In the trash"),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found` (also when it is in the trash already)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`event_final`: reopen it first; `has_sessions`: sessions of the event are not in the trash", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn trash(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let found = sqlx::query!(
        r#"SELECT e.status AS "status: EventStatus",
                  EXISTS (SELECT 1 FROM range_sessions s
                          WHERE s.event_id = e.id AND s.deleted_at IS NULL) AS "sessions!"
           FROM events e WHERE e.id = $1 AND e.inventory_id = $2 AND e.deleted_at IS NULL"#,
        id,
        scope.get(),
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    if found.status == EventStatus::Final {
        return Err(ApiError::Conflict("event_final"));
    }
    if found.sessions {
        return Err(ApiError::Conflict("has_sessions"));
    }
    sqlx::query!(
        "UPDATE events SET deleted_at = now(), version = version + 1
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    db::events::purge_trash(&mut tx, scope).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /events/{id}/restore`: back from the trash (within 30 days), as a draft.
#[utoipa::path(
    post,
    path = "/events/{id}/restore",
    operation_id = "restore_event",
    tag = "events",
    params(("id" = Uuid, Path, description = "Event ID")),
    responses(
        (status = 200, description = "The event", body = Event),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: not in the trash (or longer than 30 days)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn restore(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Event>, ApiError> {
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    sqlx::query_scalar!(
        "UPDATE events SET deleted_at = NULL, version = version + 1
         WHERE id = $1 AND inventory_id = $2 AND deleted_at > now() - interval '30 days'
         RETURNING id",
        id,
        scope.get(),
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    let event = reload(&mut tx, scope, id, Some(false)).await?;
    tx.commit().await?;
    Ok(Json(event))
}

/// `POST /events/{id}/finalise` ("Abschliessen"): stores the settlement as it is calculated now
/// (the snapshot); the event and its sessions are read-only from then on.
#[utoipa::path(
    post,
    path = "/events/{id}/finalise",
    operation_id = "finalise_event",
    tag = "events",
    params(("id" = Uuid, Path, description = "Event ID")),
    request_body = VersionInput,
    responses(
        (status = 200, description = "The final event, shown from its snapshot", body = Event),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found` (also in the trash)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`version_conflict`, with the event as it is (also after a write of one of its sessions); `event_final`: final already; `settlement_incomplete`: a line nobody carries, unallocated rounds, or a number out of bounds", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn finalise(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<VersionInput>,
) -> Result<Json<Event>, ApiError> {
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let current = draft(&mut tx, scope, id, input.version).await?;
    let snapshot = match &current.settlement {
        Some(settlement) if settlement.complete => {
            serde_json::to_value(settlement).map_err(ApiError::internal)?
        }
        _ => return Err(ApiError::Conflict("settlement_incomplete")),
    };
    sqlx::query!(
        "UPDATE events SET status = 'final', finalised_at = now(), snapshot = $3,
                version = version + 1
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
        snapshot,
    )
    .execute(&mut *tx)
    .await?;
    let event = reload(&mut tx, scope, id, Some(false)).await?;
    tx.commit().await?;
    Ok(Json(event))
}

/// `POST /events/{id}/reopen`: back to a draft; the snapshot is discarded and the settlement is
/// calculated again from the sessions and prices as they are now. "bezahlt" stays. The page
/// asks for a confirmation first.
#[utoipa::path(
    post,
    path = "/events/{id}/reopen",
    operation_id = "reopen_event",
    tag = "events",
    params(("id" = Uuid, Path, description = "Event ID")),
    request_body = VersionInput,
    responses(
        (status = 200, description = "The event as a draft", body = Event),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found` (also in the trash)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`version_conflict`, with the event as it is; `event_draft`: it is not final", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn reopen(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<VersionInput>,
) -> Result<Json<Event>, ApiError> {
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let current = reload(&mut tx, scope, id, Some(false)).await?;
    version_matches(&current, current.version, input.version)?;
    if current.status != EventStatus::Final {
        return Err(ApiError::Conflict("event_draft"));
    }
    sqlx::query!(
        "UPDATE events SET status = 'draft', finalised_at = NULL, snapshot = NULL,
                version = version + 1
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    let event = reload(&mut tx, scope, id, Some(false)).await?;
    tx.commit().await?;
    Ok(Json(event))
}

/// `PUT /events/{id}/participants/{participant_id}/paid`: ticks "bezahlt" of a participant (not
/// the user) or takes the tick back; also on a final event.
#[utoipa::path(
    put,
    path = "/events/{id}/participants/{participant_id}/paid",
    operation_id = "set_event_participant_paid",
    tag = "events",
    params(
        ("id" = Uuid, Path, description = "Event ID"),
        ("participant_id" = Uuid, Path, description = "Participant ID"),
    ),
    request_body = PaidInput,
    responses(
        (status = 200, description = "The event", body = Event),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: the event (also in the trash), or not one of its participants", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`version_conflict`, with the event as it is", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`participant_id`: `invalid` (the user); `paid_on`: `invalid` (without `paid`)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn set_paid(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath((id, participant)): ApiPath<(Uuid, Uuid)>,
    ApiJson(input): ApiJson<PaidInput>,
) -> Result<Json<Event>, ApiError> {
    if !input.paid && input.paid_on.is_some() {
        return Err(ApiError::field("paid_on", "invalid"));
    }
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let current = reload(&mut tx, scope, id, Some(false)).await?;
    let found = current
        .participants
        .iter()
        .find(|p| p.id == participant)
        .ok_or(ApiError::NotFound)?;
    version_matches(&current, current.version, input.version)?;
    if found.is_self {
        return Err(ApiError::field("participant_id", "invalid"));
    }
    let paid_on = input.paid.then(|| input.paid_on.unwrap_or_else(today));
    sqlx::query!(
        "UPDATE event_participants SET paid_on = $3 WHERE id = $1 AND inventory_id = $2",
        participant,
        scope.get(),
        paid_on,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE events SET version = version + 1 WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    let event = reload(&mut tx, scope, id, Some(false)).await?;
    tx.commit().await?;
    Ok(Json(event))
}
