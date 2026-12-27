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
use uuid::Uuid;

use crate::{
    access::CurrentUser,
    api::extract::ApiPath,
    client_ip::ClientIp,
    db::{self, audit::Action, users::Profile},
    error::ApiError,
    web::AppState,
};

/// The signed-in user's own account. Later steps add what the app needs at its
/// start (setup state, the second factor, the inventory).
#[derive(Debug, Serialize)]
pub struct MeResponse {
    pub id: Uuid,
    pub username: String,
    pub display_name: String,
    pub is_admin: bool,
    pub must_change_password: bool,
    /// `None`: the instance default.
    pub language: Option<String>,
    /// The theme: `system`, `light` or `dark`.
    pub color_mode: String,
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
#[derive(Debug, Serialize)]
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
#[derive(Debug, Serialize)]
pub struct EndedSessions {
    pub ended: u64,
}

/// `POST /me/sessions/end-others`: signs out every other session of the user;
/// this one stays.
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
