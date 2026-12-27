//! Who is calling: the layer that finds the session of every API request, and the
//! extractors handlers take it from.
//!
//! - [`guard`] resolves the client address, applies the network rate limit before
//!   any database work, looks up the session, applies the general rate limit and
//!   puts the [`Principal`] and the [`ClientIp`] into the request. A cookie that
//!   leads to no live session is removed in the response.
//! - Handlers get the signed-in user through [`CurrentUser`]: a handler that
//!   takes it cannot run without a session (401).
//!
//! M0.9 adds the deny-by-default decision here (public list, admin routes,
//! forced password change) and the test that walks every route.

use std::future::{Future, ready};

use axum::{
    extract::{FromRequestParts, Request, State},
    http::{header, request::Parts},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::{
    auth::{self, Principal, throttle::Requester},
    client_ip::ClientIp,
    error::ApiError,
    web::AppState,
};

/// The layer on the whole API (after the cross-site check).
pub async fn guard(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    let client = ClientIp::resolve(&request, &state.config.trusted_proxies);
    request.extensions_mut().insert(client);
    let limiters = &state.auth.limiters;
    // Before any database work: made-up cookies must not buy unlimited lookups.
    if let Err(error) = limiters.check_network(client.network()) {
        return error.into_response();
    }

    let cookie = state.auth.cookie;
    let principal = match cookie.read(request.headers()) {
        None => None,
        Some(token) => match auth::lookup(&state, &token.hash()).await {
            Ok(principal) => principal,
            Err(error) => return error.into_response(),
        },
    };
    let stale_cookie = principal.is_none() && cookie.present(request.headers());

    let requester = principal
        .as_ref()
        .map_or(Requester::Network(client.network()), |principal| {
            Requester::Session(principal.session_id)
        });
    let mut response = match limiters.check_general(requester) {
        Ok(()) => {
            if let Some(principal) = principal {
                request.extensions_mut().insert(principal);
            }
            next.run(request).await
        }
        Err(error) => error.into_response(),
    };
    if stale_cookie && !response.headers().contains_key(header::SET_COOKIE) {
        response
            .headers_mut()
            .append(header::SET_COOKIE, cookie.clear());
    }
    response
}

/// A signed-in user. Handlers that take it cannot run without a session.
#[derive(Debug, Clone)]
pub struct CurrentUser(pub Principal);

impl CurrentUser {
    #[must_use]
    pub fn id(&self) -> uuid::Uuid {
        self.0.user_id
    }

    #[must_use]
    pub fn session_id(&self) -> uuid::Uuid {
        self.0.session_id
    }
}

impl<S: Send + Sync> FromRequestParts<S> for CurrentUser {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        ready(
            parts
                .extensions
                .get::<Principal>()
                .cloned()
                .map(Self)
                .ok_or(ApiError::Unauthorized),
        )
    }
}

impl<S: Send + Sync> FromRequestParts<S> for ClientIp {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        ready(
            parts
                .extensions
                .get::<Self>()
                .copied()
                .ok_or_else(|| ApiError::Internal("client IP not resolved".into())),
        )
    }
}
