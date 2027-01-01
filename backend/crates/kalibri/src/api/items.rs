//! `/items` (M1.5): weapons, blades, tools and accessories, with their calibres, borrowed
//! items, disposal and the trash (`concept/data-model.md` 3, `flows.md` 5).
//!
//! - Every handler takes [`CurrentInventory`]; another inventory's item, or a list entry of
//!   another inventory named in the body, answers `404` like an unknown one. Every write holds
//!   the inventory's row ([`db::lists::locked`]), so the label check holds and writes of one
//!   inventory run one after the other.
//! - Class A (serial number, notes, lender, buyer and remark of a disposal) is sealed with the
//!   data key before it is written, bound to (table, column, row ID, inventory ID). The row ID
//!   is therefore made here (a version 7 UUID) before the insert. List and detail answers say only
//!   whether a value is there; `GET /items/{id}/sensitive` shows the values of one item, at
//!   most 30 times a minute per user. Search never looks into class A; a full serial number is
//!   found through its keyed hash (`POST /items/serial-search`). Nothing here logs a value.
//! - While the data key is closed (`kalibri admin recover-data-key`), a stored value shows as
//!   `unreadable`, and writing one is refused with `409 data_key_unavailable`, never dropped.
//!   Everything else works.
//! - The trash: `DELETE` moves an item there; it is hidden everywhere but in `GET
//!   /items/trash`, restorable for 30 days, then deleted for good.

use std::sync::Arc;

use axum::{Json, extract::State, http::StatusCode};
use kalibri_crypto::{FieldKeys, Zeroizing, field::normalise_serial};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{CurrentInventory, InventoryId},
    api::{
        extract::{ApiJson, ApiPath, ApiQuery},
        mounts,
    },
    client_ip::ClientIp,
    db::{
        self,
        audit::Action,
        items::{
            Condition, DisposalKind, Item, ItemFilter, ItemStatus, Ownership, Sealed, Selection,
            iso_date,
        },
        lists::ItemKind,
    },
    error::{ApiError, FieldError, ProblemDoc},
    keys::{KeyError, Unlocked},
    sensitive::{self, Change, Column, Revealed},
    text,
    web::AppState,
};

/// Longest model, manufacturer-independent.
pub const MODEL_MAX: usize = 100;
pub const DESCRIPTION_MAX: usize = 2000;
pub const LABEL_MAX: usize = 30;
pub const ARTICLE_NO_MAX: usize = 100;
pub const URL_MAX: usize = 500;
pub const QUANTITY_MAX: i32 = 1_000_000;
/// Most calibres of one item.
pub const CALIBRES_MAX: usize = 10;
pub const SERIAL_NUMBER_MAX: usize = 100;
pub const NOTES_MAX: usize = 2000;
/// Lender and buyer: a name.
pub const PERSON_MAX: usize = 100;
pub const DISPOSAL_NOTE_MAX: usize = 1000;
/// Longest search text.
pub const SEARCH_MAX: usize = 100;

/// A new item (`POST`), or the whole item (`PUT`, with `version`). The class A fields
/// (`serial_number`, `notes`, `lender`): left out, they stay as they are (a new item has
/// none); `null` or blank removes the value; a text replaces it.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemInput {
    /// A category of scope `item`.
    pub category_id: Uuid,
    /// One of the category's subcategories.
    pub subcategory_id: Option<Uuid>,
    pub manufacturer_id: Option<Uuid>,
    pub model: String,
    pub description: Option<String>,
    pub label: Option<String>,
    /// 1 if not named.
    pub quantity: Option<i32>,
    /// The primary calibre first; only for kinds `shooting` and `accessory`.
    #[serde(default)]
    pub calibre_ids: Vec<Uuid>,
    #[serde(default)]
    pub ownership: Ownership,
    pub list_price_rappen: Option<i64>,
    pub paid_price_rappen: Option<i64>,
    #[serde(default, with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub purchase_date: Option<Date>,
    pub vendor_id: Option<Uuid>,
    /// `http` or `https` only.
    pub purchase_url: Option<String>,
    pub article_no: Option<String>,
    pub condition: Option<Condition>,
    /// Known shots before the app; 0 if not named.
    pub round_count_start: Option<i32>,
    #[serde(default)]
    pub history_unknown: bool,
    pub prep_rate_rappen: Option<i64>,
    /// Class A.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub serial_number: Change,
    /// Class A: private notes.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub notes: Change,
    /// Class A: who lent a borrowed item.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub lender: Change,
    /// Only for a new accessory: the weapon it is assigned to at once.
    pub mount: Option<NewMount>,
    /// Required for an update (the version that was read); not for a new item.
    pub version: Option<i32>,
}

/// The assignment made with a new accessory.
#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewMount {
    pub host_id: Uuid,
    /// From when; the purchase date if not named, else today.
    #[serde(default, with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub on: Option<Date>,
}

/// Disposing of an item, or changing its disposal. `buyer` and `note` (class A) as in
/// [`ItemInput`]: left out, they stay (an item not yet disposed has none).
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct DisposalInput {
    pub kind: DisposalKind,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub date: Date,
    pub price_rappen: Option<i64>,
    /// Class A.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub buyer: Change,
    /// Class A: the remark.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub note: Change,
    /// Assigned accessories that leave with the weapon: disposed of in the same way, date,
    /// buyer and remark, without a price. The others stay. Either way their assignment ends.
    #[serde(default)]
    pub accessory_ids: Vec<Uuid>,
    pub version: i32,
}

/// A full serial number to look for.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SerialSearch {
    /// Class A: compared after normalising (case, spaces and dashes do not count).
    pub serial_number: String,
}

impl std::fmt::Debug for SerialSearch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SerialSearch([redacted])")
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SerialMatches {
    /// Live items of the inventory with this serial number.
    pub item_ids: Vec<Uuid>,
}

/// The totals of a list. Only own, active items count and add to the value; borrowed and
/// disposed ones are counted apart and left out of every value.
#[derive(Debug, Serialize, ToSchema)]
pub struct ItemTotals {
    /// Own, active items shown.
    pub count: i64,
    /// Sum of their paid prices.
    pub paid_rappen: i64,
    /// Own, active items shown without a paid price.
    pub without_paid_price: i64,
    /// Borrowed, active items shown.
    pub borrowed: i64,
    /// Disposed items shown.
    pub disposed: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ItemList {
    pub items: Vec<Item>,
    pub totals: ItemTotals,
    /// Active accessories of the whole inventory (whatever the filter) that are not assigned
    /// to a weapon: the open task "Zubehör zuordnen".
    pub unassigned_accessories: i64,
}

/// The class A values of one item. A field is `null` when nothing is stored.
#[derive(Serialize, ToSchema)]
pub struct ItemSensitive {
    pub serial_number: Option<Revealed>,
    pub notes: Option<Revealed>,
    pub lender: Option<Revealed>,
    pub disposal_buyer: Option<Revealed>,
    pub disposal_note: Option<Revealed>,
}

impl std::fmt::Debug for ItemSensitive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ItemSensitive([redacted])")
    }
}

/// Collects every rejected field, so a form shows all at once. Never echoes a value. Also used
/// by the ammunition routes.
#[derive(Default)]
pub(crate) struct Check(Vec<FieldError>);

impl Check {
    pub(crate) fn reject(&mut self, field: &str, code: &str) {
        self.0.push(FieldError::new(field, code));
    }

    /// `\r\n` as `\n`, trimmed; `None` when blank.
    pub(crate) fn clean(value: &str) -> Option<String> {
        let text = value.replace("\r\n", "\n");
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }

    /// Up to `max` characters, without control or invisible characters (line breaks only
    /// where `lines`).
    pub(crate) fn fits(&mut self, field: &str, text: &str, max: usize, lines: bool) {
        if text.chars().count() > max {
            self.reject(field, "too_long");
        } else if text
            .chars()
            .any(|c| !(lines && c == '\n') && text::is_hidden(c))
        {
            self.reject(field, "invalid");
        }
    }

    pub(crate) fn text(
        &mut self,
        field: &str,
        value: Option<&str>,
        max: usize,
        lines: bool,
    ) -> Option<String> {
        let text = Self::clean(value?)?;
        self.fits(field, &text, max, lines);
        Some(text)
    }

    pub(crate) fn required(&mut self, field: &str, value: &str, max: usize) -> String {
        let text = self.text(field, Some(value), max, false);
        if text.is_none() {
            self.reject(field, "required");
        }
        text.unwrap_or_default()
    }

    /// A class A value, cleaned like any text; the value itself never reaches an error.
    fn secret(&mut self, field: &str, change: Change, max: usize, lines: bool) -> Change {
        let Change::Set(value) = change else {
            return change;
        };
        let Some(text) = Self::clean(&value).map(Zeroizing::new) else {
            return Change::Clear;
        };
        self.fits(field, &text, max, lines);
        Change::Set(text)
    }

    pub(crate) fn amount(&mut self, field: &str, value: Option<i64>) -> Option<i64> {
        if value.is_some_and(|v| !(0..=kalibri_calc::MAX_RAPPEN).contains(&v)) {
            self.reject(field, "invalid");
        }
        value
    }

    /// `http` or `https` only, so that nothing else is ever opened on a tap.
    pub(crate) fn url(&mut self, field: &str, value: Option<&str>) -> Option<String> {
        let url = self.text(field, value, URL_MAX, false)?;
        let lower = url.to_ascii_lowercase();
        let rest = lower
            .strip_prefix("https://")
            .or_else(|| lower.strip_prefix("http://"));
        if rest.is_none_or(str::is_empty) || url.contains(char::is_whitespace) {
            self.reject(field, "invalid");
        }
        Some(url)
    }

    pub(crate) fn done(self) -> Result<(), ApiError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(ApiError::Validation(self.0))
        }
    }
}

/// An [`ItemInput`] after its checks.
struct Fields {
    category_id: Uuid,
    subcategory_id: Option<Uuid>,
    manufacturer_id: Option<Uuid>,
    model: String,
    description: Option<String>,
    label: Option<String>,
    quantity: i32,
    calibre_ids: Vec<Uuid>,
    ownership: Ownership,
    list_price_rappen: Option<i64>,
    paid_price_rappen: Option<i64>,
    purchase_date: Option<Date>,
    vendor_id: Option<Uuid>,
    purchase_url: Option<String>,
    article_no: Option<String>,
    condition: Option<Condition>,
    round_count_start: i32,
    history_unknown: bool,
    prep_rate_rappen: Option<i64>,
    serial_number: Change,
    notes: Change,
    lender: Change,
}

impl Fields {
    fn new(input: ItemInput) -> Result<Self, ApiError> {
        let mut check = Check::default();
        let model = check.required("model", &input.model, MODEL_MAX);
        let description = check.text(
            "description",
            input.description.as_deref(),
            DESCRIPTION_MAX,
            true,
        );
        let label = check.text("label", input.label.as_deref(), LABEL_MAX, false);
        let quantity = input.quantity.unwrap_or(1);
        if !(1..=QUANTITY_MAX).contains(&quantity) {
            check.reject("quantity", "invalid");
        }
        let mut calibre_ids = Vec::new();
        for id in input.calibre_ids {
            if !calibre_ids.contains(&id) {
                calibre_ids.push(id);
            }
        }
        if calibre_ids.len() > CALIBRES_MAX {
            check.reject("calibre_ids", "too_long");
        }
        let round_count_start = input.round_count_start.unwrap_or(0);
        if round_count_start < 0 {
            check.reject("round_count_start", "invalid");
        }
        let serial_number = check.secret(
            "serial_number",
            input.serial_number,
            SERIAL_NUMBER_MAX,
            false,
        );
        if let Change::Set(serial) = &serial_number
            && normalise_serial(serial).is_empty()
        {
            check.reject("serial_number", "invalid");
        }
        let lender = check.secret("lender", input.lender, PERSON_MAX, false);
        if input.ownership == Ownership::Own && lender.is_set() {
            check.reject("lender", "invalid");
        }
        let fields = Self {
            category_id: input.category_id,
            subcategory_id: input.subcategory_id,
            manufacturer_id: input.manufacturer_id,
            description,
            label,
            quantity,
            calibre_ids,
            ownership: input.ownership,
            list_price_rappen: check.amount("list_price_rappen", input.list_price_rappen),
            paid_price_rappen: check.amount("paid_price_rappen", input.paid_price_rappen),
            purchase_date: input.purchase_date,
            vendor_id: input.vendor_id,
            purchase_url: check.url("purchase_url", input.purchase_url.as_deref()),
            article_no: check.text(
                "article_no",
                input.article_no.as_deref(),
                ARTICLE_NO_MAX,
                false,
            ),
            condition: input.condition,
            round_count_start,
            history_unknown: input.history_unknown,
            prep_rate_rappen: check.amount("prep_rate_rappen", input.prep_rate_rappen),
            serial_number,
            notes: check.secret("notes", input.notes, NOTES_MAX, true),
            lender,
            model,
        };
        check.done()?;
        Ok(fields)
    }

    fn writes_secrets(&self) -> bool {
        self.serial_number.is_set() || self.notes.is_set() || self.lender.is_set()
    }

    /// The list entries named are this inventory's (else `404`) and fit together (else `422`).
    async fn check_references(
        &self,
        tx: &mut PgConnection,
        scope: InventoryId,
    ) -> Result<(), ApiError> {
        let category = one(db::lists::categories(&mut *tx, scope, Some(self.category_id)).await?)?;
        let subcategory = match self.subcategory_id {
            Some(id) => Some(one(
                db::lists::subcategories(&mut *tx, scope, Some(id)).await?
            )?),
            None => None,
        };
        if let Some(id) = self.manufacturer_id {
            one(db::lists::manufacturers(&mut *tx, scope, Some(id)).await?)?;
        }
        if let Some(id) = self.vendor_id {
            one(db::lists::vendors(&mut *tx, scope, Some(id)).await?)?;
        }
        for id in &self.calibre_ids {
            one(db::lists::calibres(&mut *tx, scope, Some(*id)).await?)?;
        }
        let mut check = Check::default();
        match category.kind {
            None => check.reject("category_id", "invalid"),
            Some(kind) => {
                if !self.calibre_ids.is_empty()
                    && !matches!(kind, ItemKind::Shooting | ItemKind::Accessory)
                {
                    check.reject("calibre_ids", "invalid");
                }
            }
        }
        if subcategory.is_some_and(|subcategory| subcategory.category_id != category.id) {
            check.reject("subcategory_id", "invalid");
        }
        check.done()
    }
}

fn one<T>(rows: Vec<T>) -> Result<T, ApiError> {
    rows.into_iter().next().ok_or(ApiError::NotFound)
}

/// The open data key, or `409 data_key_unavailable`.
async fn unlocked(state: &AppState) -> Result<Arc<Unlocked>, ApiError> {
    state
        .keys
        .unlocked(&state.pool)
        .await
        .map_err(|error| match error {
            KeyError::Unavailable => ApiError::Conflict("data_key_unavailable"),
            KeyError::Database(error) => error.into(),
        })
}

/// The data key when a value is to be sealed.
async fn keys_if(state: &AppState, needed: bool) -> Result<Option<Arc<Unlocked>>, ApiError> {
    if needed {
        Ok(Some(unlocked(state).await?))
    } else {
        Ok(None)
    }
}

/// What a class A column holds after `change`.
fn sealed_value(
    column: Column,
    change: &Change,
    current: Option<Vec<u8>>,
    keys: Option<&FieldKeys>,
    row: Uuid,
    scope: InventoryId,
) -> Result<Option<Vec<u8>>, ApiError> {
    Ok(match change {
        Change::Keep => current,
        Change::Clear => None,
        Change::Set(value) => {
            let keys = keys.ok_or_else(|| ApiError::Internal("no data key to seal with".into()))?;
            Some(column.seal(keys, row, scope.get(), value))
        }
    })
}

/// The keyed hash of the serial number after `change`.
fn serial_index(
    change: &Change,
    current: Option<Vec<u8>>,
    keys: Option<&FieldKeys>,
) -> Option<Vec<u8>> {
    match change {
        Change::Keep => current,
        Change::Clear => None,
        Change::Set(value) => keys
            .and_then(|keys| keys.serial_index(value))
            .map(|hash| hash.to_vec()),
    }
}

/// An update names the version it read; another one is a `409` with the item as it is.
fn same_version(current: &Item, sent: i32) -> Result<(), ApiError> {
    if current.version == sent {
        return Ok(());
    }
    let current = serde_json::to_value(current).map_err(ApiError::internal)?;
    Err(ApiError::VersionConflict(Box::new(current)))
}

/// An item with assignments (also ended ones) keeps its kind: they are those of a weapon or
/// of an accessory (data-model 3).
async fn kind_may_change(
    tx: &mut PgConnection,
    scope: InventoryId,
    id: Uuid,
    kind: ItemKind,
    category_id: Uuid,
) -> Result<(), ApiError> {
    let category = one(db::lists::categories(&mut *tx, scope, Some(category_id)).await?)?;
    if category.kind == Some(kind) {
        return Ok(());
    }
    if db::mounts::any(&mut *tx, scope, id).await? {
        return Err(ApiError::field("category_id", "mounted"));
    }
    let shot = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM session_lines WHERE item_id = $1 AND inventory_id = $2)
           AS "shot!""#,
        id,
        scope.get(),
    )
    .fetch_one(&mut *tx)
    .await?;
    if shot {
        return Err(ApiError::field("category_id", "in_sessions"));
    }
    Ok(())
}

async fn label_free(
    tx: &mut PgConnection,
    scope: InventoryId,
    label: Option<&str>,
    except: Option<Uuid>,
) -> Result<(), ApiError> {
    let Some(label) = label else {
        return Ok(());
    };
    let used = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM items WHERE inventory_id = $1 AND lower(label) = lower($2)
           AND id IS DISTINCT FROM $3) AS "used!""#,
        scope.get(),
        label,
        except,
    )
    .fetch_one(tx)
    .await?;
    if used {
        Err(ApiError::field("label", "taken"))
    } else {
        Ok(())
    }
}

/// The calibres of an item, the first one primary.
async fn write_calibres(
    tx: &mut PgConnection,
    scope: InventoryId,
    id: Uuid,
    calibres: &[Uuid],
) -> Result<(), ApiError> {
    sqlx::query!(
        "DELETE FROM item_calibres WHERE item_id = $1 AND inventory_id = $2",
        id,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    for (index, calibre) in calibres.iter().enumerate() {
        sqlx::query!(
            "INSERT INTO item_calibres (inventory_id, item_id, calibre_id, is_primary)
             VALUES ($1, $2, $3, $4)",
            scope.get(),
            id,
            calibre,
            index == 0,
        )
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

async fn reload(tx: &mut PgConnection, scope: InventoryId, id: Uuid) -> Result<Item, ApiError> {
    db::items::one(tx, scope, id)
        .await?
        .ok_or(ApiError::NotFound)
}

fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

pub(crate) fn totals(items: &[Item]) -> Result<ItemTotals, ApiError> {
    let own_active: Vec<&Item> = items
        .iter()
        .filter(|item| item.ownership == Ownership::Own && item.status == ItemStatus::Active)
        .collect();
    let prices: Vec<i64> = own_active
        .iter()
        .filter_map(|item| item.paid_price_rappen)
        .collect();
    Ok(ItemTotals {
        count: count(own_active.len()),
        paid_rappen: kalibri_calc::total(&prices).map_err(ApiError::internal)?,
        without_paid_price: count(own_active.len() - prices.len()),
        borrowed: count(
            items
                .iter()
                .filter(|item| {
                    item.ownership == Ownership::Borrowed && item.status == ItemStatus::Active
                })
                .count(),
        ),
        disposed: count(
            items
                .iter()
                .filter(|item| item.status == ItemStatus::Disposed)
                .count(),
        ),
    })
}

/// `GET /items`: the items of the inventory with the totals of those shown.
#[utoipa::path(
    get,
    path = "/items",
    operation_id = "list_items",
    tag = "items",
    params(ItemFilter),
    responses(
        (status = 200, description = "The items, by manufacturer and model; no class A value", body = ItemList),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`query`: `invalid`; `q`: `too_long`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn list(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiQuery(filter): ApiQuery<ItemFilter>,
) -> Result<Json<ItemList>, ApiError> {
    if filter
        .q
        .as_deref()
        .is_some_and(|q| q.chars().count() > SEARCH_MAX)
    {
        return Err(ApiError::field("q", "too_long"));
    }
    let selection = Selection {
        filter: Some(&filter),
        ..Selection::default()
    };
    let items = db::items::select(&state.pool, inventory.id(), &selection).await?;
    let totals = totals(&items)?;
    let unassigned_accessories = db::mounts::unassigned_count(&state.pool, inventory.id()).await?;
    Ok(Json(ItemList {
        items,
        totals,
        unassigned_accessories,
    }))
}

/// `POST /items`.
#[utoipa::path(
    post,
    path = "/items",
    operation_id = "create_item",
    tag = "items",
    request_body = ItemInput,
    responses(
        (status = 201, description = "The new item", body = Item),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: a category, subcategory, manufacturer, vendor, calibre or weapon that is not one of this inventory", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`data_key_unavailable`: a sensitive field is given while the data key is closed", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`model`: `required`; any text: `too_long`, `invalid`; `label`: `taken`; `category_id` (not of items), `subcategory_id` (of another category), `calibre_ids` (not for this kind), `lender` (only borrowed), `mount` (only for an accessory, on an active weapon), `serial_number`, amounts, `quantity`, `round_count_start`, `version`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn create(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiJson(input): ApiJson<ItemInput>,
) -> Result<(StatusCode, Json<Item>), ApiError> {
    if input.version.is_some() {
        return Err(ApiError::field("version", "invalid"));
    }
    let new_mount = input.mount;
    let fields = Fields::new(input)?;
    let keys = keys_if(&state, fields.writes_secrets()).await?;
    let keys = keys.as_deref().map(|unlocked| &unlocked.fields);
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    fields.check_references(&mut tx, scope).await?;
    label_free(&mut tx, scope, fields.label.as_deref(), None).await?;
    // The row ID exists before the values that are bound to it are sealed.
    let id = Uuid::now_v7();
    let seal =
        |column: Column, change: &Change| sealed_value(column, change, None, keys, id, scope);
    let serial = seal(sensitive::SERIAL_NUMBER, &fields.serial_number)?;
    let notes = seal(sensitive::NOTES, &fields.notes)?;
    let lender = seal(sensitive::LENDER, &fields.lender)?;
    sqlx::query!(
        "INSERT INTO items (id, inventory_id, category_id, subcategory_id, manufacturer_id, model,
                            description, label, quantity, serial_number_enc, serial_bidx,
                            ownership, lender_enc, list_price_rappen, paid_price_rappen,
                            purchase_date, vendor_id, purchase_url, article_no, condition,
                            notes_enc, round_count_start, history_unknown, prep_rate_rappen)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18,
                 $19, $20, $21, $22, $23, $24)",
        id,
        scope.get(),
        fields.category_id,
        fields.subcategory_id,
        fields.manufacturer_id,
        fields.model,
        fields.description,
        fields.label,
        fields.quantity,
        serial,
        serial_index(&fields.serial_number, None, keys),
        fields.ownership as Ownership,
        lender,
        fields.list_price_rappen,
        fields.paid_price_rappen,
        fields.purchase_date,
        fields.vendor_id,
        fields.purchase_url,
        fields.article_no,
        fields.condition as Option<Condition>,
        notes,
        fields.round_count_start,
        fields.history_unknown,
        fields.prep_rate_rappen,
    )
    .execute(&mut *tx)
    .await?;
    write_calibres(&mut tx, scope, id, &fields.calibre_ids).await?;
    if let Some(mount) = new_mount {
        if reload(&mut tx, scope, id).await?.kind != ItemKind::Accessory {
            return Err(ApiError::field("mount", "invalid"));
        }
        mounts::weapon(&mut tx, scope, mount.host_id, "mount").await?;
        let on = mount
            .on
            .or(fields.purchase_date)
            .unwrap_or_else(mounts::today);
        db::mounts::insert(&mut *tx, scope, id, mount.host_id, on, None).await?;
    }
    let item = reload(&mut tx, scope, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(item)))
}

/// `GET /items/{id}`: one item, also a disposed one; not one in the trash.
#[utoipa::path(
    get,
    path = "/items/{id}",
    operation_id = "get_item",
    tag = "items",
    params(("id" = Uuid, Path, description = "Item ID")),
    responses(
        (status = 200, description = "The item; no class A value", body = Item),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn get(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Item>, ApiError> {
    let item = db::items::one(&state.pool, inventory.id(), id)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok(Json(item))
}

/// Shots in one month.
#[derive(Debug, Serialize, ToSchema)]
pub struct UsageMonth {
    /// 1 to 12.
    pub month: u8,
    pub shots: i64,
    /// One of the lines is marked "approximately".
    pub approximate: bool,
}

/// Shots in one year, with its months (newest first; only months with a session).
#[derive(Debug, Serialize, ToSchema)]
pub struct UsageYear {
    pub year: i32,
    pub shots: i64,
    pub approximate: bool,
    pub months: Vec<UsageMonth>,
}

/// One assignment of an accessory to a weapon (M4.2).
#[derive(Debug, Serialize, ToSchema)]
pub struct UsagePeriod {
    /// The other item: on a weapon's page the accessory, on an accessory's page the weapon.
    pub item_id: Uuid,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub mounted_on: Date,
    /// `null`: assigned now.
    #[serde(with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub removed_on: Option<Date>,
    pub note: Option<String>,
    /// Shots that count for the accessory in this time. The first and the last day count; the
    /// day it moved counts for the newer assignment only.
    pub shots: i64,
    pub approximate: bool,
}

/// One session that names the item: the shots of its lines together. For an accessory: of the
/// weapon it was on that day.
#[derive(Debug, Serialize, ToSchema)]
pub struct UsageSession {
    pub session_id: Uuid,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub date: Date,
    pub place_id: Option<Uuid>,
    pub facility_id: Option<Uuid>,
    pub shots: i64,
    pub approximate: bool,
}

/// How much an item was used, and when. Sessions in the trash do not count. An accessory counts
/// the shots of the weapons it was on, with no starting value.
#[derive(Debug, Serialize, ToSchema)]
pub struct ItemUsage {
    /// Known shots before the app.
    pub round_count_start: i32,
    /// "Vorgeschichte unbekannt": the count is only what was recorded.
    pub history_unknown: bool,
    /// Shots of the sessions.
    pub shots_recorded: i64,
    /// `round_count_start` and `shots_recorded`.
    pub round_count: i64,
    /// A line of the sessions is marked "approximately".
    pub approximate: bool,
    /// Date of the newest session.
    #[serde(with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub last_used: Option<Date>,
    /// Newest first.
    pub years: Vec<UsageYear>,
    /// Newest first.
    pub sessions: Vec<UsageSession>,
    /// A weapon: which accessories were on it; an accessory: on which weapons it was. Newest
    /// first; empty for other items.
    pub periods: Vec<UsagePeriod>,
}

impl ItemUsage {
    /// `used` newest first, as [`db::usage::of_item`] answers it.
    fn new(item: &Item, used: Vec<db::usage::Used>, periods: Vec<db::mounts::Period>) -> Self {
        // An accessory's count begins with its first assignment: no starting value.
        let accessory = item.kind == ItemKind::Accessory;
        let (round_count_start, history_unknown) = if accessory {
            (0, false)
        } else {
            (item.round_count_start, item.history_unknown)
        };
        let mut years: Vec<UsageYear> = Vec::new();
        for session in &used {
            let (year, month) = (session.date.year(), u8::from(session.date.month()));
            if years.last().is_none_or(|y| y.year != year) {
                years.push(UsageYear {
                    year,
                    shots: 0,
                    approximate: false,
                    months: Vec::new(),
                });
            }
            let Some(of_year) = years.last_mut() else {
                continue;
            };
            of_year.shots += session.shots;
            of_year.approximate |= session.approximate;
            if of_year.months.last().is_none_or(|m| m.month != month) {
                of_year.months.push(UsageMonth {
                    month,
                    shots: 0,
                    approximate: false,
                });
            }
            if let Some(of_month) = of_year.months.last_mut() {
                of_month.shots += session.shots;
                of_month.approximate |= session.approximate;
            }
        }
        let shots_recorded = used.iter().map(|s| s.shots).sum();
        Self {
            round_count_start,
            history_unknown,
            shots_recorded,
            round_count: i64::from(round_count_start) + shots_recorded,
            periods: periods
                .into_iter()
                .map(|p| UsagePeriod {
                    item_id: if accessory {
                        p.host_item_id
                    } else {
                        p.accessory_item_id
                    },
                    mounted_on: p.mounted_on,
                    removed_on: p.removed_on,
                    note: p.note,
                    shots: p.shots,
                    approximate: p.approximate,
                })
                .collect(),
            approximate: used.iter().any(|s| s.approximate),
            last_used: used.first().map(|s| s.date),
            years,
            sessions: used
                .into_iter()
                .map(|s| UsageSession {
                    session_id: s.session_id,
                    date: s.date,
                    place_id: s.place_id,
                    facility_id: s.facility_id,
                    shots: s.shots,
                    approximate: s.approximate,
                })
                .collect(),
        }
    }
}

/// `GET /items/{id}/usage`: the round count with its sessions, years and months, and the
/// assignments of accessories.
#[utoipa::path(
    get,
    path = "/items/{id}/usage",
    operation_id = "item_usage",
    tag = "items",
    params(("id" = Uuid, Path, description = "Item ID")),
    responses(
        (status = 200, description = "How much the item was used, and when", body = ItemUsage),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no such item in this inventory", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn usage(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<ItemUsage>, ApiError> {
    let item = db::items::one(&state.pool, inventory.id(), id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let used = db::usage::of_item(&state.pool, inventory.id(), id).await?;
    let periods = db::mounts::periods(&state.pool, inventory.id(), id).await?;
    Ok(Json(ItemUsage::new(&item, used, periods)))
}

/// `PUT /items/{id}`: the whole item with the `version` that was read. Class A fields that
/// are left out stay. Changing to `own` removes the lender.
#[utoipa::path(
    put,
    path = "/items/{id}",
    operation_id = "update_item",
    tag = "items",
    params(("id" = Uuid, Path, description = "Item ID")),
    request_body = ItemInput,
    responses(
        (status = 200, description = "The item", body = Item),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: the item, or a list entry named, is not one of this inventory", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`version_conflict`, with the item as it is; `data_key_unavailable`: a sensitive field is given while the data key is closed", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "As for a new item; `version`: `required`; `ownership`: `invalid` (an item returned to its lender stays borrowed); `category_id`: `mounted` (another kind while it has or had assignments), `in_sessions` (another kind while sessions name it); `mount`: `invalid` (only for a new item)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn update(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<ItemInput>,
) -> Result<Json<Item>, ApiError> {
    let Some(version) = input.version else {
        return Err(ApiError::field("version", "required"));
    };
    if input.mount.is_some() {
        return Err(ApiError::field("mount", "invalid"));
    }
    let mut fields = Fields::new(input)?;
    if fields.ownership == Ownership::Own {
        fields.lender = Change::Clear;
    }
    let keys = keys_if(&state, fields.writes_secrets()).await?;
    let keys = keys.as_deref().map(|unlocked| &unlocked.fields);
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let current = reload(&mut tx, scope, id).await?;
    let sealed = db::items::sealed(&mut *tx, scope, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    same_version(&current, version)?;
    fields.check_references(&mut tx, scope).await?;
    if fields.category_id != current.category_id {
        kind_may_change(&mut tx, scope, id, current.kind, fields.category_id).await?;
    }
    if fields.ownership == Ownership::Own
        && current
            .disposal
            .as_ref()
            .is_some_and(|d| d.kind == DisposalKind::Returned)
    {
        return Err(ApiError::field("ownership", "invalid"));
    }
    label_free(&mut tx, scope, fields.label.as_deref(), Some(id)).await?;
    let Sealed {
        serial_number,
        serial_bidx,
        notes,
        lender,
        ..
    } = sealed;
    let serial_bidx = serial_index(&fields.serial_number, serial_bidx, keys);
    let seal = |column: Column, change: &Change, current: Option<Vec<u8>>| {
        sealed_value(column, change, current, keys, id, scope)
    };
    let serial = seal(
        sensitive::SERIAL_NUMBER,
        &fields.serial_number,
        serial_number,
    )?;
    let notes = seal(sensitive::NOTES, &fields.notes, notes)?;
    let lender = seal(sensitive::LENDER, &fields.lender, lender)?;
    sqlx::query!(
        "UPDATE items SET category_id = $3, subcategory_id = $4, manufacturer_id = $5, model = $6,
                description = $7, label = $8, quantity = $9, serial_number_enc = $10,
                serial_bidx = $11, ownership = $12, lender_enc = $13, list_price_rappen = $14,
                paid_price_rappen = $15, purchase_date = $16, vendor_id = $17, purchase_url = $18,
                article_no = $19, condition = $20, notes_enc = $21, round_count_start = $22,
                history_unknown = $23, prep_rate_rappen = $24, to_complete = false,
                version = version + 1, updated_at = now()
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
        fields.category_id,
        fields.subcategory_id,
        fields.manufacturer_id,
        fields.model,
        fields.description,
        fields.label,
        fields.quantity,
        serial,
        serial_bidx,
        fields.ownership as Ownership,
        lender,
        fields.list_price_rappen,
        fields.paid_price_rappen,
        fields.purchase_date,
        fields.vendor_id,
        fields.purchase_url,
        fields.article_no,
        fields.condition as Option<Condition>,
        notes,
        fields.round_count_start,
        fields.history_unknown,
        fields.prep_rate_rappen,
    )
    .execute(&mut *tx)
    .await?;
    write_calibres(&mut tx, scope, id, &fields.calibre_ids).await?;
    let item = reload(&mut tx, scope, id).await?;
    tx.commit().await?;
    Ok(Json(item))
}

/// `DELETE /items/{id}`: to the trash (for mistakes; leaving the inventory is a disposal).
/// It is restorable for 30 days, then deleted for good.
#[utoipa::path(
    delete,
    path = "/items/{id}",
    operation_id = "trash_item",
    tag = "items",
    params(("id" = Uuid, Path, description = "Item ID")),
    responses(
        (status = 204, description = "In the trash"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found` (also when it is in the trash already)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn trash(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let done = sqlx::query!(
        "UPDATE items SET deleted_at = now(), version = version + 1, updated_at = now()
         WHERE id = $1 AND inventory_id = $2 AND deleted_at IS NULL",
        id,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    db::items::purge_trash(&mut *tx, scope).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /items/trash`: the items in the trash, the last deleted first.
#[utoipa::path(
    get,
    path = "/items/trash",
    operation_id = "list_item_trash",
    tag = "items",
    responses(
        (status = 200, description = "Items deleted in the last 30 days; no class A value", body = Vec<Item>),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn trash_list(
    State(state): State<AppState>,
    inventory: CurrentInventory,
) -> Result<Json<Vec<Item>>, ApiError> {
    let selection = Selection {
        trash: true,
        ..Selection::default()
    };
    Ok(Json(
        db::items::select(&state.pool, inventory.id(), &selection).await?,
    ))
}

/// `POST /items/{id}/restore`: back from the trash.
#[utoipa::path(
    post,
    path = "/items/{id}/restore",
    operation_id = "restore_item",
    tag = "items",
    params(("id" = Uuid, Path, description = "Item ID")),
    responses(
        (status = 200, description = "The item, back in the inventory", body = Item),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: not in the trash (or longer than 30 days)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn restore(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Item>, ApiError> {
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let done = sqlx::query!(
        "UPDATE items SET deleted_at = NULL, version = version + 1, updated_at = now()
         WHERE id = $1 AND inventory_id = $2 AND deleted_at > now() - interval '30 days'",
        id,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    let item = reload(&mut tx, scope, id).await?;
    tx.commit().await?;
    Ok(Json(item))
}

/// `GET /items/{id}/sensitive`: the class A values of one item, for the page that shows
/// them masked until tapped. At most 30 a minute per user (a refusal is audited, once a
/// minute); `no-store` like every API answer; never cached by the service worker.
#[utoipa::path(
    get,
    path = "/items/{id}/sensitive",
    operation_id = "get_item_sensitive",
    tag = "items",
    params(("id" = Uuid, Path, description = "Item ID")),
    responses(
        (status = 200, description = "The values; `unreadable` while the data key is closed", body = ItemSensitive),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 429, description = "`too_many_requests`: more than 30 a minute", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn sensitive(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<ItemSensitive>, ApiError> {
    let user = inventory.user.id();
    let limiters = &state.auth.limiters;
    if let Err(refused) = limiters.check_sensitive(user) {
        let action = Action::SensitiveRateLimited;
        if limiters.audit_allowed(action.as_str(), user.as_bytes()) {
            let mut conn = state.pool.acquire().await?;
            db::audit::record(
                &mut conn,
                Some(user),
                action,
                None,
                Some(client.0),
                json!({}),
            )
            .await?;
        }
        return Err(refused);
    }
    let scope = inventory.id();
    let sealed = db::items::sealed(&state.pool, scope, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let unlocked = match state.keys.unlocked(&state.pool).await {
        Ok(unlocked) => Some(unlocked),
        Err(KeyError::Unavailable) => None,
        Err(KeyError::Database(error)) => return Err(error.into()),
    };
    let keys = unlocked.as_deref().map(|unlocked| &unlocked.fields);
    let reveal = |column: Column, stored: Option<Vec<u8>>| {
        stored.map(|stored| column.reveal(keys, id, scope.get(), &stored))
    };
    Ok(Json(ItemSensitive {
        serial_number: reveal(sensitive::SERIAL_NUMBER, sealed.serial_number),
        notes: reveal(sensitive::NOTES, sealed.notes),
        lender: reveal(sensitive::LENDER, sealed.lender),
        disposal_buyer: reveal(sensitive::DISPOSAL_BUYER, sealed.disposal_buyer),
        disposal_note: reveal(sensitive::DISPOSAL_NOTE, sealed.disposal_note),
    }))
}

/// `POST /items/serial-search`: the items with this full serial number, compared through its
/// keyed hash (a body, so the number is in no address or log). For the hint while a serial
/// number is typed, and for finding an item by its number.
#[utoipa::path(
    post,
    path = "/items/serial-search",
    operation_id = "search_item_serial",
    tag = "items",
    request_body = SerialSearch,
    responses(
        (status = 200, description = "The matching items (none: an empty list)", body = SerialMatches),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`data_key_unavailable`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`serial_number`: `required`, `too_long`, `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn serial_search(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiJson(body): ApiJson<SerialSearch>,
) -> Result<Json<SerialMatches>, ApiError> {
    let typed = Zeroizing::new(body.serial_number);
    let mut check = Check::default();
    let serial = check.secret(
        "serial_number",
        Change::Set(typed),
        SERIAL_NUMBER_MAX,
        false,
    );
    let Change::Set(serial) = serial else {
        return Err(ApiError::field("serial_number", "required"));
    };
    check.done()?;
    let unlocked = unlocked(&state).await?;
    let Some(index) = unlocked.fields.serial_index(&serial) else {
        return Err(ApiError::field("serial_number", "invalid"));
    };
    let item_ids = db::items::with_serial_index(&state.pool, inventory.id(), &index).await?;
    Ok(Json(SerialMatches { item_ids }))
}

/// The accessories that leave with the weapon: each one assigned to it now, else `409
/// mount_changed`; only a borrowed one is `returned`.
async fn going_along(
    tx: &mut PgConnection,
    scope: InventoryId,
    weapon: Uuid,
    kind: DisposalKind,
    ids: &[Uuid],
) -> Result<Vec<Uuid>, ApiError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let selection = Selection {
        host: Some(weapon),
        ..Selection::default()
    };
    let assigned = db::items::select(tx, scope, &selection).await?;
    let mut going: Vec<Uuid> = Vec::new();
    for id in ids {
        let accessory = assigned
            .iter()
            .find(|a| a.id == *id)
            .ok_or(ApiError::Conflict("mount_changed"))?;
        if kind == DisposalKind::Returned && accessory.ownership != Ownership::Borrowed {
            return Err(ApiError::field("accessory_ids", "invalid"));
        }
        if !going.contains(id) {
            going.push(*id);
        }
    }
    Ok(going)
}

/// What the accessories leaving with a weapon share with its disposal.
struct Along {
    kind: DisposalKind,
    date: Date,
    buyer: Change,
    note: Change,
}

/// Disposes of each accessory going along: the same kind, date, buyer and remark (sealed for
/// its own row), no price.
async fn dispose_along(
    tx: &mut PgConnection,
    inventory: &CurrentInventory,
    client: ClientIp,
    keys: Option<&FieldKeys>,
    along: &Along,
    accessories: Vec<Uuid>,
) -> Result<(), ApiError> {
    let scope = inventory.id();
    for accessory in accessories {
        let seal = |column: Column, change: &Change| {
            sealed_value(column, change, None, keys, accessory, scope)
        };
        let buyer = seal(sensitive::DISPOSAL_BUYER, &along.buyer)?;
        let note = seal(sensitive::DISPOSAL_NOTE, &along.note)?;
        sqlx::query!(
            "UPDATE items SET status = 'disposed', disposal_kind = $3, disposal_date = $4,
                    disposal_buyer_enc = $5, disposal_note_enc = $6, version = version + 1,
                    updated_at = now()
             WHERE id = $1 AND inventory_id = $2",
            accessory,
            scope.get(),
            along.kind as DisposalKind,
            along.date,
            buyer,
            note,
        )
        .execute(&mut *tx)
        .await?;
        db::audit::record(
            tx,
            Some(inventory.user.id()),
            Action::ItemDisposed,
            Some(("item", accessory)),
            Some(client.0),
            json!({ "kind": along.kind, "changed": false }),
        )
        .await?;
    }
    Ok(())
}

/// `PUT /items/{id}/disposal`: disposes of the item (sold, given, returned, …), or changes
/// its disposal. It leaves every picker and keeps its page. Its assignments end on the
/// disposal date (on their start, if that is later); accessories named go with it. Audited without buyer or remark.
#[utoipa::path(
    put,
    path = "/items/{id}/disposal",
    operation_id = "dispose_item",
    tag = "items",
    params(("id" = Uuid, Path, description = "Item ID")),
    request_body = DisposalInput,
    responses(
        (status = 200, description = "The disposed item", body = Item),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`version_conflict`, with the item as it is; `data_key_unavailable`: buyer or remark given while the data key is closed; `mount_changed`: one of `accessory_ids` is not assigned to this item", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`kind`: `invalid` (`returned` only for a borrowed item); `accessory_ids` (`returned` only for borrowed ones), `price_rappen`: `invalid`; `buyer`, `note`: `too_long`, `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn dispose(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<DisposalInput>,
) -> Result<Json<Item>, ApiError> {
    let mut check = Check::default();
    let price = check.amount("price_rappen", input.price_rappen);
    let buyer = check.secret("buyer", input.buyer, PERSON_MAX, false);
    let note = check.secret("note", input.note, DISPOSAL_NOTE_MAX, true);
    check.done()?;
    let keys = keys_if(&state, buyer.is_set() || note.is_set()).await?;
    let keys = keys.as_deref().map(|unlocked| &unlocked.fields);
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let current = reload(&mut tx, scope, id).await?;
    let sealed = db::items::sealed(&mut *tx, scope, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    same_version(&current, input.version)?;
    if input.kind == DisposalKind::Returned && current.ownership != Ownership::Borrowed {
        return Err(ApiError::field("kind", "invalid"));
    }
    let changed = current.status == ItemStatus::Disposed;
    let going = going_along(&mut tx, scope, id, input.kind, &input.accessory_ids).await?;
    // Kept values belong to the earlier disposal only.
    let (buyer_now, note_now) = if changed {
        (sealed.disposal_buyer, sealed.disposal_note)
    } else {
        (None, None)
    };
    let buyer_sealed = sealed_value(
        sensitive::DISPOSAL_BUYER,
        &buyer,
        buyer_now,
        keys,
        id,
        scope,
    )?;
    let note_sealed = sealed_value(sensitive::DISPOSAL_NOTE, &note, note_now, keys, id, scope)?;
    sqlx::query!(
        "UPDATE items SET status = 'disposed', disposal_kind = $3, disposal_date = $4,
                disposal_price_rappen = $5, disposal_buyer_enc = $6, disposal_note_enc = $7,
                version = version + 1, updated_at = now()
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
        input.kind as DisposalKind,
        input.date,
        price,
        buyer_sealed,
        note_sealed,
    )
    .execute(&mut *tx)
    .await?;
    db::audit::record(
        &mut tx,
        Some(inventory.user.id()),
        Action::ItemDisposed,
        Some(("item", id)),
        Some(client.0),
        json!({ "kind": input.kind, "changed": changed }),
    )
    .await?;
    let along = Along {
        kind: input.kind,
        date: input.date,
        buyer,
        note,
    };
    dispose_along(&mut tx, &inventory, client, keys, &along, going).await?;
    db::mounts::close_for_disposal(&mut tx, scope, id, input.date, changed).await?;
    let item = reload(&mut tx, scope, id).await?;
    tx.commit().await?;
    Ok(Json(item))
}

/// `DELETE /items/{id}/disposal`: undoes the disposal ("Rückgängig"); the item is active
/// again and its disposal record, buyer and remark are gone. An active item stays as it is.
/// An assignment its disposal ended is open again, unless the accessory was assigned since or
/// the other item is still disposed.
#[utoipa::path(
    delete,
    path = "/items/{id}/disposal",
    operation_id = "undo_item_disposal",
    tag = "items",
    params(("id" = Uuid, Path, description = "Item ID")),
    responses(
        (status = 200, description = "The active item", body = Item),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn undo_disposal(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Item>, ApiError> {
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let current = reload(&mut tx, scope, id).await?;
    if current.status == ItemStatus::Active {
        return Ok(Json(current));
    }
    sqlx::query!(
        "UPDATE items SET status = 'active', disposal_kind = NULL, disposal_date = NULL,
                disposal_price_rappen = NULL, disposal_buyer_enc = NULL, disposal_note_enc = NULL,
                version = version + 1, updated_at = now()
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    db::mounts::reopen_after_undo(&mut tx, scope, id).await?;
    db::audit::record(
        &mut tx,
        Some(inventory.user.id()),
        Action::ItemDisposalUndone,
        Some(("item", id)),
        Some(client.0),
        json!({}),
    )
    .await?;
    let item = reload(&mut tx, scope, id).await?;
    tx.commit().await?;
    Ok(Json(item))
}
