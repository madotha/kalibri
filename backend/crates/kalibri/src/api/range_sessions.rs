//! `/range-sessions` (M2.2, `concept/data-model.md` 5, `flows.md` 3): shooting sessions with
//! their lines, booked out of the boxes in the same transaction.
//!
//! - Every handler takes [`CurrentInventory`]; a session, place, facility, item, product,
//!   calibre or box of another inventory answers `404` like an unknown one. Every write holds
//!   the inventory's row ([`db::lists::locked`]), so writes of one inventory, bookings of boxes
//!   included, run one after the other.
//! - Saving, editing, deleting (to the trash) and restoring are one transaction each, and book
//!   through [`db::range_sessions::rebook`] (`db::ammo::book_all`): the movements of a session
//!   are replaced in one statement, so the ledger's bounds are checked on the result only.
//! - `client_id` (made by the form with its draft): a second `POST` with the same ID creates
//!   nothing and answers the session saved first (`200`), also while both run at once.
//! - The trash: `DELETE` puts the session there and gives its rounds back to the boxes at once;
//!   `POST …/restore` within 30 days books it again (chosen boxes as chosen, the others oldest
//!   first; what the stock no longer holds becomes unallocated, nothing is refused).
//! - A session of an event (M3.2, `event_id`, named when it is saved and kept): each line has a
//!   participant of that event (left out: a kept line keeps its own, a new one is the user's).
//!   While the event is final, the session cannot be edited, put into the trash or restored
//!   (`409 event_final`); every write of it keeps the event's preparation rows in step
//!   ([`db::events::sessions_changed`]).

use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{CurrentInventory, InventoryId},
    api::{
        ammo::{BOX_ROUNDS_MAX, version_matches},
        events::session_event,
        extract::{ApiJson, ApiPath},
        items::Check,
        lists::one,
        mounts::today,
    },
    db::{
        self,
        lists::ItemKind,
        range_sessions::{ChosenBox, RangeSession, SessionSummary},
    },
    error::{ApiError, ProblemDoc},
    web::AppState,
};

/// Most lines in one session.
pub const LINES_MAX: usize = 200;
pub const NOTE_MAX: usize = 2000;
pub const LINE_NOTE_MAX: usize = 1000;
pub const FOREIGN_WEAPON_MAX: usize = 100;
pub const FOREIGN_AMMO_MAX: usize = 200;
pub const DEFECT_CAUSE_MAX: usize = 200;
/// Most shots or rounds of one line, and most chosen boxes.
pub const ROUNDS_MAX: i32 = BOX_ROUNDS_MAX;
pub const CHOSEN_MAX: usize = 100;

/// A line as the form sends it.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LineInput {
    /// The line's ID when the session is edited (it keeps its boxes); left out for a new line.
    pub id: Option<Uuid>,
    /// A weapon of the inventory (kind `shooting`, own or borrowed).
    pub item_id: Option<Uuid>,
    /// A one-off weapon that is not in the inventory; not together with `item_id`.
    pub foreign_weapon: Option<String>,
    /// A participant of the session's event (only in a session of an event); left out: a line
    /// with its `id` keeps its participant, a new line is the user's.
    pub participant_id: Option<Uuid>,
    /// A product of the stock; exactly one of `ammo_type_id` and `foreign_ammo`.
    pub ammo_type_id: Option<Uuid>,
    /// Foreign ammunition (brand and description): counts for the weapon, books no stock.
    pub foreign_ammo: Option<String>,
    /// The calibre of the foreign ammunition.
    pub foreign_calibre_id: Option<Uuid>,
    /// The price of the foreign ammunition of this line in Rappen, for the settlement of an
    /// event (the line's participant pays it); only with `foreign_ammo`. Left out: a line with
    /// its `id` keeps its price, a new line has none (0 in a settlement).
    pub foreign_price_rappen: Option<i64>,
    /// 0 to 1 000 000.
    pub shots: i32,
    /// Rounds that did not fire or could not be used, 0 to 1 000 000: they leave the stock with
    /// the line but are no shots (the weapon's round count does not include them).
    #[serde(default)]
    pub defective: i32,
    /// Why they failed, only with defective rounds; left out: the cause is unknown.
    pub defect_cause: Option<String>,
    /// Rounds that leave the stock, at least the defective ones; left out: the shots plus the
    /// defective rounds, for reusable ammunition the defective ones.
    pub consumed: Option<i32>,
    #[serde(default)]
    pub approximate: bool,
    /// The boxes chosen ("Schachteln wählen"), adding up to `consumed`; left out: the app
    /// chooses (an edited line keeps its boxes, then oldest first).
    pub boxes: Option<Vec<ChosenBox>>,
    pub note: Option<String>,
}

/// A new session (`POST`, with `client_id`), or the whole session (`PUT`, with `version`).
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SessionInput {
    /// Made by the form with its draft: the same ID saves once. Only for a new session.
    pub client_id: Option<Uuid>,
    /// The event (Anlass) the session is part of, named when it is saved; an edit may repeat
    /// it or leave it out (the session stays in its event), not change it.
    pub event_id: Option<Uuid>,
    /// Today if not named.
    #[serde(default, with = "crate::db::items::iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub date: Option<Date>,
    pub place_id: Option<Uuid>,
    /// A facility of the place; the place follows from it when left out.
    pub facility_id: Option<Uuid>,
    pub note: Option<String>,
    /// 1 to 200, in their order.
    pub lines: Vec<LineInput>,
    /// Required for `PUT`.
    pub version: Option<i32>,
}

/// A checked [`LineInput`].
struct Line {
    id: Option<Uuid>,
    item_id: Option<Uuid>,
    foreign_weapon: Option<String>,
    participant_id: Option<Uuid>,
    ammo_type_id: Option<Uuid>,
    foreign_ammo: Option<String>,
    foreign_calibre_id: Option<Uuid>,
    foreign_price_rappen: Option<i64>,
    shots: i32,
    defective: i32,
    defect_cause: Option<String>,
    consumed: Option<i32>,
    approximate: bool,
    boxes: Option<Vec<ChosenBox>>,
    note: Option<String>,
}

/// A checked [`SessionInput`].
struct Fields {
    event_id: Option<Uuid>,
    date: Date,
    place_id: Option<Uuid>,
    facility_id: Option<Uuid>,
    note: Option<String>,
    lines: Vec<Line>,
}

fn rounds(check: &mut Check, field: &str, value: i32) {
    if !(0..=ROUNDS_MAX).contains(&value) {
        check.reject(field, "invalid");
    }
}

fn checked_line(check: &mut Check, index: usize, input: LineInput) -> Line {
    let at = |field: &str| format!("lines[{index}].{field}");
    let foreign_weapon = check.text(
        &at("foreign_weapon"),
        input.foreign_weapon.as_deref(),
        FOREIGN_WEAPON_MAX,
        false,
    );
    if input.item_id.is_some() && foreign_weapon.is_some() {
        check.reject(&at("foreign_weapon"), "invalid");
    }
    let foreign_ammo = check.text(
        &at("foreign_ammo"),
        input.foreign_ammo.as_deref(),
        FOREIGN_AMMO_MAX,
        false,
    );
    match (input.ammo_type_id, &foreign_ammo) {
        (None, None) => check.reject(&at("ammo_type_id"), "required"),
        (Some(_), Some(_)) => check.reject(&at("foreign_ammo"), "invalid"),
        _ => {}
    }
    if input.foreign_calibre_id.is_some() && foreign_ammo.is_none() {
        check.reject(&at("foreign_calibre_id"), "invalid");
    }
    let foreign_price_rappen =
        check.amount(&at("foreign_price_rappen"), input.foreign_price_rappen);
    if foreign_price_rappen.is_some() && foreign_ammo.is_none() {
        check.reject(&at("foreign_price_rappen"), "invalid");
    }
    rounds(check, &at("shots"), input.shots);
    rounds(check, &at("defective"), input.defective);
    let defect_cause = check.text(
        &at("defect_cause"),
        input.defect_cause.as_deref(),
        DEFECT_CAUSE_MAX,
        false,
    );
    if defect_cause.is_some() && input.defective == 0 {
        check.reject(&at("defective"), "required");
    }
    if let Some(consumed) = input.consumed {
        rounds(check, &at("consumed"), consumed);
    }
    if let Some(boxes) = &input.boxes {
        let field = at("boxes");
        if input.ammo_type_id.is_none() || boxes.len() > CHOSEN_MAX {
            check.reject(&field, "invalid");
        }
        for (i, chosen) in boxes.iter().enumerate() {
            if !(1..=ROUNDS_MAX).contains(&chosen.rounds) {
                check.reject(&format!("{field}[{i}].rounds"), "invalid");
            }
            if boxes[..i].iter().any(|c| c.box_id == chosen.box_id) {
                check.reject(&field, "invalid");
            }
        }
    }
    Line {
        id: input.id,
        item_id: input.item_id,
        foreign_weapon,
        participant_id: input.participant_id,
        ammo_type_id: input.ammo_type_id,
        foreign_ammo,
        foreign_calibre_id: input.foreign_calibre_id,
        foreign_price_rappen,
        shots: input.shots,
        defective: input.defective,
        defect_cause,
        consumed: input.consumed,
        approximate: input.approximate,
        boxes: input.boxes.filter(|b| !b.is_empty()),
        note: check.text(&at("note"), input.note.as_deref(), LINE_NOTE_MAX, true),
    }
}

impl Fields {
    fn new(input: SessionInput) -> Result<Self, ApiError> {
        let mut check = Check::default();
        let note = check.text("note", input.note.as_deref(), NOTE_MAX, true);
        if input.lines.is_empty() {
            check.reject("lines", "required");
        } else if input.lines.len() > LINES_MAX {
            check.reject("lines", "too_long");
        }
        let mut lines = Vec::with_capacity(input.lines.len());
        for (index, line) in input.lines.into_iter().enumerate() {
            let line = checked_line(&mut check, index, line);
            if let Some(id) = line.id
                && lines.iter().any(|l: &Line| l.id == Some(id))
            {
                check.reject(&format!("lines[{index}].id"), "invalid");
            }
            lines.push(line);
        }
        check.done()?;
        Ok(Self {
            event_id: input.event_id,
            date: input.date.unwrap_or_else(today),
            place_id: input.place_id,
            facility_id: input.facility_id,
            note,
            lines,
        })
    }
}

/// A line of the session as it is stored now, for an edit.
struct Existing {
    id: Uuid,
    item_id: Option<Uuid>,
    participant_id: Option<Uuid>,
    foreign_price_rappen: Option<i64>,
}

/// What the references of a line resolve to.
struct Resolved {
    /// `consumed` per line, from the product's `reusable`.
    consumed: Vec<i32>,
    /// The participant per line (only in a session of an event).
    participants: Vec<Option<Uuid>>,
    /// The price of foreign ammunition per line.
    foreign_prices: Vec<Option<i64>>,
}

/// A weapon of the inventory (`404` otherwise); one in the trash only where the line named it
/// already (an old session stays editable).
async fn weapon(
    tx: &mut PgConnection,
    scope: InventoryId,
    item: Uuid,
    before: Option<&Existing>,
    field: &str,
) -> Result<(), ApiError> {
    let found = sqlx::query!(
        r#"SELECT c.kind AS "kind: ItemKind", i.deleted_at IS NOT NULL AS "trashed!"
           FROM items i JOIN categories c ON c.id = i.category_id
           WHERE i.id = $1 AND i.inventory_id = $2"#,
        item,
        scope.get(),
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    if found.trashed && before.and_then(|b| b.item_id) != Some(item) {
        return Err(ApiError::NotFound);
    }
    if found.kind != Some(ItemKind::Shooting) {
        return Err(ApiError::field(field, "invalid"));
    }
    Ok(())
}

/// The participant of a line: the one named, which must be of the session's event (`event`:
/// its ID and its user's participant); else the one the line had, else the user. `None`
/// outside an event, where naming one is `invalid`.
async fn participant(
    tx: &mut PgConnection,
    scope: InventoryId,
    index: usize,
    line: &Line,
    before: Option<&Existing>,
    event: Option<(Uuid, Uuid)>,
) -> Result<Option<Uuid>, ApiError> {
    let field = format!("lines[{index}].participant_id");
    match (line.participant_id, event) {
        (Some(_), None) => Err(ApiError::field(&field, "invalid")),
        (Some(participant), Some((event, _))) => {
            let of = sqlx::query_scalar!(
                "SELECT event_id FROM event_participants WHERE id = $1 AND inventory_id = $2",
                participant,
                scope.get(),
            )
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(ApiError::NotFound)?;
            if of == event {
                Ok(Some(participant))
            } else {
                Err(ApiError::field(&field, "invalid"))
            }
        }
        (None, Some((_, user))) => Ok(Some(before.and_then(|b| b.participant_id).unwrap_or(user))),
        (None, None) => Ok(None),
    }
}

/// Checks every ID of the body against the inventory (`404` for an unknown one or another
/// inventory's) and fills in the place of a facility. An item in the trash only where the line
/// named it already (an old session stays editable). `event`: the session's event and its
/// user's participant.
async fn resolve(
    tx: &mut PgConnection,
    scope: InventoryId,
    fields: &mut Fields,
    existing: &[Existing],
    event: Option<(Uuid, Uuid)>,
) -> Result<Resolved, ApiError> {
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
    let mut consumed = Vec::with_capacity(fields.lines.len());
    let mut participants = Vec::with_capacity(fields.lines.len());
    let mut foreign_prices = Vec::with_capacity(fields.lines.len());
    for (index, line) in fields.lines.iter().enumerate() {
        let at = |field: &str| format!("lines[{index}].{field}");
        let before = match line.id {
            Some(id) => Some(
                existing
                    .iter()
                    .find(|e| e.id == id)
                    .ok_or_else(|| ApiError::field(&at("id"), "invalid"))?,
            ),
            None => None,
        };
        participants.push(participant(&mut *tx, scope, index, line, before, event).await?);
        foreign_prices.push(match line.foreign_price_rappen {
            Some(price) => Some(price),
            None if line.foreign_ammo.is_some() => before.and_then(|b| b.foreign_price_rappen),
            None => None,
        });
        if let Some(item) = line.item_id {
            weapon(&mut *tx, scope, item, before, &at("item_id")).await?;
        }
        if let Some(calibre) = line.foreign_calibre_id {
            one(db::lists::calibres(&mut *tx, scope, Some(calibre)).await?)?;
        }
        let reusable = match line.ammo_type_id {
            Some(product) => sqlx::query_scalar!(
                "SELECT reusable FROM ammo_types WHERE id = $1 AND inventory_id = $2",
                product,
                scope.get(),
            )
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(ApiError::NotFound)?,
            None => false,
        };
        let n = match kalibri_calc::consumed(
            i64::from(line.shots),
            i64::from(line.defective),
            line.consumed.map(i64::from),
            reusable,
        ) {
            Ok(n) if n <= i64::from(ROUNDS_MAX) => i32::try_from(n).map_err(ApiError::internal)?,
            // The shots and the defective rounds together are more than a line may consume.
            Ok(_) => return Err(ApiError::field(&at("defective"), "invalid")),
            Err(kalibri_calc::CalcError::Defective) => {
                return Err(ApiError::field(&at("defective"), "too_large"));
            }
            Err(_) => return Err(ApiError::field(&at("consumed"), "invalid")),
        };
        if let Some(boxes) = &line.boxes {
            let ids: Vec<Uuid> = boxes.iter().map(|b| b.box_id).collect();
            let found = sqlx::query!(
                "SELECT id, ammo_type_id FROM ammo_boxes
                 WHERE inventory_id = $1 AND id = ANY($2) AND deleted_at IS NULL",
                scope.get(),
                &ids,
            )
            .fetch_all(&mut *tx)
            .await?;
            if found.len() != ids.len() {
                return Err(ApiError::NotFound);
            }
            if found
                .iter()
                .any(|b| Some(b.ammo_type_id) != line.ammo_type_id)
            {
                return Err(ApiError::field(&at("boxes"), "invalid"));
            }
            let sum: i64 = boxes.iter().map(|b| i64::from(b.rounds)).sum();
            if sum != i64::from(n) {
                return Err(ApiError::field(&at("boxes"), "sum"));
            }
        }
        consumed.push(n);
    }
    Ok(Resolved {
        consumed,
        participants,
        foreign_prices,
    })
}

/// Writes the lines of the session as the body has them: updates those with an ID, inserts the
/// others, and replaces the chosen boxes. Returns the lines that are no longer in the body:
/// they go after their movements ([`delete_lines`]).
async fn write_lines(
    tx: &mut PgConnection,
    scope: InventoryId,
    session: Uuid,
    fields: &Fields,
    resolved: &Resolved,
    existing: &[Existing],
    history: bool,
) -> Result<Vec<Uuid>, ApiError> {
    let scope_id = scope.get();
    sqlx::query!(
        "DELETE FROM session_line_boxes c USING session_lines l
         WHERE l.id = c.session_line_id AND l.session_id = $1 AND c.inventory_id = $2",
        session,
        scope_id,
    )
    .execute(&mut *tx)
    .await?;
    let mut kept = Vec::new();
    for (index, (line, consumed)) in fields.lines.iter().zip(&resolved.consumed).enumerate() {
        let participant = resolved.participants[index];
        let foreign_price = resolved.foreign_prices[index];
        let sort = i32::try_from(index).map_err(ApiError::internal)?;
        // A session of the past (imported) never books stock, also when edited.
        let books_stock = line.ammo_type_id.is_some() && !history;
        let id = if let Some(id) = line.id {
            sqlx::query!(
                "UPDATE session_lines SET sort = $3, item_id = $4, foreign_weapon = $5,
                        ammo_type_id = $6, foreign_ammo = $7, foreign_calibre_id = $8,
                        shots = $9, consumed = $10, approximate = $11, books_stock = $12,
                        unallocated = 0, note = $13, defective = $14, defect_cause = $15,
                        participant_id = $16, foreign_price_rappen = $17
                 WHERE id = $1 AND inventory_id = $2",
                id,
                scope_id,
                sort,
                line.item_id,
                line.foreign_weapon,
                line.ammo_type_id,
                line.foreign_ammo,
                line.foreign_calibre_id,
                line.shots,
                consumed,
                line.approximate,
                books_stock,
                line.note,
                line.defective,
                line.defect_cause,
                participant,
                foreign_price,
            )
            .execute(&mut *tx)
            .await?;
            id
        } else {
            sqlx::query_scalar!(
                "INSERT INTO session_lines (inventory_id, session_id, sort, item_id,
                        foreign_weapon, ammo_type_id, foreign_ammo, foreign_calibre_id, shots,
                        consumed, approximate, books_stock, note, defective, defect_cause,
                        participant_id, foreign_price_rappen)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16,
                         $17)
                 RETURNING id",
                scope_id,
                session,
                sort,
                line.item_id,
                line.foreign_weapon,
                line.ammo_type_id,
                line.foreign_ammo,
                line.foreign_calibre_id,
                line.shots,
                consumed,
                line.approximate,
                books_stock,
                line.note,
                line.defective,
                line.defect_cause,
                participant,
                foreign_price,
            )
            .fetch_one(&mut *tx)
            .await?
        };
        kept.push(id);
        if let Some(boxes) = &line.boxes {
            let ids: Vec<Uuid> = boxes.iter().map(|b| b.box_id).collect();
            let counts: Vec<i32> = boxes.iter().map(|b| b.rounds).collect();
            sqlx::query!(
                "INSERT INTO session_line_boxes (inventory_id, session_line_id, box_id, sort,
                                                 rounds)
                 SELECT $1, $2, c.box_id, (c.n - 1)::int4, c.rounds
                 FROM unnest($3::uuid[], $4::int4[]) WITH ORDINALITY AS c(box_id, rounds, n)",
                scope_id,
                id,
                &ids,
                &counts,
            )
            .execute(&mut *tx)
            .await?;
        }
    }
    Ok(existing
        .iter()
        .map(|e| e.id)
        .filter(|id| !kept.contains(id))
        .collect())
}

async fn delete_lines(
    tx: &mut PgConnection,
    scope: InventoryId,
    gone: &[Uuid],
) -> Result<(), ApiError> {
    if !gone.is_empty() {
        sqlx::query!(
            "DELETE FROM session_lines WHERE inventory_id = $1 AND id = ANY($2)",
            scope.get(),
            gone,
        )
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

async fn reload(
    tx: &mut PgConnection,
    scope: InventoryId,
    id: Uuid,
    trash: Option<bool>,
) -> Result<RangeSession, ApiError> {
    db::range_sessions::detail(tx, scope, id, trash)
        .await?
        .ok_or(ApiError::NotFound)
}

const UNAUTHORIZED: &str = "`unauthorized`: not signed in";
const BODY_ERRORS: &str = "`lines`: `required`, `too_long` (more than 200); `lines[i].ammo_type_id`: \
    `required` (no ammunition); `lines[i].foreign_ammo`: `invalid` (together with a product); \
    `lines[i].foreign_weapon`: `invalid` (together with an item); `lines[i].foreign_calibre_id`: \
    `invalid` (without foreign ammunition); `lines[i].item_id`: `invalid` (not a weapon); \
    `lines[i].shots`, `lines[i].consumed`, `lines[i].boxes[j].rounds`: `invalid`; \
    `lines[i].defective`: `invalid` (also when the shots and it add up to more than 1 000 000), \
    `too_large` (more than the typed `consumed`), `required` (0 with a `defect_cause`); \
    `lines[i].boxes`: `invalid` (a box twice, of another product, without a product, or in a \
    session of the past), `sum` \
    (does not add up to `consumed`); `lines[i].id`: `invalid` (not a line of this session, or \
    twice); `lines[i].participant_id`: `invalid` (not a participant of the session's event, or \
    a session without an event); `lines[i].foreign_price_rappen`: `invalid` (out of bounds, or \
    without foreign ammunition); `facility_id`: `invalid` (of another place); texts: \
    `too_long`, `invalid`";

/// Writes a checked new session and books it: the one way a session is made.
async fn insert(
    tx: &mut PgConnection,
    scope: InventoryId,
    client_id: Option<Uuid>,
    mut fields: Fields,
) -> Result<Uuid, ApiError> {
    let event = match fields.event_id {
        Some(event) => Some((event, session_event(&mut *tx, scope, event, true).await?)),
        None => None,
    };
    let resolved = resolve(&mut *tx, scope, &mut fields, &[], event).await?;
    let id = sqlx::query_scalar!(
        "INSERT INTO range_sessions (inventory_id, date, place_id, facility_id, note, client_id,
                                     event_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
        scope.get(),
        fields.date,
        fields.place_id,
        fields.facility_id,
        fields.note,
        client_id,
        fields.event_id,
    )
    .fetch_one(&mut *tx)
    .await?;
    write_lines(&mut *tx, scope, id, &fields, &resolved, &[], false).await?;
    db::range_sessions::rebook(tx, scope, id, fields.date, &[]).await?;
    if let Some(event) = fields.event_id {
        db::events::sessions_changed(tx, scope, event).await?;
    }
    Ok(id)
}

/// A new session from inside the app (the demo seed), checked and booked as `POST` does it.
/// The caller holds the inventory's row.
pub(crate) async fn add(
    tx: &mut PgConnection,
    scope: InventoryId,
    input: SessionInput,
) -> Result<Uuid, ApiError> {
    let fields = Fields::new(input)?;
    insert(tx, scope, None, fields).await
}

/// `GET /range-sessions`: the sessions, newest first.
#[utoipa::path(
    get,
    path = "/range-sessions",
    operation_id = "list_range_sessions",
    tag = "sessions",
    responses(
        (status = 200, description = "Sessions not in the trash, by date, newest first", body = Vec<SessionSummary>),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn list(
    State(state): State<AppState>,
    inventory: CurrentInventory,
) -> Result<Json<Vec<SessionSummary>>, ApiError> {
    Ok(Json(
        db::range_sessions::summaries(&state.pool, inventory.id(), false, None, None).await?,
    ))
}

/// `POST /range-sessions`: a session with its lines, booked out of the boxes in one
/// transaction. With a `client_id` that saved a session before, nothing is written and that
/// session is the answer (`200`).
#[utoipa::path(
    post,
    path = "/range-sessions",
    operation_id = "create_range_session",
    tag = "sessions",
    request_body = SessionInput,
    responses(
        (status = 201, description = "The session with its lines and the boxes they took", body = RangeSession),
        (status = 200, description = "The session that this `client_id` saved before; nothing was written", body = RangeSession),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: an event, participant, place, facility, item, product, calibre or box that is not one of this inventory (or in the trash)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`event_final`: the event is final; reopen it first", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = BODY_ERRORS, body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn create(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiJson(input): ApiJson<SessionInput>,
) -> Result<(StatusCode, Json<RangeSession>), ApiError> {
    let client_id = input.client_id;
    if input.version.is_some() {
        return Err(ApiError::field("version", "invalid"));
    }
    let fields = Fields::new(input)?;
    if let Some(index) = fields.lines.iter().position(|l| l.id.is_some()) {
        return Err(ApiError::field(&format!("lines[{index}].id"), "invalid"));
    }
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    if let Some(client_id) = client_id {
        let saved = sqlx::query_scalar!(
            "SELECT id FROM range_sessions WHERE inventory_id = $1 AND client_id = $2",
            scope.get(),
            client_id,
        )
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(id) = saved {
            let session = reload(&mut tx, scope, id, None).await?;
            tx.commit().await?;
            return Ok((StatusCode::OK, Json(session)));
        }
    }
    let id = insert(&mut tx, scope, client_id, fields).await?;
    let session = reload(&mut tx, scope, id, Some(false)).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(session)))
}

#[utoipa::path(
    get,
    path = "/range-sessions/{id}",
    operation_id = "get_range_session",
    tag = "sessions",
    params(("id" = Uuid, Path, description = "Session ID")),
    responses(
        (status = 200, description = "The session with its lines, the boxes they took, their cost, and the hint for chosen boxes", body = RangeSession),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found` (also in the trash)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn get(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<RangeSession>, ApiError> {
    let mut tx = state.pool.begin().await?;
    let session = reload(&mut tx, inventory.id(), id, Some(false)).await?;
    tx.commit().await?;
    Ok(Json(session))
}

/// `PUT /range-sessions/{id}`: the whole session as the body has it, booked again in one
/// transaction. A line with its `id` keeps its boxes as far as they hold the rounds; more rounds
/// come oldest first. For chosen boxes, what a box no longer holds (a later session emptied it)
/// becomes unallocated.
#[utoipa::path(
    put,
    path = "/range-sessions/{id}",
    operation_id = "update_range_session",
    tag = "sessions",
    params(("id" = Uuid, Path, description = "Session ID")),
    request_body = SessionInput,
    responses(
        (status = 200, description = "The session", body = RangeSession),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: the session (also in the trash), or an ID of the body", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`version_conflict`, with the session as it is; `stock_changed`: a stock count corrected a box so that the session's rounds no longer fit back into it; `event_final`: its event is final (read-only until reopened)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "As for a new session; `version`: `required`; `event_id`: `invalid` (another event than the session's)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn update(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<SessionInput>,
) -> Result<Json<RangeSession>, ApiError> {
    let Some(version) = input.version else {
        return Err(ApiError::field("version", "required"));
    };
    let mut fields = Fields::new(input)?;
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let current = reload(&mut tx, scope, id, Some(false)).await?;
    version_matches(&current, current.version, version)?;
    if fields.event_id.is_some() && fields.event_id != current.event_id {
        return Err(ApiError::field("event_id", "invalid"));
    }
    let event = match current.event_id {
        Some(event) => Some((event, session_event(&mut tx, scope, event, false).await?)),
        None => None,
    };
    let existing: Vec<Existing> = current
        .lines
        .iter()
        .map(|l| Existing {
            id: l.id,
            item_id: l.item_id,
            participant_id: l.participant_id,
            foreign_price_rappen: l.foreign_price_rappen,
        })
        .collect();
    let resolved = resolve(&mut tx, scope, &mut fields, &existing, event).await?;
    sqlx::query!(
        "UPDATE range_sessions SET date = $3, place_id = $4, facility_id = $5, note = $6,
                version = version + 1
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
        fields.date,
        fields.place_id,
        fields.facility_id,
        fields.note,
    )
    .execute(&mut *tx)
    .await?;
    if current.history
        && let Some(index) = fields.lines.iter().position(|l| l.boxes.is_some())
    {
        return Err(ApiError::field(&format!("lines[{index}].boxes"), "invalid"));
    }
    let gone = write_lines(
        &mut tx,
        scope,
        id,
        &fields,
        &resolved,
        &existing,
        current.history,
    )
    .await?;
    db::range_sessions::rebook(&mut tx, scope, id, fields.date, &gone).await?;
    delete_lines(&mut tx, scope, &gone).await?;
    if let Some(event) = current.event_id {
        db::events::sessions_changed(&mut tx, scope, event).await?;
    }
    let session = reload(&mut tx, scope, id, Some(false)).await?;
    tx.commit().await?;
    Ok(Json(session))
}

/// `DELETE /range-sessions/{id}`: to the trash; its rounds go back into their boxes at once.
/// Restorable for 30 days, then deleted for good.
#[utoipa::path(
    delete,
    path = "/range-sessions/{id}",
    operation_id = "trash_range_session",
    tag = "sessions",
    params(("id" = Uuid, Path, description = "Session ID")),
    responses(
        (status = 204, description = "In the trash; the boxes hold its rounds again"),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found` (also when it is in the trash already)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`stock_changed`: a stock count corrected a box so that the session's rounds no longer fit back into it; `event_final`: its event is final", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn trash(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let event = sqlx::query_scalar!(
        "UPDATE range_sessions SET deleted_at = now(), version = version + 1
         WHERE id = $1 AND inventory_id = $2 AND deleted_at IS NULL
         RETURNING event_id",
        id,
        scope.get(),
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    if let Some(event) = event {
        session_event(&mut tx, scope, event, false).await?;
    }
    db::range_sessions::unbook(&mut tx, scope, id).await?;
    if let Some(event) = event {
        db::events::sessions_changed(&mut tx, scope, event).await?;
    }
    db::range_sessions::purge_trash(&mut tx, scope).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /range-sessions/trash`: the sessions in the trash, the last deleted first.
#[utoipa::path(
    get,
    path = "/range-sessions/trash",
    operation_id = "list_range_session_trash",
    tag = "sessions",
    responses(
        (status = 200, description = "Sessions deleted in the last 30 days", body = Vec<SessionSummary>),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn trash_list(
    State(state): State<AppState>,
    inventory: CurrentInventory,
) -> Result<Json<Vec<SessionSummary>>, ApiError> {
    Ok(Json(
        db::range_sessions::summaries(&state.pool, inventory.id(), true, None, None).await?,
    ))
}

/// `POST /range-sessions/{id}/restore`: back from the trash and booked again: chosen boxes as
/// chosen, the other lines oldest first. What the stock no longer holds becomes unallocated
/// (an open task); restoring is never refused for it.
#[utoipa::path(
    post,
    path = "/range-sessions/{id}/restore",
    operation_id = "restore_range_session",
    tag = "sessions",
    params(("id" = Uuid, Path, description = "Session ID")),
    responses(
        (status = 200, description = "The session, booked again", body = RangeSession),
        (status = 401, description = UNAUTHORIZED, body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: not in the trash (or longer than 30 days)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`event_final`: its event is final; `event_in_trash`: its event is in the trash (restore that first)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn restore(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<RangeSession>, ApiError> {
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let restored = sqlx::query!(
        "UPDATE range_sessions SET deleted_at = NULL, version = version + 1
         WHERE id = $1 AND inventory_id = $2 AND deleted_at > now() - interval '30 days'
         RETURNING date, event_id",
        id,
        scope.get(),
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    if let Some(event) = restored.event_id {
        session_event(&mut tx, scope, event, false).await?;
    }
    db::range_sessions::rebook(&mut tx, scope, id, restored.date, &[]).await?;
    if let Some(event) = restored.event_id {
        db::events::sessions_changed(&mut tx, scope, event).await?;
    }
    let session = reload(&mut tx, scope, id, Some(false)).await?;
    tx.commit().await?;
    Ok(Json(session))
}
