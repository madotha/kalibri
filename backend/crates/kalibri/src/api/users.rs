//! `/admin/users`: the user list for instance admins, and what they can do to
//! an account (disable or enable, make or remove an admin, reset the password
//! or the second factor). Ported from Gefuel 0.13.2.
//!
//! - The list shows facts about the accounts only, never anything of their
//!   inventories (R-49).
//! - Every change needs the admin's step-up and is audited.
//! - An admin changes other accounts only; their own goes through Übersicht →
//!   Sicherheit. Removing one's own admin role is the exception: allowed while
//!   another enabled admin remains.
//! - Never: no enabled admin left, or (while the password form is limited to
//!   admins, `break_glass`) no enabled admin with a password left. Another
//!   enabled admin's password or second factor is never reset here (one admin
//!   must not take over another's account).
//! - Changes that concern admins are serialised on the settings row, so two
//!   admins removing each other at the same moment cannot both succeed.

use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    access::{AdminUser, StepUp},
    api::extract::{ApiJson, ApiPath},
    auth::{
        PasswordLogin, password,
        throttle::{totp_hash, user_hash, username_hash},
    },
    client_ip::ClientIp,
    db::{self, audit::Action, users::Target},
    error::{ApiError, ProblemDoc},
    secret::Secret,
    web::AppState,
};

const PAGE_SIZE: i64 = 100;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct UsersQuery {
    /// Cursor: the `next_cursor` of the previous page.
    pub after: Option<String>,
}

/// An account as admins see it. Never anything of its inventory.
#[derive(Debug, Serialize, ToSchema)]
#[allow(clippy::struct_excessive_bools)] // independent facts of one account, as the API sends them
pub struct AdminUserInfo {
    pub id: Uuid,
    pub username: String,
    pub display_name: String,
    pub is_admin: bool,
    pub disabled: bool,
    /// Must change the password at the next sign-in (after a reset).
    pub must_change_password: bool,
    /// Sign-in methods: a local password.
    pub has_password: bool,
    /// Sign-in methods: TOTP as second factor of the password.
    pub totp_enabled: bool,
    /// Sign-in methods: how many identities of the provider are linked.
    pub single_sign_on: i64,
    /// The last use of the app (any session); `null`: never signed in.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub last_active_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UserPage {
    /// In username order.
    pub users: Vec<AdminUserInfo>,
    /// Pass as `after` for the next page; `null` on the last page.
    pub next_cursor: Option<String>,
}

/// `GET /admin/users`: all accounts, 100 per page, in username order.
#[utoipa::path(
    get,
    path = "/users",
    tag = "admin",
    params(UsersQuery),
    responses(
        (status = 200, description = "One page of users", body = UserPage),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`forbidden`: not an instance admin; `password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`after`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn list(
    State(state): State<AppState>,
    _admin: AdminUser,
    query: Result<Query<UsersQuery>, QueryRejection>,
) -> Result<Json<UserPage>, ApiError> {
    let Query(query) = query.map_err(|_| ApiError::field("after", "invalid"))?;
    let rows =
        db::users::list_for_admin(&state.pool, query.after.as_deref(), PAGE_SIZE + 1).await?;
    let page = usize::try_from(PAGE_SIZE).unwrap_or(usize::MAX);
    let more = rows.len() > page;
    let users: Vec<AdminUserInfo> = rows
        .into_iter()
        .take(page)
        .map(|row| AdminUserInfo {
            id: row.id,
            username: row.username,
            display_name: row.display_name,
            is_admin: row.is_admin,
            disabled: row.disabled_at.is_some(),
            must_change_password: row.must_change_password,
            has_password: row.has_password,
            totp_enabled: row.totp_enabled,
            single_sign_on: row.single_sign_on,
            last_active_at: row.last_active_at,
            created_at: row.created_at,
        })
        .collect();
    let next_cursor = if more {
        users.last().map(|user| user.username.clone())
    } else {
        None
    };
    Ok(Json(UserPage { users, next_cursor }))
}

/// Locks the settings row (changes that concern admins one at a time),
/// checks again under that lock that the acting admin is still an enabled
/// admin (`403 forbidden` if not: another admin was quicker), and locks the
/// target's row. Returns the stored password-login mode and the target.
async fn begin_change(
    conn: &mut PgConnection,
    actor: Uuid,
    id: Uuid,
) -> Result<(String, Target), ApiError> {
    let mode = db::instance::password_login_for_update(&mut *conn).await?;
    if !db::users::is_enabled_admin_for_share(&mut *conn, actor).await? {
        return Err(ApiError::Forbidden);
    }
    let target = db::users::target_for_update(&mut *conn, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok((mode, target))
}

/// Refuses a change that would take `target` out of the admins who can sign
/// in: never the last enabled admin; while the password form is limited to
/// admins (`break_glass`), never the last enabled admin with a password.
async fn keep_an_admin(
    conn: &mut PgConnection,
    mode: &str,
    target: &Target,
) -> Result<(), ApiError> {
    if !target.is_admin || target.disabled {
        return Ok(());
    }
    if db::users::enabled_admins(&mut *conn).await? <= 1 {
        return Err(ApiError::Conflict("last_admin"));
    }
    if PasswordLogin::parse(mode) == Some(PasswordLogin::BreakGlass)
        && target.has_password
        && db::instance::break_glass_admins(&mut *conn).await? <= 1
    {
        return Err(ApiError::Conflict("no_break_glass_admin"));
    }
    Ok(())
}

/// An admin may not reset another enabled admin's password or second factor:
/// that would let one admin take over another's account. Remove the role
/// first (or use `kalibri admin` on the host).
fn refuse_admin_target(target: &Target) -> Result<(), ApiError> {
    if target.is_admin && !target.disabled {
        return Err(ApiError::Conflict("target_is_admin"));
    }
    Ok(())
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetDisabled {
    pub disabled: bool,
}

/// `PUT /admin/users/{id}/disabled`: disables an account (it can no longer
/// sign in, with a password or through the provider; all its sessions end at
/// once; its open invitations are revoked for good) or enables it again. Not
/// one's own (`409 own_account`), not the last enabled admin, and while the
/// password form is limited to admins not the last enabled admin with a
/// password. Needs the step-up; audited.
#[utoipa::path(
    put,
    path = "/users/{id}/disabled",
    tag = "admin",
    params(("id" = Uuid, Path, description = "User ID")),
    request_body = SetDisabled,
    responses(
        (status = 204, description = "Done (also when it already was so)"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`forbidden`: not an instance admin; `step_up_required`: confirm the sign-in first; `password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no such user", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`own_account`, `last_admin`, `no_break_glass_admin`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`body`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn set_disabled(
    State(state): State<AppState>,
    admin: AdminUser,
    _fresh: StepUp,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<SetDisabled>,
) -> Result<StatusCode, ApiError> {
    let admin_id = admin.0.id();
    if id == admin_id {
        return Err(ApiError::Conflict("own_account"));
    }
    let mut tx = state.pool.begin().await?;
    let (mode, target) = begin_change(&mut tx, admin_id, id).await?;
    if target.disabled == body.disabled {
        return Ok(StatusCode::NO_CONTENT);
    }
    if body.disabled {
        keep_an_admin(&mut tx, &mode, &target).await?;
        db::users::set_disabled(&mut *tx, id, true).await?;
        // Sessions of a disabled user are refused at once anyway; removed here.
        let sessions_ended = db::sessions::delete_all_of_user(&mut *tx, id).await?;
        // For good: enabling the account again does not bring them back.
        let invitations_revoked = db::invitations::revoke_all_of(&mut *tx, id).await?;
        db::audit::record(
            &mut tx,
            Some(admin_id),
            Action::UserDisabled,
            Some(("user", id)),
            Some(client.0),
            json!({
                "sessions_ended": sessions_ended,
                "invitations_revoked": invitations_revoked,
            }),
        )
        .await?;
    } else {
        db::users::set_disabled(&mut *tx, id, false).await?;
        db::audit::record(
            &mut tx,
            Some(admin_id),
            Action::UserEnabled,
            Some(("user", id)),
            Some(client.0),
            json!({}),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetAdmin {
    pub is_admin: bool,
}

/// `PUT /admin/users/{id}/admin`: makes a user an instance admin, or removes
/// the role (and with it their open invitations, for good). Removing it is
/// refused for the last enabled admin and, while the password form is limited
/// to admins, for the last enabled admin with a password; admins may remove
/// their own role within those rules. A disabled account is enabled first.
/// Needs the step-up; audited.
#[utoipa::path(
    put,
    path = "/users/{id}/admin",
    tag = "admin",
    params(("id" = Uuid, Path, description = "User ID")),
    request_body = SetAdmin,
    responses(
        (status = 204, description = "Done (also when it already was so)"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`forbidden`: not an instance admin; `step_up_required`: confirm the sign-in first; `password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no such user", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`last_admin`, `no_break_glass_admin`, `user_disabled` (enable the account first)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`body`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn set_admin(
    State(state): State<AppState>,
    admin: AdminUser,
    _fresh: StepUp,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<SetAdmin>,
) -> Result<StatusCode, ApiError> {
    let admin_id = admin.0.id();
    let mut tx = state.pool.begin().await?;
    let (mode, target) = begin_change(&mut tx, admin_id, id).await?;
    if target.is_admin == body.is_admin {
        return Ok(StatusCode::NO_CONTENT);
    }
    let mut detail = json!({});
    let action = if body.is_admin {
        if target.disabled {
            return Err(ApiError::Conflict("user_disabled"));
        }
        Action::AdminGranted
    } else {
        keep_an_admin(&mut tx, &mode, &target).await?;
        // Only admins invite: their invitations end with the role (for good:
        // granting it again does not bring them back).
        let revoked = db::invitations::revoke_all_of(&mut *tx, id).await?;
        detail = json!({ "invitations_revoked": revoked });
        Action::AdminRevoked
    };
    db::users::set_admin(&mut *tx, id, body.is_admin).await?;
    db::audit::record(
        &mut tx,
        Some(admin_id),
        action,
        Some(("user", id)),
        Some(client.0),
        detail,
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A one-time password, shown once.
#[derive(Serialize, ToSchema)]
pub struct OneTimePassword {
    /// 20 random characters. Hand it to the user; they must choose a new
    /// password at the next sign-in.
    pub password: String,
}

impl std::fmt::Debug for OneTimePassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OneTimePassword([redacted])")
    }
}

/// `POST /admin/users/{id}/password-reset`: sets a new, generated one-time
/// password for another user, which they must change at the next sign-in;
/// ends all their sessions, lifts their sign-in pauses and revokes their open
/// invitations. Their second factor stays (reset it separately if the phone
/// is lost). Not one's own (`409 own_account`: use Übersicht → Sicherheit), not
/// another enabled admin's (`409 target_is_admin`: remove the role first;
/// `kalibri admin reset-password` on the host stays the way back), and not
/// for an account that signs in through single sign-on only (`409
/// single_sign_on_only`). Needs the step-up; audited (never the password).
#[utoipa::path(
    post,
    path = "/users/{id}/password-reset",
    tag = "admin",
    params(("id" = Uuid, Path, description = "User ID")),
    responses(
        (status = 200, description = "The one-time password, shown only now", body = OneTimePassword),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`forbidden`: not an instance admin; `step_up_required`: confirm the sign-in first; `password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no such user", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`own_account`: change your own password in Übersicht → Sicherheit; `target_is_admin`: remove the admin role first; `single_sign_on_only`: the account has no password", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 503, description = "`busy`: too many password checks at once; see `Retry-After`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn reset_password(
    State(state): State<AppState>,
    admin: AdminUser,
    _fresh: StepUp,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<OneTimePassword>, ApiError> {
    let admin_id = admin.0.id();
    if id == admin_id {
        return Err(ApiError::Conflict("own_account"));
    }
    if db::users::profile(&state.pool, id).await?.is_none() {
        return Err(ApiError::NotFound);
    }
    let password: Secret<String> = password::generate();
    let hash = state.auth.hasher.hash(password.expose()).await?;
    let mut tx = state.pool.begin().await?;
    let (_, target) = begin_change(&mut tx, admin_id, id).await?;
    refuse_admin_target(&target)?;
    if !target.has_password {
        return Err(ApiError::Conflict("single_sign_on_only"));
    }
    db::users::reset_password(&mut *tx, id, &hash).await?;
    let sessions_ended = db::sessions::delete_all_of_user(&mut *tx, id).await?;
    let invitations_revoked = db::invitations::revoke_all_of(&mut *tx, id).await?;
    db::login_failures::forget(&mut *tx, &[username_hash(&target.username), user_hash(id)]).await?;
    db::audit::record(
        &mut tx,
        Some(admin_id),
        Action::PasswordReset,
        Some(("user", id)),
        Some(client.0),
        json!({
            "via": "admin",
            "sessions_ended": sessions_ended,
            "invitations_revoked": invitations_revoked,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(OneTimePassword {
        password: password.expose().clone(),
    }))
}

/// `DELETE /admin/users/{id}/totp`: removes another user's second factor
/// (lost phone and no recovery codes left), ends all their sessions and
/// revokes their open invitations. The user signs in with the password alone
/// until they set it up again (at once, while the instance requires it).
/// Audited. An admin's own second factor is switched off in Übersicht →
/// Sicherheit, so a borrowed admin session cannot remove it here (`409
/// own_account`); another enabled admin's is refused too (`409
/// target_is_admin`: remove the role first, or use `kalibri admin reset-totp`
/// on the host). Needs the step-up.
#[utoipa::path(
    delete,
    path = "/users/{id}/totp",
    tag = "admin",
    params(("id" = Uuid, Path, description = "User ID")),
    responses(
        (status = 204, description = "The user has no second factor now (also when they had none)"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`forbidden`: not an instance admin; `step_up_required`: confirm the sign-in first; `password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no such user", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`own_account`: use Übersicht → Sicherheit for your own second factor; `target_is_admin`: remove the admin role first", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn reset_totp(
    State(state): State<AppState>,
    admin: AdminUser,
    _fresh: StepUp,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let admin_id = admin.0.id();
    if id == admin_id {
        return Err(ApiError::Conflict("own_account"));
    }
    let mut tx = state.pool.begin().await?;
    let (_, target) = begin_change(&mut tx, admin_id, id).await?;
    refuse_admin_target(&target)?;
    let removed = db::totp::remove(&mut tx, id).await?;
    // Pauses from wrong codes no longer mean anything.
    db::login_failures::forget(&mut *tx, &[totp_hash(id)]).await?;
    if removed {
        // Whoever has the lost phone may have a session too.
        let sessions_ended = db::sessions::delete_all_of_user(&mut *tx, id).await?;
        let invitations_revoked = db::invitations::revoke_all_of(&mut *tx, id).await?;
        db::audit::record(
            &mut tx,
            Some(admin_id),
            Action::TotpReset,
            Some(("user", id)),
            Some(client.0),
            json!({
                "via": "admin",
                "sessions_ended": sessions_ended,
                "invitations_revoked": invitations_revoked,
            }),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
