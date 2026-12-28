//! Authorization: the one place that decides who may call what.
//!
//! - Every `/api/v1` route is in one of three routers (`api::public`,
//!   `api::authenticated`, `api::admin` under `/api/v1/admin/`). The public one
//!   is a short, explicit list.
//! - [`guard`], a layer on the whole API, resolves the client address, applies
//!   the network rate limit before any database work, looks up the session,
//!   applies the general rate limit and then [`Policy::decide`]: anything not in
//!   the public list without a session is refused (401), anything but
//!   [`PASSWORD_CHANGE_ROUTES`] for a session that must change its password
//!   (403 `password_change_required`), anything but
//!   [`SECOND_FACTOR_SETUP_ROUTES`] for a password account that must still set
//!   up its second factor (403 `second_factor_required`), and anything under
//!   `/api/v1/admin/` for non-admins (403). A route added without thinking
//!   about access is therefore closed, not open. A cookie that leads to no live
//!   session is removed in the response.
//! - A session waiting for its TOTP code (`totp_pending`) is no principal: it
//!   is refused everywhere but on public routes and [`PENDING_SESSION_ROUTES`]
//!   (the code step and sign-out); the guard hands it to those handlers as
//!   [`PendingSession`].
//! - Handlers get access through extractor types, so the check is also in the
//!   function signature: [`CurrentUser`], [`AdminUser`], and [`StepUp`] for
//!   routes that need a fresh sign-in (step-up: the password, and the second
//!   factor if the account has one, or a new sign-in at the identity
//!   provider, within the last 10 minutes; else 403
//!   `step_up_required`, which the app answers with its sign-in dialog).
//!   Domain queries take the owner from [`CurrentUser::id`], never from the
//!   request (R-49); domain data is scoped by [`CurrentInventory`], whose
//!   [`InventoryId`] only the session's own lookup can give.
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
    auth::{self, Lookup, PendingSession, Principal, throttle::Requester},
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

/// What a password account that must still set up its second factor may call
/// (forced set-up): its account, the set-up with the step-up it needs, the
/// password change and sign-out.
pub const SECOND_FACTOR_SETUP_ROUTES: &[(&str, &str)] = &[
    ("GET", "/api/v1/me"),
    ("POST", "/api/v1/me/password"),
    ("POST", "/api/v1/auth/logout"),
    ("POST", "/api/v1/me/step-up"),
    ("GET", "/api/v1/me/totp"),
    ("POST", "/api/v1/me/totp/setup"),
    ("POST", "/api/v1/me/totp/confirm"),
];

/// What a session waiting for its TOTP code may call besides the public
/// routes: the code step, and sign-out ("Back" ends the password step).
pub const PENDING_SESSION_ROUTES: &[(&str, &str)] = &[
    ("POST", "/api/v1/auth/totp"),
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
        if principal.must_set_up_second_factor
            && !listed(SECOND_FACTOR_SETUP_ROUTES, method.as_str(), route)
        {
            return Err(ApiError::SecondFactorRequired);
        }
        if route.starts_with(ADMIN_PREFIX) && !principal.is_admin {
            return Err(ApiError::Forbidden);
        }
        Ok(())
    }
}

fn listed(list: &[(&str, &str)], method: &str, route: &str) -> bool {
    list.iter().any(|(m, p)| *m == method && *p == route)
}

fn password_change_route(method: &str, route: &str) -> bool {
    listed(PASSWORD_CHANGE_ROUTES, method, route)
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
    let client = ClientIp::resolve(
        &request,
        &state.config.trusted_proxies,
        state.config.public_origin.is_unencrypted(),
    );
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
    let lookup = match cookie.read(request.headers()) {
        None => Lookup::None,
        Some(token) => match auth::lookup(state, &token.hash()).await {
            Ok(lookup) => lookup,
            Err(error) => return error.into_response(),
        },
    };
    let stale_cookie = matches!(lookup, Lookup::None) && cookie.present(request.headers());
    let (principal, pending) = match lookup {
        Lookup::Active(principal) => (Some(principal), None),
        Lookup::Pending(pending) => (None, Some(pending)),
        Lookup::None => (None, None),
    };

    let requester = match (&principal, &pending) {
        (Some(principal), _) => Requester::Session(principal.session_id),
        (None, Some(pending)) => Requester::Session(pending.session_id),
        (None, None) => Requester::Network(client.network()),
    };
    let pending_allowed = pending.is_some()
        && route
            .as_deref()
            .is_some_and(|route| listed(PENDING_SESSION_ROUTES, request.method().as_str(), route));
    let decision = limiters.check_general(requester).and_then(|()| {
        if pending_allowed {
            return Ok(());
        }
        guard
            .policy
            .decide(request.method(), route.as_deref(), principal.as_ref())
    });
    let mut response = match decision {
        Ok(()) => {
            if let Some(principal) = principal {
                request.extensions_mut().insert(principal);
            }
            // Acts for nobody: only the code step and sign-out read it.
            if let Some(pending) = pending.filter(|_| pending_allowed) {
                request.extensions_mut().insert(pending);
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
        // The guard enforces these already; checked again so an extractor never
        // hands out a principal that may only change its password or set up
        // its second factor.
        let route = parts
            .extensions
            .get::<MatchedPath>()
            .map(MatchedPath::as_str);
        let allowed = |list| route.is_some_and(|route| listed(list, parts.method.as_str(), route));
        if principal.must_change_password && !allowed(PASSWORD_CHANGE_ROUTES) {
            return Err(ApiError::PasswordChangeRequired);
        }
        if principal.must_set_up_second_factor && !allowed(SECOND_FACTOR_SETUP_ROUTES) {
            return Err(ApiError::SecondFactorRequired);
        }
        Ok(Self(principal))
    }
}

/// The ID of an inventory, as the session's own lookup found it: the scope
/// of every domain query (`WHERE inventory_id = $scope`), and the inventory
/// that field encryption binds a value to (`crypto::Place::inventory`).
///
/// Only the session lookup makes one ([`Self::from_session`]); there is no
/// conversion from a bare [`uuid::Uuid`], so a domain query cannot be scoped by
/// an ID from the request. Get it through [`CurrentInventory`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InventoryId(uuid::Uuid);

impl InventoryId {
    /// Only for [`crate::auth::lookup`]: the inventory of the session's
    /// account, joined in the session query.
    pub(crate) fn from_session(id: uuid::Uuid) -> Self {
        Self(id)
    }

    /// For binding into a query.
    #[must_use]
    pub fn get(self) -> uuid::Uuid {
        self.0
    }

    /// For `crypto::Place::inventory`.
    #[must_use]
    pub fn bytes(self) -> [u8; 16] {
        self.0.into_bytes()
    }
}

/// A signed-in user and their inventory: the extractor of every domain
/// route. It has the checks of [`CurrentUser`] and gives the inventory of the
/// session's account only. An account without an inventory (the invariant
/// "one per user" broken) gets `500`, never someone else's data.
///
/// Another inventory's row answers `404`, exactly like an unknown ID: the
/// queries filter by [`Self::id`].
#[derive(Debug, Clone)]
pub struct CurrentInventory {
    pub user: CurrentUser,
    id: InventoryId,
}

impl CurrentInventory {
    #[must_use]
    pub fn id(&self) -> InventoryId {
        self.id
    }

    fn from_parts(parts: &Parts) -> Result<Self, ApiError> {
        let user = CurrentUser::from_parts(parts)?;
        let id = user
            .0
            .inventory
            .ok_or_else(|| ApiError::Internal("account without an inventory".into()))?;
        Ok(Self { user, id })
    }
}

impl<S: Send + Sync> FromRequestParts<S> for CurrentInventory {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        ready(Self::from_parts(parts))
    }
}

/// A signed-in user who proved who they are within the last 10 minutes
/// (step-up): the password, and the second factor if the account has one, at
/// the sign-in or at `POST /api/v1/me/step-up`. Else `403 step_up_required`;
/// the app then shows its sign-in dialog and repeats the request.
///
/// Put it into the signature of every route that a stolen session must not
/// reach on its own (`concept/security-and-privacy.md` 4.1): changing sign-in
/// methods and sign-in settings, later exports, imports, revealing all serial
/// numbers, the recovery kit, deleting. With [`AdminUser`] take both:
/// `(admin: AdminUser, _fresh: StepUp)`.
///
/// Single sign-on renews the same time through the provider
/// (`POST /api/v1/me/oidc/step-up`: a new sign-in there with `max_age=0`), and
/// a sign-in through the provider sets it to the provider's `auth_time`; this
/// check is the same for both.
#[derive(Debug, Clone)]
pub struct StepUp(pub CurrentUser);

impl StepUp {
    fn from_parts(parts: &Parts) -> Result<Self, ApiError> {
        let user = CurrentUser::from_parts(parts)?;
        if user.0.recently_authenticated() {
            Ok(Self(user))
        } else {
            Err(ApiError::StepUpRequired)
        }
    }
}

impl<S: Send + Sync> FromRequestParts<S> for StepUp {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        ready(Self::from_parts(parts))
    }
}

/// The password step waiting for its code. Only the guard puts it into a
/// request, and only on [`PENDING_SESSION_ROUTES`]. Without one: `401`, or
/// `409 already_signed_in` for a session that is signed in already.
impl<S: Send + Sync> FromRequestParts<S> for PendingSession {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        ready(match parts.extensions.get::<Self>() {
            Some(pending) => Ok(*pending),
            None if parts.extensions.get::<Principal>().is_some() => {
                Err(ApiError::Conflict("already_signed_in"))
            }
            None => Err(ApiError::Unauthorized),
        })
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
            must_set_up_second_factor: false,
            has_second_factor: false,
            auth_method: AuthMethod::Password,
            authenticated_at: time::OffsetDateTime::UNIX_EPOCH,
            looked_up_at: time::OffsetDateTime::UNIX_EPOCH,
            inventory: Some(InventoryId::from_session(Uuid::max())),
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

    #[test]
    fn a_missing_second_factor_allows_only_the_set_up() {
        let policy = policy();
        let mut user = principal(true, false);
        user.must_set_up_second_factor = true;
        let p = Some(&user);
        for (method, route) in SECOND_FACTOR_SETUP_ROUTES {
            let method = Method::from_bytes(method.as_bytes()).unwrap();
            assert_eq!(
                code(policy.decide(&method, Some(route), p)),
                "ok",
                "{route}"
            );
        }
        assert_eq!(
            code(policy.decide(&Method::GET, Some("/api/v1/me/sessions"), p)),
            "second_factor_required"
        );
        assert_eq!(
            code(policy.decide(&Method::PUT, Some("/api/v1/admin/instance"), p)),
            "second_factor_required"
        );
        // The password change comes first.
        user.must_change_password = true;
        assert_eq!(
            code(policy.decide(&Method::GET, Some("/api/v1/me/totp"), Some(&user))),
            "password_change_required"
        );
    }

    #[test]
    fn step_up_is_fresh_for_ten_minutes() {
        let mut user = principal(false, false);
        user.looked_up_at =
            user.authenticated_at + time::Duration::minutes(10) - time::Duration::seconds(1);
        assert!(user.recently_authenticated());
        user.looked_up_at = user.authenticated_at + time::Duration::minutes(10);
        assert!(!user.recently_authenticated());
    }

    #[tokio::test]
    async fn step_up_refuses_a_stale_sign_in() {
        let mut fresh = principal(false, false);
        fresh.looked_up_at = fresh.authenticated_at + time::Duration::minutes(3);
        let ok = StepUp::from_request_parts(&mut parts(Some(fresh)), &()).await;
        assert!(ok.is_ok());
        let mut stale = principal(false, false);
        stale.looked_up_at = stale.authenticated_at + time::Duration::minutes(11);
        let refused = StepUp::from_request_parts(&mut parts(Some(stale)), &()).await;
        assert_eq!(refused.err().map(|e| e.code()), Some("step_up_required"));
        let anonymous = StepUp::from_request_parts(&mut parts(None), &()).await;
        assert_eq!(anonymous.err().map(|e| e.code()), Some("unauthorized"));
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

    #[tokio::test]
    async fn current_inventory_is_the_sessions_own_and_closed_without_one() {
        let anonymous = CurrentInventory::from_request_parts(&mut parts(None), &()).await;
        assert_eq!(anonymous.err().map(|e| e.code()), Some("unauthorized"));
        let found =
            CurrentInventory::from_request_parts(&mut parts(Some(principal(false, false))), &())
                .await
                .unwrap();
        assert_eq!(found.id().get(), Uuid::max());
        assert_eq!(found.id().bytes(), [0xff; 16]);
        let mut without = principal(false, false);
        without.inventory = None;
        let refused = CurrentInventory::from_request_parts(&mut parts(Some(without)), &()).await;
        assert_eq!(refused.err().map(|e| e.code()), Some("internal"));
        // The checks of `CurrentUser` come first.
        let refused =
            CurrentInventory::from_request_parts(&mut parts(Some(principal(false, true))), &())
                .await;
        assert_eq!(
            refused.err().map(|e| e.code()),
            Some("password_change_required")
        );
    }
}
