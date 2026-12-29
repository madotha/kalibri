//! API errors as `application/problem+json` (RFC 9457) with stable codes.
//!
//! Clients translate the `code`; the server never sends text meant for people.
//! Internal errors are logged with the request ID; the client only gets
//! `internal` and that ID.

use axum::{
    Json,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;

use crate::db;

tokio::task_local! {
    /// The ID of the request being handled, set by the web layer.
    pub static REQUEST_ID: String;
}

/// A box number that a product has given already (`box_number_taken`).
#[derive(Debug, Clone, Serialize, PartialEq, Eq, utoipa::ToSchema)]
pub struct TakenNumber {
    pub box_no: i32,
    /// The box of the product that has the number now; `null` when that box was deleted for
    /// good (a number is never given twice).
    pub box_id: Option<uuid::Uuid>,
}

/// A rejected field in a validation error.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, utoipa::ToSchema)]
pub struct FieldError {
    pub field: String,
    pub code: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("validation failed")]
    Validation(Vec<FieldError>),
    /// The body is not valid JSON (syntax), so no field can be named.
    #[error("malformed body")]
    MalformedBody,
    #[error("authentication required")]
    Unauthorized,
    /// Signed in, but not allowed (for example an admin route for a user).
    #[error("forbidden")]
    Forbidden,
    /// The session may only change the password (and sign out) until it does.
    #[error("password change required")]
    PasswordChangeRequired,
    /// The account must set up its second factor first; until then the
    /// session may only do that, change the password and sign out.
    #[error("second factor required")]
    SecondFactorRequired,
    /// The route needs a fresh sign-in (step-up: the password, and the second
    /// factor if the account has one, within the last 10 minutes).
    #[error("step-up required")]
    StepUpRequired,
    /// A password step waiting for its second factor is over; the code says
    /// why. The client signs in again from the start.
    #[error("sign in again: {0}")]
    SignInAgain(&'static str),
    /// Sign-in failed. The same answer for an unknown user, a wrong password, a
    /// disabled account and an account without a password.
    #[error("invalid credentials")]
    InvalidCredentials,
    /// The password is right, but the password form is limited to instance
    /// admins (break-glass): sign in through the identity provider.
    #[error("password login disabled")]
    PasswordLoginDisabled,
    /// Break-glass would leave this many users (enabled, no admin, no linked
    /// identity) without a way to sign in; the admin must confirm.
    #[error("users without single sign-on: {count}")]
    UsersWithoutSingleSignOn { count: i64 },
    /// A state-changing request that a browser sent from another site.
    #[error("cross-site request refused")]
    CrossSite,
    /// The request conflicts with the current state; the code says how.
    #[error("conflict: {0}")]
    Conflict(&'static str),
    /// The row changed since the client read it (`version` differs). The
    /// answer carries the current row, so the client can show both.
    #[error("version conflict")]
    VersionConflict(Box<serde_json::Value>),
    /// Box numbers the product has given already, each with the box that has it.
    #[error("box number taken")]
    BoxNumberTaken(Vec<TakenNumber>),
    #[error("not found")]
    NotFound,
    /// The invitation token leads to no open invitation (wrong, used, revoked,
    /// expired, or its creator is disabled or no admin any more): one answer
    /// for all of them.
    #[error("invitation invalid")]
    InvitationInvalid,
    #[error("method not allowed")]
    MethodNotAllowed,
    #[error("payload too large")]
    PayloadTooLarge,
    /// Bodies must be `application/json`.
    #[error("unsupported media type")]
    UnsupportedMediaType,
    /// Rate limit or sign-in pause; the client may retry after this many seconds.
    #[error("too many requests")]
    TooManyRequests { retry_after_secs: u64 },
    #[error("service unavailable")]
    Unavailable,
    /// The identity provider cannot be reached (discovery, keys or token
    /// endpoint); the password form still works.
    #[error("identity provider unavailable")]
    OidcUnavailable,
    /// Too many password checks are waiting; the client may retry after this
    /// many seconds.
    #[error("busy")]
    Busy { retry_after_secs: u64 },
    #[error("internal error: {0}")]
    Internal(#[source] Box<dyn std::error::Error + Send + Sync>),
}

impl FieldError {
    #[must_use]
    pub fn new(field: &str, code: &str) -> Self {
        Self {
            field: field.to_owned(),
            code: code.to_owned(),
        }
    }
}

impl ApiError {
    pub fn internal(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Internal(Box::new(error))
    }

    /// A validation error for one field.
    #[must_use]
    pub fn field(field: &str, code: &str) -> Self {
        Self::Validation(vec![FieldError::new(field, code)])
    }

    #[must_use]
    pub fn status(&self) -> StatusCode {
        match self {
            Self::Validation(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::MalformedBody => StatusCode::BAD_REQUEST,
            Self::Unauthorized | Self::InvalidCredentials | Self::SignInAgain(_) => {
                StatusCode::UNAUTHORIZED
            }
            Self::CrossSite
            | Self::Forbidden
            | Self::PasswordChangeRequired
            | Self::SecondFactorRequired
            | Self::StepUpRequired
            | Self::PasswordLoginDisabled => StatusCode::FORBIDDEN,
            Self::Conflict(_)
            | Self::VersionConflict(_)
            | Self::BoxNumberTaken(_)
            | Self::UsersWithoutSingleSignOn { .. } => StatusCode::CONFLICT,
            Self::NotFound | Self::InvitationInvalid => StatusCode::NOT_FOUND,
            Self::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            Self::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::UnsupportedMediaType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Self::TooManyRequests { .. } => StatusCode::TOO_MANY_REQUESTS,
            Self::Unavailable | Self::OidcUnavailable | Self::Busy { .. } => {
                StatusCode::SERVICE_UNAVAILABLE
            }
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    /// Stable, `snake_case`, part of the API contract.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Validation(_) => "validation",
            Self::MalformedBody => "malformed_body",
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::PasswordChangeRequired => "password_change_required",
            Self::SecondFactorRequired => "second_factor_required",
            Self::StepUpRequired => "step_up_required",
            Self::SignInAgain(code) | Self::Conflict(code) => code,
            Self::InvalidCredentials => "invalid_credentials",
            Self::PasswordLoginDisabled => "password_login_disabled",
            Self::UsersWithoutSingleSignOn { .. } => "users_without_single_sign_on",
            Self::CrossSite => "cross_site",
            Self::VersionConflict(_) => "version_conflict",
            Self::BoxNumberTaken(_) => "box_number_taken",
            Self::NotFound => "not_found",
            Self::InvitationInvalid => "invitation_invalid",
            Self::MethodNotAllowed => "method_not_allowed",
            Self::PayloadTooLarge => "payload_too_large",
            Self::UnsupportedMediaType => "unsupported_media_type",
            Self::TooManyRequests { .. } => "too_many_requests",
            Self::Unavailable => "unavailable",
            Self::OidcUnavailable => "oidc_unavailable",
            Self::Busy { .. } => "busy",
            Self::Internal(_) => "internal",
        }
    }
}

/// Only the code and the constraint reach the log: `PostgreSQL`'s message can quote
/// values, and field contents never go into logs.
impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        Self::Internal(db::error_for_log(&error).into())
    }
}

/// The shape of every error answer, for the `OpenAPI` document. The answers
/// themselves are built from [`ApiError`].
#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = Problem)]
#[allow(dead_code)] // never built: describes `Problem` for the API document
pub struct ProblemDoc {
    /// Always `about:blank`.
    #[serde(rename = "type")]
    kind: String,
    title: String,
    status: u16,
    /// Stable, `snake_case`; clients translate it.
    code: String,
    /// Only for `validation`.
    errors: Option<Vec<FieldError>>,
    /// Only for `version_conflict`: the row as it is now (the same shape as
    /// the resource's normal answer).
    #[schema(value_type = Option<Object>)]
    current: Option<serde_json::Value>,
    /// Only for `users_without_single_sign_on`: how many enabled users who are
    /// no admin have no linked identity.
    affected_users: Option<i64>,
    /// Only for `box_number_taken`: the numbers, each with the box that has it.
    taken: Option<Vec<TakenNumber>>,
    /// Only for `internal`: quote it when reporting the problem.
    request_id: Option<String>,
}

#[derive(Serialize)]
struct Problem<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    title: &'static str,
    status: u16,
    code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    errors: Option<&'a [FieldError]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    current: Option<&'a serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    affected_users: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    taken: Option<&'a [TakenNumber]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    request_id: Option<String>,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status();
        let request_id = REQUEST_ID.try_with(Clone::clone).ok();
        if let Self::Internal(source) = &self {
            tracing::error!(error = %source, request_id = request_id.as_deref(), "internal error");
        }
        let problem = Problem {
            kind: "about:blank",
            title: status.canonical_reason().unwrap_or("Error"),
            status: status.as_u16(),
            code: self.code(),
            errors: match &self {
                Self::Validation(errors) => Some(errors),
                _ => None,
            },
            current: match &self {
                Self::VersionConflict(current) => Some(current.as_ref()),
                _ => None,
            },
            affected_users: match &self {
                Self::UsersWithoutSingleSignOn { count } => Some(*count),
                _ => None,
            },
            taken: match &self {
                Self::BoxNumberTaken(taken) => Some(taken),
                _ => None,
            },
            request_id: matches!(self, Self::Internal(_))
                .then_some(request_id)
                .flatten(),
        };
        let mut response = (status, Json(problem)).into_response();
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
        if let Self::TooManyRequests { retry_after_secs } | Self::Busy { retry_after_secs } = self {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(retry_after_secs));
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_stable_snake_case() {
        let errors = [
            ApiError::Validation(vec![]),
            ApiError::MalformedBody,
            ApiError::Unauthorized,
            ApiError::Forbidden,
            ApiError::PasswordChangeRequired,
            ApiError::SecondFactorRequired,
            ApiError::StepUpRequired,
            ApiError::SignInAgain("totp_attempts_used_up"),
            ApiError::InvalidCredentials,
            ApiError::PasswordLoginDisabled,
            ApiError::UsersWithoutSingleSignOn { count: 1 },
            ApiError::CrossSite,
            ApiError::Conflict("number_taken"),
            ApiError::VersionConflict(Box::default()),
            ApiError::BoxNumberTaken(vec![]),
            ApiError::NotFound,
            ApiError::InvitationInvalid,
            ApiError::MethodNotAllowed,
            ApiError::PayloadTooLarge,
            ApiError::UnsupportedMediaType,
            ApiError::TooManyRequests {
                retry_after_secs: 1,
            },
            ApiError::Unavailable,
            ApiError::OidcUnavailable,
            ApiError::Busy {
                retry_after_secs: 1,
            },
            ApiError::internal(std::fmt::Error),
        ];
        let codes: Vec<_> = errors.iter().map(ApiError::code).collect();
        assert_eq!(
            codes,
            [
                "validation",
                "malformed_body",
                "unauthorized",
                "forbidden",
                "password_change_required",
                "second_factor_required",
                "step_up_required",
                "totp_attempts_used_up",
                "invalid_credentials",
                "password_login_disabled",
                "users_without_single_sign_on",
                "cross_site",
                "number_taken",
                "version_conflict",
                "box_number_taken",
                "not_found",
                "invitation_invalid",
                "method_not_allowed",
                "payload_too_large",
                "unsupported_media_type",
                "too_many_requests",
                "unavailable",
                "oidc_unavailable",
                "busy",
                "internal"
            ]
        );
    }
}
