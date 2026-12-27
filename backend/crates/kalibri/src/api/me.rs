//! `/me`: the signed-in user's account and sessions.

use axum::{
    Json,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::json;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::CurrentUser,
    api::extract::ApiPath,
    client_ip::ClientIp,
    db::{self, audit::Action, users::Profile},
    error::{ApiError, ProblemDoc},
    web::AppState,
};

/// The signed-in user's own account. Later steps add what the app needs at its
/// start (setup state, the second factor, the inventory).
#[derive(Debug, Serialize, ToSchema)]
pub struct MeResponse {
    pub id: Uuid,
    pub username: String,
    pub display_name: String,
    pub is_admin: bool,
    pub must_change_password: bool,
    /// `None`: the instance default.
    pub language: Option<String>,
    /// The theme.
    #[schema(value_type = ColorMode)]
    pub color_mode: String,
}

/// The values of `color_mode` (the database allows only these), for the
/// `OpenAPI` document.
#[derive(ToSchema)]
#[schema(rename_all = "lowercase")]
#[allow(dead_code)] // never built: describes the column for the API document
pub enum ColorMode {
    System,
    Light,
    Dark,
}

impl From<Profile> for MeResponse {
    fn from(profile: Profile) -> Self {
        Self {
            id: profile.id,
            username: profile.username,
            display_name: profile.display_name,
            is_admin: profile.is_admin,
            must_change_password: profile.must_change_password,
            language: profile.language,
            color_mode: profile.color_mode,
        }
    }
}

/// `GET /me`.
#[utoipa::path(
    get,
    path = "/me",
    tag = "me",
    responses(
        (status = 200, description = "The account", body = MeResponse),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn me(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<MeResponse>, ApiError> {
    let profile = db::users::profile(&state.pool, user.id())
        .await?
        .ok_or(ApiError::Unauthorized)?;
    Ok(Json(profile.into()))
}

/// One of the user's sessions (device and last use). Never the token or its hash.
#[derive(Debug, Serialize, ToSchema)]
pub struct SessionInfo {
    pub id: Uuid,
    /// The session this request was made with.
    pub current: bool,
    pub auth_method: String,
    #[serde(with = "time::serde::rfc3339")]
    pub signed_in_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub last_seen_at: OffsetDateTime,
    pub user_agent: Option<String>,
}

/// `GET /me/sessions`: the user's own live sessions, most recently used first.
#[utoipa::path(
    get,
    path = "/me/sessions",
    tag = "me",
    responses(
        (status = 200, description = "Most recently used first", body = Vec<SessionInfo>),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn sessions(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<SessionInfo>>, ApiError> {
    let list = db::sessions::list_of_user(&state.pool, user.id()).await?;
    Ok(Json(
        list.into_iter()
            .map(|session| SessionInfo {
                current: session.id == user.session_id(),
                id: session.id,
                auth_method: session.auth_method,
                signed_in_at: session.authenticated_at,
                last_seen_at: session.last_seen_at,
                user_agent: session.user_agent,
            })
            .collect(),
    ))
}

/// `DELETE /me/sessions/{id}`: signs out one of the user's own sessions ("lost
/// phone"). Someone else's session ID gives `404`, exactly like an unknown one.
#[utoipa::path(
    delete,
    path = "/me/sessions/{id}",
    tag = "me",
    params(("id" = Uuid, Path, description = "Session ID from the list")),
    responses(
        (status = 204, description = "Signed out (removes the cookie if it was this session)"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no such session of this user", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn revoke_session(
    State(state): State<AppState>,
    user: CurrentUser,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Response, ApiError> {
    let mut tx = state.pool.begin().await?;
    if !db::sessions::delete_own(&mut *tx, id, user.id()).await? {
        return Err(ApiError::NotFound);
    }
    db::audit::record(
        &mut tx,
        Some(user.id()),
        Action::SessionRevoked,
        Some(("session", id)),
        Some(client.0),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    if user.session_id() == id {
        return Ok((
            StatusCode::NO_CONTENT,
            [(header::SET_COOKIE, state.auth.cookie.clear())],
        )
            .into_response());
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// How many sessions "sign out everywhere else" ended.
#[derive(Debug, Serialize, ToSchema)]
pub struct EndedSessions {
    pub ended: u64,
}

/// `POST /me/sessions/end-others`: signs out every other session of the user;
/// this one stays.
#[utoipa::path(
    post,
    path = "/me/sessions/end-others",
    tag = "me",
    responses(
        (status = 200, description = "How many sessions were ended", body = EndedSessions),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn end_other_sessions(
    State(state): State<AppState>,
    user: CurrentUser,
    client: ClientIp,
) -> Result<Json<EndedSessions>, ApiError> {
    let mut tx = state.pool.begin().await?;
    let ended = db::sessions::delete_others_of_user(&mut *tx, user.id(), user.session_id()).await?;
    db::audit::record(
        &mut tx,
        Some(user.id()),
        Action::OtherSessionsRevoked,
        None,
        Some(client.0),
        json!({ "ended": ended }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(EndedSessions { ended }))
}
