//! `/import` (M1.11, `concept/flows.md` 6, R-39): a spreadsheet into the inventory, in steps:
//! upload, preview (as often as the choices change), commit as one batch, undo of a batch.
//!
//! - Every route takes [`CurrentInventory`]: uploads and batches of another inventory, or of
//!   another session for an upload, answer `404` like unknown ones. Upload, preview, commit and
//!   undo take [`StepUp`] (the import writes a lot at once and the upload holds serial numbers);
//!   discarding an upload and the list of batches do not.
//! - The file comes as base64 in a JSON body (like every body of the API, `csrf.rs`), at most
//!   [`UPLOAD_BODY_LIMIT`]; the file itself at most [`crate::import::LIMITS`]`.file_bytes`.
//!   It is read in memory, one file at a time on the server, and kept as text cells in the
//!   server's memory for the session ([`crate::import::store`]), never on disk or in the
//!   database. A refused file answers `422` with field `file` and the limit's code.
//! - The preview writes nothing. The commit makes the plan again in its transaction, under the
//!   inventory's lock, and writes all of it or nothing; then the upload is wiped.
//! - Audit (never a value, never the file name): `import_uploaded`, `data_imported`,
//!   `import_undone`.
//! - The data key must be open (rows are fingerprinted with it, serial numbers sealed):
//!   `409 data_key_unavailable` otherwise.

use std::{sync::Arc, time::Instant};

use axum::{Json, extract::State, http::StatusCode};
use base64::Engine;
use kalibri_crypto::{FieldKeys, Zeroizing};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{CurrentInventory, InventoryId, StepUp},
    api::extract::{ApiJson, ApiPath},
    client_ip::ClientIp,
    db::{
        self,
        audit::Action,
        import::{Batch, EntryIds, WrittenIds},
    },
    error::{ApiError, ProblemDoc},
    import::{
        Field, FileType, LIMITS, SheetKind, ammo, detect, items,
        plan::{self, PlanRequest, Preview, RowData},
        read, sessions,
        store::{self, Upload},
    },
    keys::{KeyError, Unlocked},
    text,
    web::AppState,
};

/// The body of an upload: a file of [`LIMITS`] in base64 (a third more) and a little JSON.
pub const UPLOAD_BODY_LIMIT: usize = 14 * 1024 * 1024;

/// Longest file name kept (it is shown in the list of batches).
pub const FILE_NAME_MAX: usize = 255;

/// A file to import.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UploadRequest {
    /// The file's name, for the list of batches; a path before it is dropped.
    pub file_name: String,
    /// The file (`.xlsx` or `.csv`) in base64. Its type is recognised by its content.
    #[schema(format = Byte)]
    pub content: String,
}

impl std::fmt::Debug for UploadRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UploadRequest([redacted])")
    }
}

/// A column of the header row.
#[derive(Debug, Serialize, ToSchema)]
pub struct HeaderInfo {
    /// From 0 (A is 0).
    pub column: u32,
    pub header: String,
    /// The field proposed for it (for the proposed kind).
    pub field: Option<Field>,
}

/// A sheet of the upload, with the proposals of the wizard.
#[derive(Debug, Serialize, ToSchema)]
pub struct SheetInfo {
    /// From 0, the order of the file.
    pub sheet: u32,
    pub name: String,
    /// Rows up to the last one with a value.
    pub rows: u32,
    /// Columns up to the last one with a value.
    pub columns: u32,
    /// The proposed header row, from 1; `null` for an empty sheet.
    pub header_row: Option<u32>,
    /// The proposed kind; `null`: skip it (unknown, or a sheet of a later step).
    pub kind: Option<SheetKind>,
    pub headers: Vec<HeaderInfo>,
}

/// An upload kept for the session.
#[derive(Debug, Serialize, ToSchema)]
pub struct UploadInfo {
    pub id: Uuid,
    pub file_name: String,
    pub file_type: FileType,
    /// Seconds the upload stays after its last use.
    pub idle_seconds: u64,
    pub sheets: Vec<SheetInfo>,
}

fn number(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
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

/// The name without a path, trimmed, checked.
fn file_name(name: &str) -> Result<String, ApiError> {
    let name = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    if name.is_empty() {
        Err(ApiError::field("file_name", "required"))
    } else if name.chars().count() > FILE_NAME_MAX {
        Err(ApiError::field("file_name", "too_long"))
    } else if text::has_hidden(name) {
        Err(ApiError::field("file_name", "invalid"))
    } else {
        Ok(name.to_owned())
    }
}

fn info(upload: &Upload) -> UploadInfo {
    let sheets = upload
        .workbook
        .sheets
        .iter()
        .enumerate()
        .map(|(index, sheet)| {
            let guess = detect::guess(sheet);
            let headers = guess.header_row.map_or_else(Vec::new, |row| {
                sheet.rows[row]
                    .iter()
                    .enumerate()
                    .map(|(column, header)| HeaderInfo {
                        column: number(column),
                        header: header.clone(),
                        field: guess.columns.get(column).copied().flatten(),
                    })
                    .collect()
            });
            SheetInfo {
                sheet: number(index),
                name: sheet.name.clone(),
                rows: number(sheet.rows.len()),
                columns: number(sheet.width()),
                header_row: guess.header_row.map(|row| number(row + 1)),
                kind: guess.kind,
                headers,
            }
        })
        .collect();
    UploadInfo {
        id: upload.id,
        file_name: upload.file_name.clone(),
        file_type: upload.workbook.file_type,
        idle_seconds: store::IDLE.as_secs(),
        sheets,
    }
}

/// `POST /import/uploads`: reads a file and keeps it for this session (replacing the session's
/// earlier upload), with the proposals for each sheet.
#[utoipa::path(
    post,
    path = "/import/uploads",
    operation_id = "upload_import",
    tag = "import",
    request_body = UploadRequest,
    responses(
        (status = 201, description = "The upload with its sheets and the proposals", body = UploadInfo),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`data_key_unavailable`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 413, description = "`payload_too_large`: the body is above 14 MiB", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`file_name`: `required`, `too_long`, `invalid`; `content`: `invalid` (not base64); `file`: `empty`, `too_large` (above 10 MiB), `unsupported_type` (not XLSX or CSV text, also `.xls`), `unreadable`, `unpacked_too_large` (above 64 MiB unpacked), `too_many_sheets` (20), `too_many_rows` (20 000 in all sheets), `too_many_columns` (100), `too_many_cells` (200 000), `cell_too_long` (5000 characters), `too_much_text` (8 MiB)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 503, description = "`busy`: another file is being read, or the server keeps as many uploads as it takes; try again later", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn upload(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    _fresh: StepUp,
    client: ClientIp,
    ApiJson(request): ApiJson<UploadRequest>,
) -> Result<(StatusCode, Json<UploadInfo>), ApiError> {
    let name = file_name(&request.file_name)?;
    let content = Zeroizing::new(request.content);
    let bytes = Zeroizing::new(
        base64::engine::general_purpose::STANDARD
            .decode(content.trim())
            .map_err(|_| ApiError::field("content", "invalid"))?,
    );
    drop(content);
    if bytes.len() > LIMITS.file_bytes {
        return Err(ApiError::field("file", "too_large"));
    }
    // The key is needed for every later step; better to know now.
    unlocked(&state).await?;
    let permit = state.imports.reading().ok_or(ApiError::Busy {
        retry_after_secs: 5,
    })?;
    let workbook = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        read::read(&bytes, &LIMITS)
    })
    .await
    .map_err(ApiError::internal)?
    .map_err(|error| ApiError::field("file", error.code()))?;
    let scope = inventory.id();
    // The lists the preview compares with must be there (their first use).
    db::lists::ensure_seeded(&state.pool, scope).await?;
    let file_type = workbook.file_type;
    let sheets = workbook.sheets.len();
    let upload = state
        .imports
        .insert(
            scope,
            inventory.user.session_id(),
            name,
            workbook,
            Instant::now(),
        )
        .map_err(|_| ApiError::Busy {
            retry_after_secs: 60,
        })?;
    let mut conn = state.pool.acquire().await?;
    db::audit::record(
        &mut conn,
        Some(inventory.user.id()),
        Action::ImportUploaded,
        Some(("inventory", scope.get())),
        Some(client.0),
        json!({ "file_type": file_type.as_str(), "sheets": sheets }),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(info(&upload))))
}

/// `DELETE /import/uploads/{id}`: wipes the upload now (else it goes 30 minutes after its last
/// use, at the commit or at sign-out).
#[utoipa::path(
    delete,
    path = "/import/uploads/{id}",
    operation_id = "discard_import_upload",
    tag = "import",
    params(("id" = Uuid, Path, description = "Upload ID")),
    responses(
        (status = 204, description = "Gone"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no such upload of this session (also after it went)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn discard(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    if state
        .imports
        .remove(id, inventory.id(), inventory.user.session_id())
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::NotFound)
    }
}

fn upload_of(
    state: &AppState,
    inventory: &CurrentInventory,
    id: Uuid,
) -> Result<Arc<Upload>, ApiError> {
    state
        .imports
        .get(
            id,
            inventory.id(),
            inventory.user.session_id(),
            Instant::now(),
        )
        .ok_or(ApiError::NotFound)
}

/// `POST /import/uploads/{id}/preview`: every row with what the commit would do, the list
/// values with what becomes of them. Writes nothing.
#[utoipa::path(
    post,
    path = "/import/uploads/{id}/preview",
    operation_id = "preview_import",
    tag = "import",
    params(("id" = Uuid, Path, description = "Upload ID")),
    request_body = PlanRequest,
    responses(
        (status = 200, description = "The preview; `ready` says whether the commit would run", body = Preview),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no such upload of this session, or a `use_id` that is not an entry of this inventory's list, or a `weapons[n].item_id`, `weapons[n].category_id` or `ammo[n].ammo_type_id` not of this inventory", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`data_key_unavailable`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`sheets`: `required`; `sheets[n].sheet`: `invalid`, `twice`; `sheets[n].header_row`: `invalid`; `sheets[n].columns`: `invalid` (no such column, or a field not of the kind), `twice`, `required` (a required field without a column); `lists`: `invalid` (a subcategory of another category); `boxes[n]`: `invalid` (not a row below the header of a sheet of kind `ammo` in this plan), `twice`; `boxes[n].description`: `required`, `too_long`, `invalid`; `weapons`: `no_weapon_category` (a weapon to create, and the inventory has no category of kind `shooting`)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn preview(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    _fresh: StepUp,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(request): ApiJson<PlanRequest>,
) -> Result<Json<Preview>, ApiError> {
    let upload = upload_of(&state, &inventory, id)?;
    let keys = unlocked(&state).await?;
    let mut conn = state.pool.acquire().await?;
    let context = db::import::context(&mut conn, inventory.id()).await?;
    drop(conn);
    let plan = plan::plan(&upload, &request, &context, &keys.fields)?;
    Ok(Json(plan.preview))
}

/// `POST /import/uploads/{id}/commit`: the plan of the same choices, written as one batch in one
/// transaction; then the upload is wiped.
#[utoipa::path(
    post,
    path = "/import/uploads/{id}/commit",
    operation_id = "commit_import",
    tag = "import",
    params(("id" = Uuid, Path, description = "Upload ID")),
    request_body = PlanRequest,
    responses(
        (status = 201, description = "The batch", body = Batch),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: as for the preview", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`data_key_unavailable`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "As for the preview; `products`: `duplicate_numbers` (a number is a duplicate within a product: resolve it with `boxes`, or leave a row out); `rows`: `errors` (a row to import has an error: see the preview), `nothing_to_import`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn commit(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    _fresh: StepUp,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(request): ApiJson<PlanRequest>,
) -> Result<(StatusCode, Json<Batch>), ApiError> {
    let upload = upload_of(&state, &inventory, id)?;
    let keys = unlocked(&state).await?;
    let scope = inventory.id();
    db::lists::ensure_seeded(&state.pool, scope).await?;
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    // Numbers are given one writer after the other, per product (as a purchase does).
    db::ammo::lock_all_types(&mut tx, scope).await?;
    let context = db::import::context(&mut tx, scope).await?;
    let plan = plan::plan(&upload, &request, &context, &keys.fields)?;
    if plan.duplicates() {
        return Err(ApiError::field("products", "duplicate_numbers"));
    }
    if plan.preview.counts.errors > 0 {
        return Err(ApiError::field("rows", "errors"));
    }
    if plan.rows.is_empty() {
        return Err(ApiError::field("rows", "nothing_to_import"));
    }
    let batch =
        db::import::insert_batch(&mut tx, scope, &upload.file_name, upload.workbook.file_type)
            .await?;
    write_rows(&mut tx, scope, &keys.fields, batch, &plan).await?;
    let (counted, _) = db::import::created(&mut tx, scope, batch).await?;
    let summary = db::import::summary(&plan, counted);
    db::import::finish(&mut tx, scope, batch, &summary).await?;
    db::audit::record(
        &mut tx,
        Some(inventory.user.id()),
        Action::DataImported,
        Some(("import_batch", batch)),
        Some(client.0),
        json!({
            "file_type": upload.workbook.file_type.as_str(),
            "kinds": summary.sheets.iter().map(|s| s.kind.as_str()).collect::<Vec<_>>(),
            "new": plan.preview.counts.new,
            "imported_before": plan.preview.counts.imported_before,
            "excluded": plan.preview.counts.excluded,
            "created": counted,
        }),
    )
    .await?;
    let batch = db::import::batches(&mut tx, scope, Some(batch))
        .await?
        .pop()
        .ok_or(ApiError::NotFound)?;
    tx.commit().await?;
    drop(plan);
    state.imports.remove(id, scope, inventory.user.session_id());
    Ok((StatusCode::CREATED, Json(batch)))
}

/// Writes the rows of a plan into the batch: list entries, items, boxes with their products, and
/// the sessions of usage rows with the weapons they create.
async fn write_rows(
    tx: &mut PgConnection,
    scope: InventoryId,
    keys: &FieldKeys,
    batch: Uuid,
    plan: &plan::Plan,
) -> Result<(), ApiError> {
    let created = db::import::create_entries(&mut *tx, scope, batch, plan).await?;
    let ids = EntryIds {
        plan,
        created: &created,
    };
    let mut boxes = Vec::new();
    let mut lines = Vec::new();
    let mut written = std::collections::HashMap::new();
    for row in &plan.rows {
        match &row.data {
            RowData::Item(item) => {
                let id = items::write(&mut *tx, scope, keys, batch, item, &ids).await?;
                written.insert(row.at, id);
            }
            RowData::Box(data) => boxes.push(data),
            RowData::Line(line) => lines.push(line),
        }
        db::import::insert_row(
            &mut *tx,
            scope,
            batch,
            row.kind,
            &row.fingerprint,
            row.occurrence,
        )
        .await?;
    }
    let products = if boxes.is_empty() {
        Vec::new()
    } else {
        let reusable = db::import::reusable_categories(&mut *tx, scope).await?;
        ammo::write(
            &mut *tx,
            scope,
            batch,
            &plan.products,
            &boxes,
            &ids,
            &|category| reusable.get(&category).copied().unwrap_or(false),
        )
        .await?
    };
    if !lines.is_empty() {
        let written = WrittenIds {
            entries: ids,
            items: written,
            products,
        };
        let created = sessions::write_weapons(
            &mut *tx,
            scope,
            keys,
            batch,
            &plan.matching.weapons,
            &written,
        )
        .await?;
        sessions::write(
            &mut *tx,
            scope,
            batch,
            &plan.matching,
            &lines,
            &created,
            &written,
        )
        .await?;
    }
    Ok(())
}

/// `GET /import/batches`: the batches of the inventory, newest first, undone ones included.
#[utoipa::path(
    get,
    path = "/import/batches",
    operation_id = "list_import_batches",
    tag = "import",
    responses(
        (status = 200, description = "The batches", body = [Batch]),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn batches(
    State(state): State<AppState>,
    inventory: CurrentInventory,
) -> Result<Json<Vec<Batch>>, ApiError> {
    let mut conn = state.pool.acquire().await?;
    Ok(Json(
        db::import::batches(&mut conn, inventory.id(), None).await?,
    ))
}

/// `POST /import/batches/{id}/undo`: deletes exactly the rows the batch created, as long as
/// none of them was changed or used since.
#[utoipa::path(
    post,
    path = "/import/batches/{id}/undo",
    operation_id = "undo_import_batch",
    tag = "import",
    params(("id" = Uuid, Path, description = "Batch ID")),
    responses(
        (status = 200, description = "The batch, undone", body = Batch),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`already_undone`; `batch_changed`: a row of the batch was changed, deleted or merged, or is used by a row outside it (nothing was undone)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn undo(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    _fresh: StepUp,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Batch>, ApiError> {
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let batch = db::import::undo(&mut tx, scope, id).await?;
    db::audit::record(
        &mut tx,
        Some(inventory.user.id()),
        Action::ImportUndone,
        Some(("import_batch", batch.id)),
        Some(client.0),
        json!({ "created": batch.summary.created }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(batch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_loses_its_path_and_is_checked() {
        assert_eq!(
            file_name("C:\\Users\\x\\Inventar.xlsx").unwrap(),
            "Inventar.xlsx"
        );
        assert_eq!(file_name("/tmp/a/ b.csv ").unwrap(), "b.csv");
        assert_eq!(file_name("dir/").unwrap_err().code(), "validation");
        assert!(file_name(&"x".repeat(256)).is_err());
        assert!(file_name("a\u{202e}b.xlsx").is_err());
        assert!(file_name(&"x".repeat(255)).is_ok());
    }

    #[test]
    fn the_body_limit_takes_a_file_at_the_limit() {
        // base64 makes four characters of three bytes.
        let encoded = LIMITS.file_bytes.div_ceil(3) * 4;
        assert!(encoded + 1024 < UPLOAD_BODY_LIMIT);
    }

    #[test]
    fn nothing_prints_the_file() {
        let request = UploadRequest {
            file_name: "a.csv".into(),
            content: "REVNTy0x".into(),
        };
        assert_eq!(format!("{request:?}"), "UploadRequest([redacted])");
    }
}
