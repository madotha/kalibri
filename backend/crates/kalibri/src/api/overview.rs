//! `GET /overview` (M1.14, `concept/flows.md` 9 "Overview", R-04, R-09): what the start page
//! shows of the inventory in one answer: counts and values of the items, the stock per
//! calibre with its value and low-stock marks, the open tasks, and what is in the trash.
//!
//! - [`CurrentInventory`] only; every number is of the session's inventory.
//! - No class A value, and no name of an item: counts and sums. Values follow the rules of the
//!   item totals (own, active items with a paid price) and of the stock (`calc::cost_of_rounds`
//!   from 0 per box with a price). Like every API answer it is `no-store`; the service worker
//!   never keeps it (`frontend/src/lib/pwa/cache-rules.ts`).
//! - Open tasks of M1: accessories on no weapon (M1.7), boxes with rounds left and without a
//!   price, calibres below their threshold, and a closed data key. Tasks of the instance (the
//!   recovery kit, the backup key on the server) are an admin's, from `GET
//!   /admin/recovery-kit`. Items "zu ergänzen" (weapons an import of usage rows created, M2.7)
//!   are counted; unallocated rounds, open drafts and open settlements come with M2.8 and M3.

use axum::{Json, extract::State};
use serde::Serialize;
use utoipa::ToSchema;

use crate::{
    access::CurrentInventory,
    api::{
        ammo::{CalibreStock, stock_of},
        items::{ItemTotals, totals},
        recovery_kit::data_key_available,
    },
    db::{
        self,
        items::{ItemFilter, ItemStatus, Ownership, Selection, StatusFilter},
        lists::ItemKind,
    },
    error::{ApiError, ProblemDoc},
    web::AppState,
};

/// How many own, active items there are of one kind.
#[derive(Debug, Serialize, ToSchema)]
pub struct KindCount {
    pub kind: ItemKind,
    pub count: i64,
}

/// The items of the whole inventory.
#[derive(Debug, Serialize, ToSchema)]
pub struct ItemsOverview {
    /// As the totals of `GET /items?status=all`: own, active items with their paid prices;
    /// borrowed and disposed ones counted apart.
    pub totals: ItemTotals,
    /// Own, active items per kind of their Art, in the order of the kinds; kinds without an
    /// item are left out.
    pub kinds: Vec<KindCount>,
}

/// The ammunition of the inventory.
#[derive(Debug, Serialize, ToSchema)]
pub struct AmmoOverview {
    /// Rounds left in all boxes.
    pub rounds: i64,
    /// Boxes with rounds left.
    pub boxes: i64,
    /// The value of the rounds left, of the boxes with a price.
    pub value_rappen: i64,
    /// As `GET /ammo/stock`: calibres with stock or a threshold.
    pub calibres: Vec<CalibreStock>,
}

/// The open tasks of the inventory.
#[derive(Debug, Serialize, ToSchema)]
pub struct Tasks {
    /// "Zubehör zuordnen": active accessories on no weapon.
    pub unassigned_accessories: i64,
    /// "Zu ergänzen": weapons an import created from usage rows, not saved since (M2.7).
    pub items_to_complete: i64,
    /// Boxes with rounds left and without a price: not in any value.
    pub boxes_without_price: i64,
    /// Calibres with fewer rounds than their threshold.
    pub low_stock_calibres: i64,
    /// `false`: the server's key file does not open the data key (after a restore without it);
    /// the sensitive fields cannot be read or written until an admin runs `kalibri admin
    /// recover-data-key`.
    pub data_key_available: bool,
}

/// How many rows the trash holds that can still be restored.
#[derive(Debug, Serialize, ToSchema)]
pub struct TrashCount {
    pub items: i64,
    pub boxes: i64,
    pub sessions: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Overview {
    pub items: ItemsOverview,
    pub ammo: AmmoOverview,
    /// Paid prices of the own, active items plus the value of the ammunition.
    pub value_rappen: i64,
    pub tasks: Tasks,
    pub trash: TrashCount,
}

const KINDS: [ItemKind; 5] = [
    ItemKind::Shooting,
    ItemKind::Blade,
    ItemKind::Tool,
    ItemKind::Accessory,
    ItemKind::Other,
];

fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// `GET /overview`: the start page's numbers.
#[utoipa::path(
    get,
    path = "/overview",
    operation_id = "get_overview",
    tag = "inventory",
    responses(
        (status = 200, description = "Counts, values, stock per calibre, open tasks and the trash of the inventory; no class A value, no item names", body = Overview),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn get(
    State(state): State<AppState>,
    inventory: CurrentInventory,
) -> Result<Json<Overview>, ApiError> {
    let scope = inventory.id();
    let filter = ItemFilter {
        status: Some(StatusFilter::All),
        ..ItemFilter::default()
    };
    let selection = Selection {
        filter: Some(&filter),
        ..Selection::default()
    };
    let mut tx = state.pool.begin().await?;
    let items = db::items::select(&mut *tx, scope, &selection).await?;
    let unassigned_accessories = db::mounts::unassigned_count(&mut *tx, scope).await?;
    let stock = stock_of(&mut tx, scope).await?;
    let trash = db::trash::counts(&mut tx, scope).await?;
    tx.commit().await?;

    let own_active = |kind: ItemKind| {
        items
            .iter()
            .filter(|item| {
                item.kind == kind
                    && item.ownership == Ownership::Own
                    && item.status == ItemStatus::Active
            })
            .count()
    };
    let kinds = KINDS
        .into_iter()
        .map(|kind| KindCount {
            kind,
            count: count(own_active(kind)),
        })
        .filter(|kind| kind.count > 0)
        .collect();
    let totals = totals(&items)?;
    let calibres = stock.calibres;
    let ammo_value =
        kalibri_calc::total(&calibres.iter().map(|c| c.value_rappen).collect::<Vec<_>>())
            .map_err(ApiError::internal)?;
    let value_rappen =
        kalibri_calc::total(&[totals.paid_rappen, ammo_value]).map_err(ApiError::internal)?;
    let tasks = Tasks {
        unassigned_accessories,
        items_to_complete: count(items.iter().filter(|item| item.to_complete).count()),
        boxes_without_price: calibres.iter().map(|c| c.boxes_without_price).sum(),
        low_stock_calibres: count(calibres.iter().filter(|c| c.low).count()),
        data_key_available: data_key_available(&state).await?,
    };
    Ok(Json(Overview {
        items: ItemsOverview { totals, kinds },
        ammo: AmmoOverview {
            rounds: calibres.iter().map(|c| c.rounds).sum(),
            boxes: calibres.iter().map(|c| c.boxes).sum(),
            value_rappen: ammo_value,
            calibres,
        },
        value_rappen,
        tasks,
        trash: TrashCount {
            items: trash.items,
            boxes: trash.boxes,
            sessions: trash.sessions,
        },
    }))
}
