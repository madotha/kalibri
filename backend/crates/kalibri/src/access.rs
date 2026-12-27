//! Authorization: the one place that decides who may call what.
//!
//! - Every `/api/v1` route is in one of three routers (`api::public`,
//!   `api::authenticated`, `api::admin` under `/api/v1/admin/`). The public one
//!   is a short, explicit list.
//! - [`guard`], a layer on the whole API, resolves the client address, applies
//!   the network rate limit before any database work, looks up the session,
//!   applies the general rate limit and then [`Policy::decide`]: anything not in
//!   the public list without a session is refused (401), anything under
//!   `/api/v1/admin/` for non-admins (403), and anything but
//!   [`PASSWORD_CHANGE_ROUTES`] for a session that must change its password
//!   (403 `password_change_required`). A route added without thinking about
//!   access is therefore closed, not open. A cookie that leads to no live
//!   session is removed in the response.
//! - Handlers get access through extractor types, so the check is also in the
//!   function signature: [`CurrentUser`] and [`AdminUser`]. Domain queries take
//!   the owner from [`CurrentUser::id`], never from the request (R-49).
//! - The test `tests/server/access.rs` walks every route of the `OpenAPI`
//!   document and compares the public list against a fixed list.

use std::{
    collections::BTreeSet,
    future::{Future, ready},
    sync::Arc,
};

use axum::{
    extract::{FromRequestParts, MatchedPath, Request, State},
    http::{Method, header, request::Parts},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::{
    auth::{self, Principal, throttle::Requester},
    client_ip::ClientIp,
    error::ApiError,
    web::AppState,
};

/// All API routes live below this prefix.
pub const API_PREFIX: &str = "/api/v1";
/// Admin routes: only instance admins.
pub const ADMIN_PREFIX: &str = "/api/v1/admin/";
/// What a session with `must_change_password` may still call.
pub const PASSWORD_CHANGE_ROUTES: &[(&str, &str)] = &[
    ("POST", "/api/v1/me/password"),
    ("POST", "/api/v1/auth/logout"),
];

/// The routes that need no session, as (method, full route template). Built
/// from the `public` router, so the list and the routes cannot drift apart.
#[derive(Debug, Clone, Default)]
pub struct Policy {
    public: BTreeSet<(String, String)>,
}

impl Policy {
    #[must_use]
    pub fn new(public: impl IntoIterator<Item = (String, String)>) -> Self {
        Self {
            public: public.into_iter().collect(),
        }
    }

    /// The public list, for the tests and the documentation.
    pub fn public(&self) -> impl Iterator<Item = (&str, &str)> {
        self.public.iter().map(|(m, p)| (m.as_str(), p.as_str()))
    }

    fn is_public(&self, method: &Method, route: &str) -> bool {
        // HEAD is answered by GET routes and changes nothing either.
        let method = if *method == Method::HEAD {
            "GET"
        } else {
            method.as_str()
        };
        self.public
            .iter()
            .any(|(m, p)| m.as_str() == method && p.as_str() == route)
    }

    /// The decision for one request. `route` is the matched route template;
    /// `None` when no route matched (the request ends as a 404 without
    /// running any handler).
    pub fn decide(
        &self,
        method: &Method,
        route: Option<&str>,
        principal: Option<&Principal>,
    ) -> Result<(), ApiError> {
        let Some(route) = route else {
            return Ok(());
        };
        if self.is_public(method, route) {
            return Ok(());
        }
        let principal = principal.ok_or(ApiError::Unauthorized)?;
        if principal.must_change_password && !password_change_route(method.as_str(), route) {
            return Err(ApiError::PasswordChangeRequired);
        }
        if route.starts_with(ADMIN_PREFIX) && !principal.is_admin {
            return Err(ApiError::Forbidden);
        }
        Ok(())
    }
}

fn password_change_route(method: &str, route: &str) -> bool {
    PASSWORD_CHANGE_ROUTES
        .iter()
        .any(|(m, p)| *m == method && *p == route)
}

/// State of the [`guard`] layer.
#[derive(Clone)]
pub struct GuardState {
    pub app: AppState,
    pub policy: Arc<Policy>,
}

/// The layer on the whole API (after the cross-site check): client IP, network
/// rate limit, session lookup, general rate limit, then [`Policy::decide`].
/// Puts the [`Principal`] and the [`ClientIp`] into the request.
pub async fn guard(State(guard): State<GuardState>, mut request: Request, next: Next) -> Response {
    let state = &guard.app;
    let client = ClientIp::resolve(&request, &state.config.trusted_proxies);
    request.extensions_mut().insert(client);
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map(|path| path.as_str().to_owned());
    let limiters = &state.auth.limiters;
    // Before any database work: made-up cookies must not buy unlimited lookups.
    if let Err(error) = limiters.check_network(client.network()) {
        return error.into_response();
    }

    let cookie = state.auth.cookie;
    let principal = match cookie.read(request.headers()) {
        None => None,
        Some(token) => match auth::lookup(state, &token.hash()).await {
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
    let decision = limiters.check_general(requester).and_then(|()| {
        guard
            .policy
            .decide(request.method(), route.as_deref(), principal.as_ref())
    });
    let mut response = match decision {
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

impl CurrentUser {
    fn from_parts(parts: &Parts) -> Result<Self, ApiError> {
        let principal = parts
            .extensions
            .get::<Principal>()
            .cloned()
            .ok_or(ApiError::Unauthorized)?;
        // The guard enforces this already; checked again so an extractor never
        // hands out a principal that may only change its password.
        if principal.must_change_password {
            let allowed = parts
                .extensions
                .get::<MatchedPath>()
                .is_some_and(|route| password_change_route(parts.method.as_str(), route.as_str()));
            if !allowed {
                return Err(ApiError::PasswordChangeRequired);
            }
        }
        Ok(Self(principal))
    }
}

impl<S: Send + Sync> FromRequestParts<S> for CurrentUser {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        ready(Self::from_parts(parts))
    }
}

/// A signed-in instance admin: `401` without a session, `403` for anyone else.
/// Admin routes live under `/api/v1/admin/`, where the guard checks the same
/// again, so a handler that forgets this extractor is still closed.
#[derive(Debug, Clone)]
pub struct AdminUser(pub CurrentUser);

impl<S: Send + Sync> FromRequestParts<S> for AdminUser {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        ready(CurrentUser::from_parts(parts).and_then(|user| {
            if user.0.is_admin {
                Ok(Self(user))
            } else {
                Err(ApiError::Forbidden)
            }
        }))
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

#[cfg(test)]
mod tests {
    use axum::http::Request;
    use uuid::Uuid;

    use super::*;
    use crate::auth::AuthMethod;

    fn principal(admin: bool, must_change: bool) -> Principal {
        Principal {
            session_id: Uuid::nil(),
            user_id: Uuid::nil(),
            username: "u".to_owned(),
            is_admin: admin,
            must_change_password: must_change,
            auth_method: AuthMethod::Password,
            authenticated_at: time::OffsetDateTime::UNIX_EPOCH,
            looked_up_at: time::OffsetDateTime::UNIX_EPOCH,
        }
    }

    fn policy() -> Policy {
        Policy::new([("GET".to_owned(), "/api/v1/health".to_owned())])
    }

    fn code(result: Result<(), ApiError>) -> &'static str {
        result.err().map_or("ok", |error| error.code())
    }

    #[test]
    fn deny_by_default() {
        let policy = policy();
        let get = Method::GET;
        // A route nobody listed is closed without a principal.
        assert_eq!(
            code(policy.decide(&get, Some("/api/v1/new-thing"), None)),
            "unauthorized"
        );
        assert_eq!(
            code(policy.decide(&get, Some("/api/v1/health"), None)),
            "ok"
        );
        assert_eq!(
            code(policy.decide(&Method::HEAD, Some("/api/v1/health"), None)),
            "ok"
        );
        // Public is per method.
        assert_eq!(
            code(policy.decide(&Method::POST, Some("/api/v1/health"), None)),
            "unauthorized"
        );
        // No route: a 404 follows, no handler runs.
        assert_eq!(code(policy.decide(&get, None, None)), "ok");
    }

    #[test]
    fn admin_routes_need_an_admin() {
        let policy = policy();
        let route = Some("/api/v1/admin/anything");
        let user = principal(false, false);
        let admin = principal(true, false);
        assert_eq!(
            code(policy.decide(&Method::GET, route, None)),
            "unauthorized"
        );
        assert_eq!(
            code(policy.decide(&Method::GET, route, Some(&user))),
            "forbidden"
        );
        assert_eq!(code(policy.decide(&Method::GET, route, Some(&admin))), "ok");
        // The prefix, not a look-alike.
        assert_eq!(
            code(policy.decide(&Method::GET, Some("/api/v1/administrators"), Some(&user))),
            "ok"
        );
    }

    #[test]
    fn must_change_password_allows_only_the_listed_routes() {
        let policy = policy();
        let pending = principal(true, true);
        let p = Some(&pending);
        assert_eq!(
            code(policy.decide(&Method::POST, Some("/api/v1/auth/logout"), p)),
            "ok"
        );
        assert_eq!(
            code(policy.decide(&Method::POST, Some("/api/v1/me/password"), p)),
            "ok"
        );
        assert_eq!(
            code(policy.decide(&Method::GET, Some("/api/v1/me"), p)),
            "password_change_required"
        );
        assert_eq!(
            code(policy.decide(&Method::GET, Some("/api/v1/admin/audit-log"), p)),
            "password_change_required"
        );
        // Public routes stay public.
        assert_eq!(
            code(policy.decide(&Method::GET, Some("/api/v1/health"), p)),
            "ok"
        );
    }

    /// The request parts as the guard leaves them: maybe a principal.
    fn parts(principal: Option<Principal>) -> Parts {
        let (mut parts, ()) = Request::get("/api/v1/admin/thing")
            .body(())
            .unwrap()
            .into_parts();
        if let Some(principal) = principal {
            parts.extensions.insert(principal);
        }
        parts
    }

    async fn admin_code(principal: Option<Principal>) -> &'static str {
        AdminUser::from_request_parts(&mut parts(principal), &())
            .await
            .err()
            .map_or("ok", |error| error.code())
    }

    #[tokio::test]
    async fn admin_user_refuses_anonymous_callers_and_non_admins() {
        assert_eq!(admin_code(None).await, "unauthorized");
        assert_eq!(ApiError::Unauthorized.status().as_u16(), 401);
        assert_eq!(admin_code(Some(principal(false, false))).await, "forbidden");
        assert_eq!(ApiError::Forbidden.status().as_u16(), 403);
        assert_eq!(admin_code(Some(principal(true, false))).await, "ok");
        // An admin who must change the password is no admin yet.
        assert_eq!(
            admin_code(Some(principal(true, true))).await,
            "password_change_required"
        );
    }

    #[tokio::test]
    async fn current_user_needs_a_session() {
        let user = CurrentUser::from_request_parts(&mut parts(None), &()).await;
        assert_eq!(user.err().map(|e| e.code()), Some("unauthorized"));
        let user = CurrentUser::from_request_parts(&mut parts(Some(principal(false, false))), &())
            .await
            .unwrap();
        assert_eq!(user.id(), Uuid::nil());
    }
}
