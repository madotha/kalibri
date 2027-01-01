//! The JSON API under `/api/v1`, one file per resource.
//!
//! Routes are registered with `utoipa`, so the router and the `OpenAPI` document
//! (`backend/openapi.json`, written by `./dev openapi`) come from the same code.
//! Every route is in exactly one of three routers, see [`crate::access`].

use std::sync::Arc;

use axum::{Router, extract::DefaultBodyLimit, middleware};
use utoipa::{OpenApi, openapi};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    access::{self, API_PREFIX, GuardState, Policy},
    csrf,
    error::ApiError,
    web::AppState,
};

mod admin;
pub mod ammo;
pub mod ammo_boxes;
pub mod audit;
mod auth_routes;
pub mod events;
pub mod export;
pub mod extract;
mod health;
pub mod import;
mod inventories;
mod invitations;
pub mod items;
pub mod lists;
pub mod me;
pub mod mounts;
mod oidc;
pub mod overview;
pub mod places;
pub mod range_sessions;
pub mod recovery_kit;
pub mod statistics;
pub mod totp;
pub mod trash;
mod users;

/// JSON bodies are small; anything bigger is refused.
const BODY_LIMIT: usize = 64 * 1024;

#[derive(OpenApi)]
#[openapi(
    // Path parameters do not register their types by themselves.
    components(schemas(
        lists::ListName,
        crate::db::items::StatusFilter,
        crate::db::ammo::StockFilter
    )),
    info(
        title = "Kalibri API",
        // The API version, not the app's: a public document must not tell
        // attackers which release runs.
        version = "1",
        description = "JSON API of Kalibri. Errors are `application/problem+json` with a stable `code`. \
            Browsers authenticate with the session cookie; state-changing requests must be same-origin \
            and `application/json`.",
        license(name = "AGPL-3.0-or-later", identifier = "AGPL-3.0-or-later"),
    ),
    tags(
        (name = "instance", description = "Public information about this instance"),
        (name = "auth", description = "Sign-in (password, its second step, single sign-on) and sign-out"),
        (name = "me", description = "The signed-in user's account, password, second factor, single sign-on, step-up, sessions and audit log"),
        (name = "inventory", description = "The signed-in user's inventory, the scope of all domain data, and the overview of it"),
        (name = "items", description = "Items of the inventory (weapons, blades, tools, accessories): list with totals, details, the sensitive fields of one item, disposal, the trash"),
        (name = "ammo", description = "Ammunition of the inventory: products with their stock, purchases of N boxes with consecutive numbers, boxes oldest first, the ledger of movements, the stock count, the stock per calibre"),
        (name = "export", description = "The inventory as files to keep (a step-up first; every export is audited): CSV or XLSX of the items, the ammunition boxes, the movements and the shooting sessions, one JSON file of everything"),
        (name = "import", description = "A spreadsheet (XLSX or CSV) into the inventory (a step-up first; audited): upload kept in memory for the session, preview that writes nothing, commit as one batch, undo of a batch"),
        (name = "sessions", description = "Shooting sessions (Schiessen) of the inventory: lines with a weapon (own, borrowed or foreign) and ammunition (from the stock or foreign), booked out of the boxes oldest first or as chosen, in one transaction; the trash gives the rounds back"),
        (name = "events", description = "Events (Anlässe) of the inventory: participants, sessions with a participant per line (made under `sessions` with `event_id`), the preparation amount per weapon used, cost lines, prices typed for one event, and the settlement calculated from them; final with a snapshot, reopen, \"bezahlt\""),
        (name = "trash", description = "Items, ammunition boxes, shooting sessions and events in the trash (30 days), and deleting them for good (a step-up first; audited)"),
        (name = "lists", description = "The lists of the inventory: categories, subcategories, manufacturers, vendors, calibres, places, facilities"),
        (name = "invitations", description = "The invitation page: checking and accepting an invitation link (public)"),
        (name = "admin", description = "Instance administration (instance admins only): settings, users, invitations, the recovery kit, the audit log"),
    )
)]
struct ApiDoc;

/// Routes anyone may call. Keep this list short; `tests/server/access.rs`
/// compares it with a fixed list. Single sign-on needs three: what the sign-in
/// page offers, the start of a sign-in through the provider, and the
/// provider's redirect back (which carries no session cookie). The invitation
/// page needs three: the token in the body is the credential; strictly rate
/// limited, and every token without an open invitation gets one answer.
fn public() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(health::health))
        .routes(routes!(auth_routes::options))
        .routes(routes!(auth_routes::login))
        .routes(routes!(oidc::start))
        .routes(routes!(oidc::callback))
        .routes(routes!(invitations::check))
        .routes(routes!(invitations::accept))
        .routes(routes!(invitations::accept_with_provider))
}

/// Routes for any signed-in user. Each handler takes [`access::CurrentUser`]
/// (or [`access::StepUp`]; a domain route [`access::CurrentInventory`]); the
/// guard refuses callers without a session even when one does not. Two
/// exceptions take the session as it is: the code step of a sign-in
/// (`auth_routes::login_totp`, only for a session waiting for its code, see
/// `access::PENDING_SESSION_ROUTES`) and sign-out (either kind).
fn authenticated() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(auth_routes::login_totp))
        .routes(routes!(auth_routes::logout))
        .routes(routes!(me::me))
        .routes(routes!(me::change_password))
        .routes(routes!(me::step_up))
        .routes(routes!(totp::status))
        .routes(routes!(totp::setup))
        .routes(routes!(totp::confirm))
        .routes(routes!(totp::disable))
        .routes(routes!(totp::renew_recovery_codes))
        .routes(routes!(oidc::status))
        .routes(routes!(oidc::start_link))
        .routes(routes!(oidc::start_step_up))
        .routes(routes!(oidc::unlink))
        .routes(routes!(me::sessions))
        .routes(routes!(me::end_other_sessions))
        .routes(routes!(me::revoke_session))
        .routes(routes!(audit::own))
        .routes(routes!(inventories::current))
        .routes(routes!(inventories::get))
        .routes(routes!(overview::get))
        .routes(routes!(statistics::get))
        .routes(routes!(trash::list, trash::empty))
        .routes(routes!(trash::delete_item))
        .routes(routes!(trash::delete_box))
        .routes(routes!(trash::delete_session))
        .routes(routes!(trash::delete_event))
        .routes(routes!(lists::all))
        .routes(routes!(lists::create_category))
        .routes(routes!(lists::update_category))
        .routes(routes!(lists::create_subcategory))
        .routes(routes!(lists::update_subcategory))
        .routes(routes!(lists::create_manufacturer))
        .routes(routes!(lists::update_manufacturer))
        .routes(routes!(lists::create_vendor))
        .routes(routes!(lists::update_vendor))
        .routes(routes!(lists::create_calibre))
        .routes(routes!(lists::update_calibre))
        .routes(routes!(places::create_place))
        .routes(routes!(places::update_place))
        .routes(routes!(places::create_facility))
        .routes(routes!(places::update_facility))
        .routes(routes!(lists::delete))
        .routes(routes!(lists::merge))
        .routes(routes!(items::list, items::create))
        .routes(routes!(items::trash_list))
        .routes(routes!(items::serial_search))
        .routes(routes!(items::get, items::update, items::trash))
        .routes(routes!(items::sensitive))
        .routes(routes!(items::usage))
        .routes(routes!(items::dispose, items::undo_disposal))
        .routes(routes!(items::restore))
        .routes(routes!(mounts::accessories))
        .routes(routes!(mounts::mount, mounts::unmount))
        .routes(routes!(ammo::list, ammo::create))
        .routes(routes!(ammo::get, ammo::update, ammo::delete))
        .routes(routes!(ammo::merge))
        .routes(routes!(ammo::defects))
        .routes(routes!(ammo::stock))
        .routes(routes!(ammo_boxes::stock_count))
        .routes(routes!(ammo_boxes::create_purchase))
        .routes(routes!(ammo_boxes::get_purchase))
        .routes(routes!(ammo_boxes::list_boxes))
        .routes(routes!(
            ammo_boxes::get_box,
            ammo_boxes::update_box,
            ammo_boxes::trash_box
        ))
        .routes(routes!(ammo_boxes::restore_box))
        .routes(routes!(ammo_boxes::book))
        .routes(routes!(range_sessions::list, range_sessions::create))
        .routes(routes!(range_sessions::trash_list))
        .routes(routes!(
            range_sessions::get,
            range_sessions::update,
            range_sessions::trash
        ))
        .routes(routes!(range_sessions::restore))
        .routes(routes!(events::list, events::create))
        .routes(routes!(events::participant_names))
        .routes(routes!(events::get, events::update, events::trash))
        .routes(routes!(events::restore))
        .routes(routes!(events::finalise))
        .routes(routes!(events::reopen))
        .routes(routes!(events::set_paid))
        .routes(routes!(export::export_items))
        .routes(routes!(export::export_boxes))
        .routes(routes!(export::export_movements))
        .routes(routes!(export::export_sessions))
        .routes(routes!(export::export_all))
        .merge(import_upload())
        .routes(routes!(import::discard))
        .routes(routes!(import::preview))
        .routes(routes!(import::commit))
        .routes(routes!(import::batches))
        .routes(routes!(import::undo))
}

/// The upload of an import, the one route with a body above [`BODY_LIMIT`] (an
/// `authenticated` route; the inner limit replaces the outer one for it).
fn import_upload() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(import::upload))
        .layer(DefaultBodyLimit::max(import::UPLOAD_BODY_LIMIT))
}

/// Routes for instance admins, all under `/admin`; handlers take
/// [`access::AdminUser`].
fn admin() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(
            admin::instance_settings,
            admin::update_instance_settings
        ))
        .routes(routes!(admin::update_second_factor))
        .routes(routes!(admin::update_password_login))
        .routes(routes!(admin::complete_setup))
        .routes(routes!(recovery_kit::get_status, recovery_kit::create))
        .routes(routes!(recovery_kit::confirm))
        .routes(routes!(invitations::create, invitations::list))
        .routes(routes!(invitations::revoke))
        .routes(routes!(users::list))
        .routes(routes!(users::set_disabled))
        .routes(routes!(users::set_admin))
        .routes(routes!(users::reset_password))
        .routes(routes!(users::reset_totp))
        .routes(routes!(audit::instance))
}

/// (method, full route template) of every operation in a document.
fn operations(doc: &openapi::OpenApi) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (path, item) in &doc.paths.paths {
        let methods = [
            ("GET", item.get.is_some()),
            ("POST", item.post.is_some()),
            ("PUT", item.put.is_some()),
            ("PATCH", item.patch.is_some()),
            ("DELETE", item.delete.is_some()),
            // Anything else would be missed by the access tests: refuse to build.
            (
                "other",
                item.head.is_some() || item.options.is_some() || item.trace.is_some(),
            ),
        ];
        for (method, present) in methods {
            assert!(
                !(present && method == "other"),
                "unsupported method on {path}"
            );
            if present {
                found.push((method.to_owned(), format!("{API_PREFIX}{path}")));
            }
        }
    }
    found
}

/// The access policy: the public list comes from the `public` router itself.
#[must_use]
pub fn policy() -> Policy {
    Policy::new(operations(&public().into_openapi()))
}

/// The `OpenAPI` document of the whole API.
#[must_use]
pub fn openapi() -> openapi::OpenApi {
    OpenApiRouter::<AppState>::with_openapi(ApiDoc::openapi())
        .nest(API_PREFIX, routes_without_layers())
        .into_openapi()
}

/// The document as committed in `backend/openapi.json` (pretty, newline at the end).
#[must_use]
pub fn openapi_json_text() -> String {
    let mut text = openapi()
        .to_pretty_json()
        .expect("the API document serialises");
    text.push('\n');
    text
}

fn routes_without_layers() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .merge(public())
        .merge(authenticated())
        .nest("/admin", admin())
}

/// All `/api/v1` routes. Every request first passes the cross-site check, then
/// the access guard (client IP, rate limits, session, decision).
pub fn router(state: &AppState) -> Router<AppState> {
    let guard = GuardState {
        app: state.clone(),
        policy: Arc::new(policy()),
    };
    let (router, _) = routes_without_layers().split_for_parts();
    router
        .method_not_allowed_fallback(method_not_allowed)
        .fallback(not_found)
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(middleware::from_fn_with_state(guard, access::guard))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            csrf::middleware,
        ))
}

pub async fn not_found() -> ApiError {
    ApiError::NotFound
}

async fn method_not_allowed() -> ApiError {
    ApiError::MethodNotAllowed
}

#[cfg(test)]
mod tests {
    /// The gate against a stale API document (`./dev test`, `./dev ci`). Read at
    /// run time, so a regenerated document needs no rebuild.
    #[test]
    fn the_committed_api_document_is_current() {
        let committed =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../openapi.json"))
                .expect("backend/openapi.json");
        assert!(
            committed == super::openapi_json_text(),
            "backend/openapi.json is out of date; run ./dev openapi and commit the result"
        );
    }
}
