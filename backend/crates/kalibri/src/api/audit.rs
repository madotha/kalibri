//! The audit log as the users see it (`concept/security-and-privacy.md` 9, T4): each user
//! their own entries (`GET /me/audit`, start page → Sicherheit), an admin the account and
//! instance entries of everyone (`GET /admin/audit`), never inventory actions of others.
//!
//! An entry shows when, what and from which address (shortened to its network after 30
//! days); never its details or target, which stay for an investigation on the host.
//! Reading the log is not audited.

use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    access::{AdminUser, CurrentUser},
    api::extract::ApiQuery,
    db::{self, audit::Listed},
    error::{ApiError, ProblemDoc},
    web::AppState,
};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct AuditQuery {
    /// Cursor: the `next_cursor` of the previous page.
    pub before: Option<Uuid>,
}

/// One entry of the audit log.
#[derive(Debug, Serialize, ToSchema)]
pub struct AuditEntry {
    pub id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// The stable action string, e.g. `login_succeeded`.
    pub action: String,
    /// The client address: in full for 30 days, then its network (`203.0.113.0/24`).
    pub ip: Option<String>,
    /// Who acted (the admin list only; `null` in the own list and for nobody signed in).
    pub username: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuditPage {
    /// Newest first, at most 50.
    pub entries: Vec<AuditEntry>,
    /// Pass as `before` for the next page; `null` on the last page.
    pub next_cursor: Option<Uuid>,
}

fn page(rows: Vec<Listed>) -> AuditPage {
    let size = usize::try_from(db::audit::PAGE).unwrap_or(usize::MAX);
    let more = rows.len() > size;
    let entries: Vec<AuditEntry> = rows
        .into_iter()
        .take(size)
        .map(|row| AuditEntry {
            id: row.id,
            at: row.at,
            action: row.action,
            ip: row.ip.map(|ip| {
                if ip.prefix_len() == ip.max_prefix_len() {
                    ip.addr().to_string()
                } else {
                    ip.trunc().to_string()
                }
            }),
            username: row.username,
        })
        .collect();
    let next_cursor = if more {
        entries.last().map(|entry| entry.id)
    } else {
        None
    };
    AuditPage {
        entries,
        next_cursor,
    }
}

/// `GET /me/audit`: the user's own entries, newest first, 50 a page: what they did, the
/// failed sign-ins on their account, and what an admin or the host did to it.
#[utoipa::path(
    get,
    path = "/me/audit",
    tag = "me",
    params(AuditQuery),
    responses(
        (status = 200, description = "One page of entries", body = AuditPage),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`query`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn own(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiQuery(query): ApiQuery<AuditQuery>,
) -> Result<Json<AuditPage>, ApiError> {
    let rows = db::audit::list_of_user(&state.pool, user.id(), query.before).await?;
    Ok(Json(page(rows)))
}

/// `GET /admin/audit`: the instance's entries for admins, newest first, 50 a page: every
/// account and instance action of everyone; inventory actions (exports, imports, disposals,
/// the trash) only of the admin's own.
#[utoipa::path(
    get,
    path = "/audit",
    tag = "admin",
    params(AuditQuery),
    responses(
        (status = 200, description = "One page of entries", body = AuditPage),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`forbidden`: not an instance admin; `password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`query`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn instance(
    State(state): State<AppState>,
    admin: AdminUser,
    ApiQuery(query): ApiQuery<AuditQuery>,
) -> Result<Json<AuditPage>, ApiError> {
    let rows = db::audit::list_of_instance(&state.pool, admin.0.id(), query.before).await?;
    Ok(Json(page(rows)))
}
