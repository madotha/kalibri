# Data model

Entities, fields, relations and rules. Names are the English ones of the glossary in [README.md](README.md). The
column lists are complete enough to write migrations from; types follow PostgreSQL.

## 1. Conventions

| Topic | Rule |
|---|---|
| Keys | `id uuid` (UUIDv7) on every table; no serial integers in URLs |
| Ownership | Every domain row carries `inventory_id`; every query filters by it (section 2) |
| Money | Whole Rappen in `bigint`, columns end in `_rappen`; never floating point. CHF only; there is no currency field |
| Price per round | Never stored. It is `price_rappen / rounds_initial` of the box, an exact fraction; shown with 3 decimals |
| Rounding | A cost is rounded to whole Rappen once, per line; parts of a line are split by largest remainder so that they add up to the line (section 7). Nothing is rounded to 5 Rappen |
| Counts | Shots and rounds are `integer`, 0 or more |
| Quantities | Hours and similar: `numeric(9,3)` |
| Dates | `date` for purchases and sessions (no time of day anywhere); `timestamptz` for technical times |
| Text | Trimmed; no control or invisible format characters; length limits on every field |
| Encrypted fields | Columns end in `_enc` (`bytea`); see [security-and-privacy.md](security-and-privacy.md) 3. Never part of a list response, never searchable in SQL |
| Soft delete | `deleted_at`; rows in the trash are hidden everywhere, restorable for 30 days, then deleted for good |
| Concurrency | `version integer` on editable rows; an update names the version it read, a mismatch is a `409` |
| Lists the user extends | Categories, subcategories, manufacturers, vendors, calibres, places: rows per inventory, seeded at creation, renamable, mergeable; a row in use cannot be deleted, only merged or hidden |
| Units | Bullet weight in grains with grams shown (1 gr = 0.0648 g); lengths as text inside the calibre name; no unit conversion elsewhere |

## 2. Accounts, inventory and master data

Taken over from Gefuel: `users`, `sessions` (sign-in sessions; `state` `active` or `totp_pending`,
`authenticated_at` for the step-up; `users.last_active_at` for the admin list, M0.13), `totp_credentials` (one per user, the secret sealed, the last used step,
wrong codes in a row), `totp_recovery_codes` (hashes, `used_at`),
`auth_identities` (linked OIDC identities: issuer and subject, a display label), `login_flows` (OIDC sign-ins
under way, 10 minutes), `invitations` (single-use links: only the token's hash, a note for admins, the creator, expiry, accepted or revoked; M0.13), `instance_settings` (`password_login` for break-glass), without what only Gefuel needs (currencies, default
vehicle); a new instance speaks German (`instance_settings.default_language`) and requires a second factor
(`instance_settings.require_second_factor`). `audit_log` has the shape of
section 8. A column that belongs to a later step is added by that step's migration.

```
user 1 ── 1 inventory ──< items, ammo_types, ammo_boxes, purchases, range_sessions, events, lists …
```

| Table | Fields | Rules |
|---|---|---|
| `inventories` | `owner_id` → users (unique), `name` (1 to 100 characters; at first the account's display name), `settings jsonb` (an object; last used values of later steps), `lists_seeded_at` (when the starting values of the lists were written) | Created with the account; exactly one per user. A trigger on `users` makes it in the same statement as the account, whichever path makes it; the migration of M1.2 made one for every account from before. Deleting an account does not delete its inventory by itself (`ON DELETE RESTRICT`): the account deletion deletes the inventory first, on purpose (section 9). Later tables reference it as `inventory_id` → inventories. *Why a table: every domain row hangs on one ID that the access layer checks, and a second account on the instance is isolated without further work.* Built in M1.2 |
| `categories` | `scope` (`item` or `ammo`), `name`, `name_key`, `kind` (items only: `shooting`, `blade`, `tool`, `accessory`, `other`), `reusable` (ammo only), `sort`, `hidden` | The Art. `kind` decides behaviour: only `shooting` items appear in sessions and have a round count; only `accessory` items can be assigned to a weapon. `scope` and `kind` are fixed once made. Unique `name_key` per inventory and scope. Seeds, items: Schusswaffe, Messer, Werkzeug, Zubehör, Sonstiges. Seeds, ammo: Pistolenpatrone, Gewehrpatrone, Schrotpatrone, Flintenlaufgeschoss, Kleinkaliber, Luftdruck, Armbrustbolzen (reusable), Pfeil (reusable) |
| `subcategories` | `category_id`, `name`, `name_key`, `sort`, `hidden` | The Unterklasse. Unique `name_key` per category; the category is one of the same inventory (composite foreign key). Seeds: Pistole, Revolver, Gewehr, Flinte, Armbrust, Armbrustpistole; Fixed Blade, Taschenmesser, Schwert; Multitool; Schalldämpfer, Zielfernrohr, Rotpunkt, Magazin, Lampe, Holster |
| `manufacturers` | `name`, `name_key` (lower case, letters and digits only; "×" counts as "x"), `hidden` | Unique `name_key` per inventory; used for items and as ammunition brand. The import matches by `name_key`, so "GLOCK" and "Glock" are one |
| `vendors` | `name`, `name_key`, `kind` (`shop`, `club`, `person`, `other`), `url` (`http` or `https` only), `note`, `hidden` | The Kaufort; unique `name_key` |
| `calibres` | `name` (shown), `name_key`, `low_stock_rounds` (optional), `note`, `hidden` | Seeded with the common ones; the user adds any text (e.g. "20 Zoll"). The threshold is set by the user, 1 to 1,000,000 rounds, and empty at first (7.4) |
| `calibre_aliases` | `calibre_id`, `alias`, `alias_key` | Unique `alias_key` per inventory, and names and aliases share one set of keys (checked by the app under a lock on the inventory). "9mm Para", "9mm Luger", "9mm Para/Luger", "9x19" all point to one calibre. Part of the calibre: deleted with it |
| `calibre_accepts` | `chamber_calibre_id`, `ammo_calibre_id` | 12/76 accepts 12/70 and 12/67.5; .357 Magnum accepts .38 Special. Seeded for the common cases, editable. Used for sorting and a hint only. The chamber's list is part of the chamber; a calibre another one accepts is in use |
| `places` | `name`, `name_key`, `note`, `hidden` | The Ort. Unique `name_key` per inventory. Not seeded: places are the user's own |
| `facilities` | `place_id`, `name`, `name_key`, `rate_rappen` (optional, per hour), `note`, `hidden` | The Anlage. Unique `name_key` per place; the place is fixed once made and is one of the same inventory (composite foreign key). The rate is 0 to 2^53 − 1 Rappen and pre-fills the range rent of an event |

The lists (built in M1.3; places and facilities in M2.1, `api/places.rs`):

- Every row has `inventory_id` → inventories `ON DELETE CASCADE` (the lists are part of the inventory; the guard
  against losing one by accident is `RESTRICT` on its owner) and, except aliases and accepted calibres, a `version`.
- References between lists, and from later tables such as items, are `(…_id, inventory_id)` foreign keys without a
  delete action: a row in use cannot be deleted (`409 in_use`).
- Starting values are written at the first use of the lists, once, in the owner's language then (else the
  instance's). Deleted ones do not come back.
- Merge: the source goes, everything that referred to it refers to the target. Categories only of the same `scope`
  and `kind`; their subcategories move, equal names become one. Subcategories only within one category. Calibres:
  aliases move, the source's name becomes an alias, accepted calibres move on both sides, threshold and remark fill
  gaps of the target. Places: their facilities move, equal names become one, and the remark fills a gap of the
  target. Facilities only within one place; the rate and remark fill gaps of the one that stays.
- The full export (JSON) holds places and facilities with the other lists.
- The forms of sessions (M2.3) and events (M3.3) pick them with `frontend/src/lib/lists/PlacePicker.svelte`: place,
  then a facility of that place, each creatable from the picker. A new session starts with the last one's place and
  facility.

There is no table of persons: participants are names inside an event (section 6).

## 3. Items

One table for weapons, blades, tools and accessories (R-01, R-16 to R-20, R-52).

| Field | Type | Notes |
|---|---|---|
| `category_id`, `subcategory_id` | → categories, subcategories | Category required, subcategory optional |
| `manufacturer_id` | → manufacturers | Optional |
| `model` | text | Required |
| `description` | text | "Beschreibung/Bemerkung" |
| `label` | text | Optional own short code (e.g. `W-012`), unique per inventory when set |
| `quantity` | integer, default 1 | For things without a serial number ("3x Magazin") |
| `serial_number_enc`, `serial_bidx` | bytea | Encrypted; `serial_bidx` is a keyed hash for exact match (duplicate hint, import). Not unique |
| `ownership` | `own` (default), `borrowed` | `borrowed` = Leihwaffe (R-52) |
| `lender_enc` | bytea, optional | Who lent it; only for `borrowed` |
| `list_price_rappen`, `paid_price_rappen` | bigint, optional | Katalogpreis and paid price (R-03) |
| `purchase_date` | date, optional | For a borrowed item: since when |
| `vendor_id`, `purchase_url`, `article_no` | optional | The URL is stored as text and opened only on a tap; `http` and `https` only |
| `purchase_id` | → purchases, optional | When bought together with other things |
| `condition` | `new`, `used` | |
| `notes_enc` | bytea | Private notes; encrypted |
| `round_count_start` | integer, default 0 | Known shots before the app (R-56) |
| `history_unknown` | boolean, default false | "Vorgeschichte unbekannt": the count is shown as "N Schuss seit Erfassung (Vorgeschichte unbekannt)" |
| `prep_rate_rappen` | bigint, optional | Default amount for "Material bereitstellen / Reinigung" when the weapon is used at an event (R-53) |
| `status` | `active`, `disposed`, default `active` | |
| `to_complete` | boolean, default false | "Zu ergänzen": made by an import from a usage row (M2.7); cleared by the first save of the item; an open task |
| `disposal_kind`, `disposal_date`, `disposal_price_rappen`, `disposal_buyer_enc`, `disposal_note_enc` | | Kinds: `sold`, `given`, `returned` (a borrowed item goes back), `handed_in`, `destroyed`, `lost`, `stolen`. Set together with `status = disposed` (R-41) |

There is no storage-place field and no document or permit field (decided, see the decision log).

`item_calibres` (`item_id`, `calibre_id`, `is_primary`): a weapon can have several calibres (conversion kit,
exchangeable barrel). For `kind = shooting` and `accessory`.

`mounts` (`accessory_item_id`, `host_item_id`, `mounted_on date`, `removed_on date` optional, `note`), R-05:
- the accessory has `kind = accessory`, the host `kind = shooting`, both in the same inventory;
- at most one open mount per accessory (partial unique index on `accessory_item_id where removed_on is null`);
- `removed_on >= mounted_on`; assigning an accessory to another weapon closes the open mount on that date and
  opens a new one; disposing an item closes its open mounts;
- `mounted_on` defaults to today, or to the purchase date when the accessory is recorded together with its weapon.

Built in M1.7 (`mounts`, `api/mounts.rs`):
- `note` is optional, up to 200 characters. A mount also has `ended_by_disposal_of` (the item whose disposal ended
  it) and `created_at`. The database holds the composite references to both items, `removed_on >= mounted_on` and
  the one open mount per accessory; the kinds are held by the app under the inventory's lock, which every write of
  items takes. A new mount starts no earlier than the accessory's last one ended: its periods do not overlap.
- Only an active accessory goes on an active weapon. A change names the weapon the page showed (`from_host_id`, or
  `host_id` when removing); if it is elsewhere by now, `409 mount_changed`. Assigning and removing raise no item
  `version`.
- A disposal ends the item's open mounts on the disposal date, or on their start if that is later; a change of the
  disposal date moves those ends. Accessories named in the request (`accessory_ids`) are disposed of with the
  weapon: same kind, date, buyer and remark, no price; `returned` only for borrowed ones. Undoing a disposal reopens
  the mounts a disposal ended where both items are active and the accessory was not assigned since; accessories that
  went along are undone one by one.
- The trash keeps mounts: while the accessory or the weapon is in it, the assignment does not show (the accessory
  counts as free), and restoring brings it back. Assigning such an accessory elsewhere ends the hidden one then.
  Deleted for good, an item takes its mounts with it.
- An item with mounts, also ended ones, keeps a category of the same `kind`.
- Value as configured (`GET /items/{id}/accessories`): paid price of the weapon and of the accessories assigned
  now, own ones only (a borrowed item is in no value), with the count of own ones without a price. Quantity does
  not multiply, as in the list totals.
- Open task "Zubehör zuordnen": active accessories, own or borrowed, without a showing mount
  (`unassigned_accessories` of `GET /items`, whatever its filter; `?unassigned=true` lists them).

Derived per item: round count = `round_count_start` + sum of `shots` of its session lines; last used; shots per
year; value as configured = own paid price + paid price of the accessories assigned now.

Built in M4.2 (accessory history; computed when read, the rule for the day in the view `mounted_lines`):
- An accessory has no session lines. The lines of the weapon it was on count for it, when the session's date is in a
  period of the assignment. It has no starting value: a `round_count_start` stored on an accessory is not counted,
  and "Vorgeschichte unbekannt" does not apply.
- A period counts from `mounted_on` to `removed_on`, both days included. A day that two periods of one accessory
  cover (it moved that day) belongs to the one that started last: no shot counts twice, and a period that ends the
  day it began counts nothing once another one follows that day.
- An open period has no end: like the weapon's count it takes every session from its first day, also one dated
  after today. A disposal ends the period on its date, which counts.
- Sessions in the trash count for nothing. A period whose weapon or accessory is in the trash neither shows nor
  counts (the assignment counts as none, as in M1.7); restoring brings it back.
- Several accessories on one weapon each count all its shots; the quantity of an accessory does not divide them.
- `GET /api/v1/items/{id}/usage` answers for a weapon and an accessory, with `periods` (the other item, dates,
  remark, shots), newest first. The item's `round_count`, `rounds_approximate` and `last_used` are the same
  numbers.

Built in M2.5 (computed when read, never stored; no migration):
- A session line counts when its session is not in the trash, whatever it books: stock, foreign ammunition and
  imported history alike. A line with a foreign weapon counts for no item.
- "Last used" is the date of the newest such session that names the item, also with 0 shots.
- The item (list and detail) carries `round_count`, `rounds_approximate` (a counted line is "ungefähr") and
  `last_used`. `GET /api/v1/items/{id}/usage` adds `round_count_start`, `history_unknown`, `shots_recorded`, the
  shots per year and month (only months with a session) and the sessions with their shots, newest first. An item in
  the trash or of another inventory answers `404`.
- With `history_unknown` the page's count is `shots_recorded`; a starting value is named apart. The list sorts by
  the known `round_count`.

Rules:
- A disposed item stays readable with its history, is hidden from pickers and counted separately in totals.
- A borrowed item behaves like an own one in sessions (it is in the picker, books ammunition, counts rounds). It is
  left out of every count and value total of the inventory and shown in its own group "Leihwaffen".
- An item with session lines cannot be deleted for good while those lines exist; the trash says why.
- Deleting is for mistakes; leaving the inventory is disposal.
- Changing the Art of an item to one of another `kind` is allowed while nothing depends on the old kind (no session
  lines for leaving `shooting`, no mounts for leaving `accessory`).

Built in M1.5 (`items`, `item_calibres`, the API under `/api/v1/items`; the column `purchase_id` came with purchases
in M1.8, the items API does not set it yet,
`mounts` came with M1.7):
- Limits: model 100 characters, description 2000, label 30, article number 100, URL 500, quantity 1 to 1 000 000,
  up to 10 calibres; serial number 100, notes 2000, lender and buyer 100, disposal remark 1000. Prices and the
  preparation amount 0 to 2^53 − 1 Rappen. Line breaks only in description, notes and the disposal remark.
- The first of `calibre_ids` is the primary one. A subcategory must belong to the category (foreign key on
  `(subcategory_id, category_id)`, `ON UPDATE CASCADE` so a merge of categories moves it along); calibres only for
  `kind = shooting` or `accessory`.
- `label` is unique per inventory in any case, also against items in the trash. `lender_enc` only for `borrowed`;
  making an item `own` clears it. `returned` only for a borrowed item, which then cannot become `own`.
- The database holds the disposal together: `status = disposed` exactly when `disposal_kind` and `disposal_date`
  are set; the other disposal fields are empty while active. Undoing a disposal clears all of them.
- `updated_at` is set by the app on an edit (no trigger), so the data key rotation does not look like one.
- Merges of list entries (`api/lists.rs`) move the items that refer to them and raise their `version`; an item
  that has both calibres of a merge keeps one, primary if either was.
- The list answers the items and totals (7.4): `count` and `paid_rappen` of active own items,
  `without_paid_price`, and `borrowed` and `disposed` counted apart, all over the filter's items.

## 4. Ammunition

```
manufacturer ──< ammo_type >── calibre
                    │
purchase ──< ammo_box ──< ammo_movement >── session_line
```

### 4.1 `ammo_types` (Munitionssorte, the exact product)

| Field | Notes |
|---|---|
| `category_id` | The Art (scope `ammo`), required |
| `calibre_id`, `manufacturer_id` | Required |
| `name`, `name_key` | The Beschreibung, e.g. "Range & Training VM 124 gr"; `name_key` unique per (brand, calibre) |
| `bullet_weight_gr` (`numeric(6,1)`), `bullet_kind` | Optional (FMJ, HP, slug, shot size) |
| `next_box_no` | integer, default 1: the number the next box of this product gets |
| `default_rounds`, `default_price_rappen`, `default_vendor_id`, `article_no`, `url` | Pre-fill the next purchase; updated from the last one |
| `reusable` | Copied from the category, changeable (R-21) |
| `hidden` | No longer bought; hidden from the purchase picker |

### 4.2 The inventory number (R-08)

One sequence per product.

- A new box gets `next_box_no` of its product; a purchase of N boxes gets N consecutive numbers, in one
  transaction that locks the product row.
- `ammo_boxes.box_no` is unique per product: unique index on (`ammo_type_id`, `box_no`).
- The number is editable (it is written on the box by hand); within a product a number is never given twice and
  never reused, also not after a box is deleted. Typing a number at or above `next_box_no` moves `next_box_no`
  past it.
- Bolts and arrows are numbered like everything else.
- Imported boxes keep the number of the sheet, although those numbers were counted per brand and calibre: a
  product can therefore start with gaps (one load has #1, another #3). After the import each product continues
  after its own highest number.
- Import (M1.12, [flows.md](flows.md) 6): boxes without a number, and those the user renumbers to resolve a
  duplicate, get the numbers after the product's highest one, by purchase date; gaps are not filled. Undo of an
  import removes the products it created with their numbers; a number it gave in a product that was there before
  stays given.
- Two products can be merged (same product spelled twice) only when their box numbers do not collide; a collision
  is resolved first by renumbering one box.
- Shown as "Brand · calibre · product · #64".

### 4.3 `purchases`

`date`, `vendor_id`, `shipping_rappen` (optional), `note`. A purchase groups the boxes and items bought together.
It is optional for items and always present for boxes (a single box is a purchase with one line). Shipping is shown
with the purchase and is not spread over the boxes.

### 4.4 `ammo_boxes` (Schachtel)

| Field | Type | Notes |
|---|---|---|
| `ammo_type_id`, `box_no` | | See 4.2 |
| `purchase_id` | | Gives purchase date and vendor |
| `rounds_initial` | integer > 0 | Stück |
| `rounds_remaining` | integer | Kept by the booking code in the same transaction as the movement; `check (rounds_remaining between 0 and rounds_initial)` |
| `price_rappen` | bigint, optional | Price of the box; empty = unknown (R-24). When the user types a price per round, the box price is that price × `rounds_initial`, rounded to Rappen |
| `lot_no`, `article_no`, `url`, `note` | optional | Article number and link default from the product |
| `opened_on`, `emptied_on` | date | Set by the first movement and by the one that empties the box |

Derived: `rounds_used = rounds_initial - rounds_remaining` (Verschleiss); state `sealed` (nothing used), `open`,
`empty`; age from the purchase date.

Order "oldest first": open boxes before sealed ones of the same product (a started box is finished first), then
purchase date, then `box_no`, then `id`.

### 4.5 `ammo_movements` (the ledger)

| Field | Notes |
|---|---|
| `box_id` | |
| `rounds` | Signed: negative takes out, positive puts back |
| `reason` | `opening` (used before the app, from the import or typed with a new box), `session`, `adjustment` (stock count), `given` (given away or sold), `defective`, `lost` |
| `session_line_id` | Set for `session`; such movements are created and removed only by saving the session |
| `date`, `note` | For `defective` the note is the cause ("Ursache"); empty: unknown. The product page lists it (5.4) |

Defective rounds of a session are not a `defective` movement: they are part of the line's `consumed` and leave the
box with its `session` movements (5.2, 5.4).

Invariant, checked by a test on every booking path: `rounds_remaining = rounds_initial + sum(rounds)`.
Movements are never edited; a correction is a new movement, except those of a session, which are replaced when the
session is edited.

### 4.6 Built in M1.8

Tables `ammo_types`, `ammo_box_numbers`, `purchases`, `ammo_boxes`, `ammo_movements`; the API under
`/api/v1/ammo` (`api/ammo.rs`, `api/ammo_boxes.rs`, `db/ammo.rs`).

- The database holds the ledger: one function (`ammo_box_from_ledger`) sets `rounds_remaining`, `opened_on` and
  `emptied_on` from the movements before every write of a box, and every movement added or removed recomputes its
  box; a value written by hand is overwritten. `check (rounds_remaining between 0 and rounds_initial)` refuses a
  movement, or a smaller box, that would leave fewer than none or more than the box holds; a trigger refuses any
  change of a movement. `opened_on` is the first movement's date while something is used, `emptied_on` the last
  one's while the box is empty. All bookings in the code go through `db::ammo::book`, which locks the box and
  refuses the same before the database does (`422 out_of_box`). A test checks the invariant for the whole database
  after every booking path.
- The database holds the numbering: `ammo_box_numbers` (`ammo_type_id`, `box_no`) records every number a product
  has given, and a box refers to its record. A trigger records the number of every new box, renumbered box and box
  that a merge moves (refused when the product gave it before, also to a box deleted for good since) and moves
  `next_box_no` past it; `next_box_no` never goes down, and a record goes only with its product. A purchase holds
  the rows of its products (`FOR UPDATE`, in the order of their IDs) and gives each line the next numbers in one
  statement, so parallel purchases wait for each other and a line's numbers have no gap. A typed number that the
  product gave already is `409 box_number_taken` with the box that has it (none if it was deleted for good).
- Movement reasons now: `opening`, `adjustment`, `given`, `defective`, `lost`. Only `adjustment` may be positive;
  `session` came with its column `session_line_id` in M2.2 (5.3), booked through the same path.
- Merging products (`POST /ammo/types/{id}/merge`): only of the same calibre (`409 merge_mismatch`); refused while
  a box of the product that goes has a number the other one gave (`409 box_number_taken`, every such number with
  the box that has it); otherwise its boxes move (with their purchases and movements, which hang on the boxes, and
  a new `version`), the numbers it gave stay given in the other product, its values fill gaps of the other one, and
  it is deleted. Merging brands or calibres (`api/lists.rs`) merges the products that become equal in the same way,
  and is refused as a whole on a collision. No audit entry, like the merges of the lists.
- A product: description 1 to 100 characters, unique per brand and calibre by its key (`422 name: taken`); bullet
  weight in tenths of a grain in the API (`bullet_weight_tenths_gr`, 1 to 99 999; stored as `numeric(6,1)`), bullet
  kind 50, article number 100, URL 500. `reusable` defaults to the category's. A product can be deleted only while
  it has no box, also none in the trash (`409 in_use`). A purchase sets the product's rounds per box, box price
  (the first box's, when known), vendor, article number and link for the next one, with a new `version`.
- A purchase: date (today if not named), vendor, shipping, remark (1000), 1 to 20 lines, 1 to 1000 boxes in all.
  A line: product, number of boxes, rounds per box (1 to 1 000 000), price per box, per round (thousandths of a
  franc) or for all boxes, or unknown; lot number, article number and link (the product's when not named) and
  remark for its boxes. The answer is the result screen: the purchase with its boxes and numbers.
- Boxes: number 1 to 999 999, remark 1000; the number, size, price and texts are changed with the `version`; the
  size not below what is used. The list is oldest first (per product open before sealed, then purchase date, then
  number; empty boxes last) and shows boxes with rounds left unless asked (`state=empty|all`). Trash as for items:
  `DELETE`, `POST …/restore` within 30 days, deleted for good (with its movements; its number stays given, and a
  purchase left without boxes and items goes) the next time a box goes to the trash.
- Stock count (`POST /ammo/types/{id}/stock-count`): per box what the page showed and what was counted; one
  `adjustment` per box that differs, all or nothing; `409 stock_changed` when a box changed since.
- Stock: per product in `GET /ammo/types` (rounds, boxes with rounds left, open ones), per box in `GET /ammo/boxes`,
  per calibre in `GET /ammo/stock` (rounds, boxes, value with `calc::cost_of_rounds` from 0, boxes without price,
  low stock).
- `items.purchase_id` exists (a foreign key to `purchases`); the items API does not set it yet.

### 4.7 Built in M1.12

The import of the box sheet writes `ammo_types`, `purchases`, `ammo_boxes` and `ammo_movements` (reason `opening`)
through the same rules: each box is inserted with its number, so the trigger of M1.8 records it and moves
`next_box_no`; the `opening` movement is booked through `db::ammo::book` with the batch's ID. The four tables and
`calibre_aliases` have `import_batch_id`; `import_rows.sheet_kind` takes `ammo`.

### 4.8 Built in M2.7

The import of usage rows writes `range_sessions` (with `history = true`) and their `session_lines` (with
`books_stock = false`, no movement, no box), the items of weapons the user creates (`to_complete = true`), and the
`places` and `facilities` of new Ort and Anlage values. `range_sessions`, `places` and `facilities` have
`import_batch_id`; `import_rows.sheet_kind` takes `sessions`.

## 5. Sessions

### 5.1 `range_sessions` (Schiessen)

`date`, `place_id`, `facility_id` (both optional), `note`, `event_id` (optional, section 6), `client_id` (UUID made
in the browser with the draft; makes saving idempotent, so a repeated or double "save" creates one session).
`history` (boolean, default false; M2.7): a session of the past from an import, whose lines never book stock, also
after an edit (no boxes can be chosen for them); `import_batch_id` names its batch.

No time, no duration, no kind of shooting, no results.

### 5.2 `session_lines`

| Field | Notes |
|---|---|
| `session_id`, `sort` | |
| `item_id` or `foreign_weapon` (text) | A weapon of the inventory (own or borrowed), or the text for a one-off foreign one (R-30). At most one of them; both empty is allowed (ammunition handed to someone, weapon unknown) |
| `ammo_type_id` or `foreign_ammo` (text) + `foreign_calibre_id` | Ammunition from the stock, or foreign ammunition as text (R-14). Exactly one of them |
| `shots` | integer ≥ 0. Counts for the weapon when `item_id` is set |
| `defective` | integer ≥ 0, default 0. Rounds that did not fire or could not be used (Versager, damaged): part of `consumed`, not of `shots`, so they cost like fired rounds but do not count for the weapon (5.4) |
| `defect_cause` | Text (200) or empty: why they failed; empty = "Ursache unbekannt". Only with `defective` > 0 |
| `consumed` | integer ≥ 0, at least `defective`. Rounds that leave the stock. Default = `shots` + `defective`; for reusable ammunition default `defective` and the user types what was lost or broken (R-21) |
| `approximate` | boolean (R-29) |
| `participant_id` | → event_participants; set on every line of a session of an event (the user's row when the form names nobody), empty outside events (6.1) |
| `books_stock` | boolean. `false` for foreign ammunition and for imported history (R-39) |
| `unallocated` | integer ≥ 0. Rounds that could not be taken from a box (stock too small). Shown as an open task until resolved |
| `foreign_price_rappen` | Optional price per line for foreign ammunition, used in a settlement; only with `foreign_ammo` |
| `note` | Remark; malfunctions of the weapon go here |

The combinations, all valid:

| Weapon | Ammunition | Effect |
|---|---|---|
| Own or borrowed item | Stock | Counts for the weapon, books stock |
| Own or borrowed item | Foreign | Counts for the weapon only |
| Foreign (text) | Stock | Books stock only (a friend shoots the user's ammunition in his own gun) |
| Foreign (text) | Foreign | A note with a number; allowed, useful in an event |

Booking rule for a line with `books_stock`: `consumed = -sum(movements.rounds) + unallocated`. The boxes are
chosen oldest first within the product (4.4) unless the user chose them. Editing or deleting a session reverses its
movements and books again, in one transaction.

### 5.3 Built in M2.2

Tables `range_sessions`, `session_lines`, `session_line_boxes`; `ammo_movements.session_line_id`; the API under
`/api/v1/range-sessions` (`api/range_sessions.rs`, `db/range_sessions.rs`). `event_id`, `participant_id` and
`foreign_price_rappen` came with events in M3.2 (6.1).

- A session: date (today if not named), place and facility (both optional; a facility belongs to the place, and
  the place follows from a facility named alone), remark (2000, line breaks), `client_id`, 1 to 200 lines. A line:
  a weapon of the inventory (`shooting` kind, own or borrowed; one in the trash only where the line had it
  already), a foreign weapon (100) or neither; a product or foreign ammunition (200) with an optional calibre;
  `shots` and `consumed` 0 to 1 000 000 (`consumed` from `calc::consumed` when not typed: the shots, 0 for
  reusable ammunition); `approximate`; remark (1000). `books_stock` is set for a product (an import of history
  sets it off, M2.7).
- Chosen boxes ("Schachteln wählen") are stored per line in `session_line_boxes` (box, rounds, order), apart from
  what was booked, so that a restore books them again. Their rounds add up to `consumed` (`422 boxes: sum`);
  each is a live box of the line's product.
- Booking: one `session` movement per line and box, dated with the session. `db::range_sessions::rebook`
  computes them with `calc::allocate` (7.5) from the boxes as the session sees them (what they hold plus what the
  session took before) and replaces all movements of the session through `db::ammo::book_all` in **one
  statement**: deleting first can overfill a box that a stock count corrected since, adding first can empty one
  below 0; the database checks the box after the statement, so only the result has to fit. A result that does
  not fit (a stock count corrected the box past what the session gives back) is `409 stock_changed`.
- Editing (`PUT`, with `version`): a line sent with its `id` keeps its boxes as far as they hold the rounds; more
  rounds come oldest first from the other boxes, and only what no box of the product holds is unallocated. For
  chosen boxes, what a box no longer holds (a later session emptied it) becomes unallocated. Lines left out are
  deleted after their movements.
- `client_id`: unique per inventory. A `POST` whose `client_id` saved a session before writes nothing and answers
  that session with `200` (the first answers `201`); writes hold the inventory's row, so a double tap waits and
  then finds the first.
- Trash: `DELETE` removes the session's movements at once (its rounds are back in the boxes) and keeps its lines
  and chosen boxes; `POST …/restore` within 30 days books it again: chosen lines as chosen, the others oldest
  first; what the stock no longer holds becomes unallocated, a restore is never refused for it. After 30 days it
  is deleted for good (lazily, when a session goes to the trash). Before that it can be deleted for good from the
  trash page (`DELETE /trash/sessions/{id}`, or emptying the trash: step-up, audited; M2.3).
- A box that a session took from cannot go to the trash (`409 used_in_sessions`); an item named by a line is not
  deleted for good while a line names it (`409 used_in_sessions`; emptying the trash deletes the trashed sessions
  first and leaves an item that another session names); an item with lines keeps a category
  of the `shooting` kind (`422 category_id: in_sessions`). Products, calibres, places and facilities named by
  sessions are in use (`409 in_use`) and their merges move the sessions (with a new `version`).
- Answers: a session with its lines, per line the boxes taken (number, rounds, cost) and for a chosen box the
  hint `older_box_id` (7.5); totals of shots, unallocated rounds and cost, and the lines with a box without price.
  The list gives per session the number of lines, shots and unallocated rounds, and the weapons and products its
  lines name (for "last used"). A box's ledger names the session
  of a `session` movement.
- The JSON export holds `range_sessions` and `session_lines` (with their chosen boxes), the trash included, and
  each movement's `session_line_id`.

### 5.4 Defective rounds (after M2.6)

- A line names its defective rounds (`defective`, 0 to 1 000 000) and optionally their cause (`defect_cause`, 1 to
  200 characters; `422 lines[i].defective: required` for a cause without them). They are part of `consumed`
  (`calc::consumed`, 7.5): booked with the line's `session` movements, no movement of their own, so they cost like
  fired rounds. They are not `shots`: the weapon's round count (section 3) and the session's shots leave them out.
- A typed `consumed` below `defective` is `422 lines[i].defective: too_large`; the shots and the defective rounds
  together above 1 000 000 are `invalid`. The database keeps `defective` between 0 and `consumed` and a cause only
  with defective rounds (migration `…_defective_rounds.sql`; existing lines have 0 and no cause).
- A line of foreign ammunition records them for information (its `consumed` includes them, nothing is booked).
- Editing, the trash and restoring book them like the rest of the line; merges of products keep them.
- `GET /ammo/types/{id}/defects`: the product's defective rounds, newest first, with their date, count and cause:
  lines of sessions not in the trash and `defective` movements of its boxes not in the trash (the movement's note is
  the cause). The product page shows the total and the latest 20, so a bad batch shows.
- The session and its list give the defective rounds of all lines (`defective`); the JSON export has both fields.

## 6. Events and settlement

```
event ──< event_participants
  │──< range_sessions ──< session_lines (participant_id)
  │──< event_prep_rates >── item
  └──< cost_lines ──< cost_shares >── event_participant
```

| Table | Fields | Rules |
|---|---|---|
| `events` | `name`, `date`, `place_id`, `facility_id`, `note`, `status` (`draft`, `final`), `prep_include_self` (boolean, default true), `finalised_at`, `snapshot` (jsonb, only while final), `client_id` | |
| `event_participants` | `event_id`, `name`, `name_key`, `is_self`, `paid_on` (optional), `sort` | Names typed per event, unique within the event by their key; the form completes from names of earlier events. Exactly one `is_self` (the user, without a name), created with the event |
| `event_prep_rates` | `event_id`, `item_id`, `rate_rappen` | One row per inventory weapon (own or borrowed) that has a line with shots in the event. Created with the weapon's `prep_rate_rappen` (or 0) when the weapon first appears, editable for the event, removed when the weapon has no line any more |
| `cost_lines` | `section` (`service`, `other`), `description`, `quantity numeric(9,3)`, `unit_price_rappen`, `total_rappen`, `split` (`by_shots`, `equal`, `direct`), `sort` | `total_rappen = round(quantity × unit_price_rappen)`; for `direct` the total is the sum of the typed amounts. `split` defaults to `by_shots` |
| `cost_shares` | `line_id`, `participant_id`, `included` (for `equal`), `amount_rappen` (for `direct`) | One row per participant for `equal` and `direct`; `event_id` in both keys, so line and participant are of the same event |
| `event_box_prices` | `event_id`, `box_id`, `price_rappen` | A price typed for one event (R-32, F-24); it counts instead of the box's price in that event only |
| `events.snapshot` | jsonb | Written when the event is finalised: every line, price, share and total as shown (B-08), and what it was calculated from (rounds per box and participant, the box's Stück, Verschleiss and Noch verfügbar, product names, prices, amounts per weapon, cost lines). Discarded when the event is reopened. (Planned as a table `settlement_snapshot`; a column lets the database keep "final ⇔ snapshot") |

The settlement has four sections:

| Section | Source |
|---|---|
| Munition | Calculated from the session lines of the event, grouped by box (for foreign ammunition by line). Per box it shows product, number, Stück, Verschleiss and Noch verfügbar, as in the old sheet (R-38) |
| Material bereitstellen / Reinigung | Calculated from `event_prep_rates`: one row per weapon used with its amount (R-53) |
| Dienstleistungen | `cost_lines` with section `service`: the range rent (hours × rate, pre-filled from the facility) and similar |
| Sonstiges | `cost_lines` with section `other` |

Rules:
- A final event and its sessions are read-only; reopening needs a confirmation and discards the snapshot.
- A final settlement is shown from the snapshot, so a later price correction of a box does not change it.
- The price of the ammunition is the purchase price of the box (F-24). A box without a price is flagged; the user
  types a price for the event (stored on the box if he wants) or accepts 0.
- A participant with no shots and no share stays in the event with a total of 0.
- A participant with lines cannot be removed; the lines are reassigned first.

### 6.1 Built in M3.2

Tables `events`, `event_participants`, `event_prep_rates`, `cost_lines`, `cost_shares`, `event_box_prices`;
`range_sessions.event_id`, `session_lines.participant_id` and `foreign_price_rappen` (migration `…_events.sql`); the
API under `/api/v1/events` (`api/events.rs`, `db/events.rs`).

- An event: name (100), date (today if not named), place and facility as for a session, remark (2000),
  "mich einbeziehen", `client_id` (a repeated `POST` answers the first event with `200`). `PUT` takes the whole
  editable event, with its `version`: the participants in their order (the user is the entry with `is_self`; left
  out, the user is put first; up to 50 with the user; names 50, unique by their key, `422 …name: taken`), the
  amounts of weapons that have a preparation row (the others keep theirs; a weapon without a row is
  `invalid`), the cost lines (50; description 200, quantity in thousandths up to 999 999.999, unit price; for
  `equal` one tick per participant, all when left out; for `direct` one amount per participant, in the order of the
  participants as saved) and the prices typed for the event (any box of the inventory). A participant left out that
  session lines name, also in the trash, is `409 participant_in_use`; one without lines goes with its shares and
  "bezahlt". `GET /events/participant-names`: the names of earlier events (not in the trash), each once by its key,
  the most recent first, at most 200.
- Sessions join an event when they are saved: `POST /range-sessions` with `event_id`. An edit may repeat it or leave
  it out; another event is `422 event_id: invalid`. Every line of such a session has a participant of that event
  (another event's: `invalid`; outside an event: `invalid`); left out, a line with its `id` keeps its participant
  and a new line is the user's. `foreign_price_rappen` is kept the same way when left out (0 and none settle
  alike). These sessions book stock and count for the weapons like any session (R-38): once.
- After every write of an event's session (save, edit, trash, restore), `event_prep_rates` follow the weapons used:
  a weapon of the inventory with a line with shots (more than 0) in a live session of the event gets a row with its
  `prep_rate_rappen` (or 0); a row whose weapon has no such line goes, with an amount typed for the event. The
  event gets a new `version`, so a settlement read before is stale.
- The settlement is calculated when read, with `calc::settle` only: participants in their order, boxes by calibre,
  brand, product and number; per line the participant (empty: the user), the shots, and the rounds of its `session`
  movements per box (foreign ammunition: its price). A box's price is the one typed for the event, else its own.
  Unallocated rounds have no box and so no cost: the settlement names them (`unallocated`) and is not complete.
  Numbers out of bounds give no settlement but `settlement_error` (`amount`, `rounds`, …).
- Final ("Abschliessen", `POST …/finalise` with the `version`): refused while the settlement is not complete (a line
  nobody carries, unallocated rounds; `409 settlement_incomplete`); boxes without price are accepted at 0. The
  calculated settlement is stored as `snapshot` and shown from it. A final event cannot be edited or put in the
  trash, and its sessions cannot be saved, edited, put in the trash or restored (`409 event_final`). Merges of lists
  still move what a final event and its sessions name (the snapshot holds product names as text).
  `POST …/reopen` discards the snapshot; the page confirms first; no step-up.
- "bezahlt" (`PUT …/participants/{participant_id}/paid`, with the event's `version`): ticked with a date (today if
  not named) or taken back, in both states, never for the user; it stays when the event is reopened. The list gives
  a final event's payers (participants other than the user with a total above 0) and those not yet ticked.
- Trash: only a draft without live sessions (`409 event_final`, `409 has_sessions`); its sessions in the trash stay
  with it and cannot be restored until it is (`409 event_in_trash`); a new session cannot name it. Restoring within
  30 days; after that, or from the trash page (`DELETE /trash/events/{id}`, emptying the trash: step-up, audited
  with the count of events), it is deleted for good together with its sessions still in the trash. `GET /trash` and
  the overview count events.
- Places and facilities named by an event are in use; their merges move the event (with a new `version`), like
  sessions. Deleting an inventory takes its events along.
- The pages (M3.3, [flows.md](flows.md) 4): the "Standmiete" is pre-filled by the page from the facility's rate
  (quantity 1, split by shots) when the event is created or such a facility is picked and there is no service line.
- Export (M3.4): the JSON holds the six tables of the events (without versions, `client_id` and name keys), the
  trash included, and `event_id`, `participant_id` and `foreign_price_rappen` on the sessions and their lines; the
  snapshot as stored. The sessions table names event and participant per line. No import reads either back into
  events.

## 7. Calculations

All in the `calc` crate (Rust) with the same test vectors for the TypeScript preview in the browser.

### 7.1 Cost of rounds from a box

The first `k` rounds of a box cost `first(k) = round_half_up(price_rappen × k / rounds_initial)`, in integers. `n`
rounds after `before` rounds of the box cost `first(before + n) − first(before)`, so parts that follow each other add
up to the box price exactly, however the box is cut.

`cost(box, n)`, used below, is the case `before = 0`: `first(n)`. Lines that are each counted from 0 can together
differ from the box price by their rounding (three single rounds of a box of 3 for 1.00 give 0.99).

The cost of a movement (a session's rounds, M2.2, **to be confirmed by the owner**) is counted by its place in
the box's ledger: `before` is what the movements before it took, in the order of the ledger (date, then booking),
held within the box (`calc::ledger_costs`, `testdata/calc/ledger-cost.json`); a movement that puts rounds back
costs 0. It is computed when read and never stored, so the parts of a box always add up to its price, and a price
typed later counts for every session. Deleting, editing or back-dating an earlier session moves the cost of each
later one by at most one Rappen per box (three single rounds of a box of 3 for 1.00 cost 0.33, 0.34, 0.33; without
the first, the second costs 0.33). An event's settlement counts from 0 (7.3) and is frozen when final.

Price per round and box price, where a price per round is whole thousandths of a franc (the 3 decimals shown):

| Value | Rule |
|---|---|
| Box price from a typed price per round | `round_half_up(per_round × rounds_initial / 10)` Rappen |
| Price per round shown for a box | `round_half_up(price_rappen × 10 / rounds_initial)`; from 10 rounds per box on it is the typed one again |
| Box prices from a total for all boxes of a line | the total split with equal weights (7.2), in the order of the box numbers |

### 7.2 Split by largest remainder

To split `total` Rappen by whole-number weights `w_i`: each part gets `floor(total × w_i / sum(w))`; the Rappen that
are left go one each to the parts with the largest remainder, ties to the earlier participant in the event's order.
The parts always add up to `total`; a weight of 0 gets 0. A weight sum of 0 is an error the form shows, also for a
total of 0.

Bounds, the same in server and browser: amounts 0 to 2^53 − 1 Rappen, counts and weights 0 to 2^31 − 1, a box holds
at least 1 round. Anything outside is refused, never cut off.

### 7.3 Settlement

"Shots of a participant" = the sum of `shots` of all lines of the event with that participant, foreign ammunition
included. Defective rounds (5.4) are not shots: they are part of the participant's `consumed`, so the participant
pays them as ammunition, but they carry no weight where a line is split by shots (built so in M3.1). Open: whether a
participant may hand the cost of a bad batch back to the owner of the ammunition (for now: no, they pay like the
rest; a later answer can add a line of type `direct` that credits it).

| Line | Total | Shares |
|---|---|---|
| Ammunition, per box | `cost(box, rounds consumed from it at the event)`, counted from 0 (7.1) | Split by each participant's `consumed` from that box (the rounds of the line's movements, defective ones included) |
| Ammunition, foreign | `foreign_price_rappen` of the line, or 0 | To the line's participant |
| Preparation | Sum of `event_prep_rates.rate_rappen` | Split by shots. With `prep_include_self` off, the user's weight is 0 and the others carry all of it. No line when the event has no amount row |
| Cost line, `by_shots` (default) | `round_half_up(quantity × unit price)`, the quantity in thousandths | Split by shots of all participants |
| Cost line, `equal` | same | Equal weights for the participants ticked as included |
| Cost line, `direct` | Sum of the amounts | Typed amounts |

Every split is the largest remainder of 7.2: the shares of a line add up to its total exactly, the Rappen left over
go to the largest remainders, ties to the earlier participant in the event's order. "Mich einbeziehen" changes the
preparation only (F-47 as defaulted); the user always carries his part of the rent and his own ammunition.

Subtotals per section (Munition, Material bereitstellen / Reinigung, Dienstleistungen, Sonstiges) and participant;
total per participant. Checksum per line and overall = sum of shares − total = 0. No rounding beyond whole Rappen.

Built in M3.1 as `calc::settle` (Rust) and `settle` in `frontend/src/lib/calc/settlement.ts`, both run
`testdata/calc/settlement.json`; participants and boxes are named by their place in the event's lists.

- Weights that add up to 0 (nobody with a weight shot, "mich einbeziehen" off and only the user shot, nobody
  ticked) are an error of that line only (`no_weight`), also for a total of 0 as in 7.2: its shares are 0, its
  checksum shows the amount nobody carries, the settlement is not complete, and the page asks for another split
  (flows 4). There is no silent fallback to another split. Everything else outside the bounds (a participant or box
  not in the event, more rounds from a box than it holds, negative amounts) refuses the whole settlement.
- A box without price costs 0 and is flagged (`without_price`) when the event took rounds from it; the user types a
  price for the event or accepts 0. A box the event took nothing from gives a row of 0.
- The ammunition is counted from 0 per box and event, not by the place of the event's movements in the box's ledger
  (O-20 is the cost of a session in the stock view): the event's total for a box then does not depend on other
  sessions, and it is frozen when final. The two may differ by a Rappen per box.
- Unallocated rounds of a line have no box and so no cost here; the event names them and is not complete until they
  are resolved (M3.2, 6.1).

Reference vector (the first entry of `testdata/calc/settlement.json`), built on an invented event with three
participants who shoot and a fourth, D, who does not. The numbers below were worked out by hand; the `calc` tests of
M3.1 confirm them to the Rappen in Rust and TypeScript.

| Box | Size, price | Rounds Self, B, C | Cost | Self | B | C |
|---|---|---|---|---|---|---|
| 1 | 20, 31.60 | 8, 8, 0 | 25.28 | 12.64 | 12.64 | 0.00 |
| 2 | 50, 12.50 | 10, 10, 10 | 7.50 | 2.50 | 2.50 | 2.50 |
| 3 | 50, 30.00 | 5, 5, 5 | 9.00 | 3.00 | 3.00 | 3.00 |
| 4 | 50, 25.00 | 5, 3, 2 | 5.00 | 2.50 | 1.50 | 1.00 |
| 5 | 50, 26.25 | 40, 10, 0 | 26.25 | 21.00 | 5.25 | 0.00 |
| 6 | 50, 26.25 | 0, 20, 20 | 21.00 | 0.00 | 10.50 | 10.50 |

| Part | Total | Self | B | C | D |
|---|---|---|---|---|---|
| Shots | 161 | 68 | 56 | 37 | 0 |
| Munition (six boxes) | 94.03 | 41.64 | 35.39 | 17.00 | 0.00 |
| Standmiete 1.5 h × 120.00, `equal` among Self, B, C | 180.00 | 60.00 | 60.00 | 60.00 | 0.00 |
| Preparation, 5 weapons × 15.00, self included | 75.00 | 31.68 | 26.09 | 17.23 | 0.00 |
| **Total** | **349.03** | **133.32** | **121.48** | **94.23** | **0.00** |

Variants in the same file:

| Variant | Self | B | C | D |
|---|---|---|---|---|
| Preparation 75.00 with "mich einbeziehen" off (weights 0 : 56 : 37 : 0) | 0.00 | 45.16 | 29.84 | 0.00 |
| Total with that | 101.64 | 140.55 | 106.84 | 0.00 |
| Standmiete 180.00 split `by_shots` instead | 76.02 | 62.61 | 41.37 | 0.00 |

The file also holds a participant with 0 shots ticked for an equal split, the lines that cannot be split, defective
rounds, single rounds of a box of 3, boxes without price, foreign ammunition, typed amounts, the rounding of
quantity × price, and every error.

The preparation of the old sheet (5 h × 15.00 by shots) has the same total and the same shares as the first table,
so the vector also checks against the old sheet; the sheet's own formula is off by one Rappen there (75.01),
which largest remainder avoids.

### 7.4 Stock and statistics

| Number | Definition |
|---|---|
| Stock per calibre | Sum of `rounds_remaining` of the boxes of all products with that calibre |
| Stock value | Sum of `cost(box, rounds_remaining)`; boxes without price are counted separately ("n boxes without price") |
| Low stock | Stock per calibre below `calibres.low_stock_rounds`, when set: at the minimum itself not yet. Counted per calibre of the product (accepted calibres are not added), boxes in the trash not at all |
| Inventory value | Sum of paid prices of active, own items; borrowed and disposed items are left out |
| Round count | Section 3 |
| Cost of a session | Sum of the cost of its movements by their place in the box (7.1); lines without price are named |
| Reach (M4.1) | Stock per calibre ÷ average consumption per month of the last 12 months (7.6) |

### 7.5 Allocation of a session (M2.2)

`calc::allocate` (`testdata/calc/allocation.json`), the same in the session form's preview
(`frontend/src/lib/calc/allocation.ts`):

- Lines with chosen boxes first, in their order: each box gives what was chosen, as far as it holds it; the rest is
  unallocated.
- Then the other lines, in their order: first the boxes the line took before (an edit), in that order; then the
  product's other boxes oldest first (4.4) as they are at that point: a box an earlier line of the session started
  counts as open and is finished first. What no box of the product holds is unallocated.
- What a box holds for the session is its rounds left plus what the session took from it before, at most its
  size.
- `consumed` (`testdata/calc/consumed.json`): the typed number, else the shots plus the defective rounds; for
  reusable ammunition the defective rounds. A typed number below the defective rounds is refused (`defective`), a
  sum above the largest count too (`rounds`).
- The hint for a chosen box (`calc::older_box`, `testdata/calc/older-box.json`): the first box of the product, oldest
  first, that holds rounds, is not chosen in the line and comes before it. It never blocks (F-3).

### 7.6 Statistics (M4.1)

`GET /api/v1/statistics` (`api/statistics.rs`, `db/statistics.rs`) answers the statistics page in one answer, computed
when read and never stored; the rules with a vector are in `calc` (`statistics.rs`): `testdata/calc/cost-per-shot.json`,
`purchase-price.json`, `reach.json`. Only the server computes them; the browser formats and draws.

| Number | Definition |
|---|---|
| Period | A calendar year, or the 12 months up to today (this month and the 11 before, from the 1st). "Today" is the browser's day, sent with the request (the server's UTC day if not sent), so the page and the window agree around midnight |
| Sessions counted | Live sessions dated in the period, all lines, also the lines of other participants at an event (the session's shots and cost, as on its page). Sessions in the trash count for nothing |
| Cost of a session | The one rule of 7.1 and 7.4 (O-20): its `session` movements by their place in the box's ledger, read through the same function as the session's page and the overview (`db::range_sessions::movement_costs`). `null` when it took from no box. "Unvollständig" when a movement's box has no price or rounds are unallocated. It is the cost of the stock used, not the user's share of an event's settlement |
| Stock shots | Shots of the lines that book stock (`books_stock`: a product of the stock, not imported history) |
| Cost per shot (**for the owner to confirm**) | `round_half_up(cost × 10 / stock shots)` thousandths of a franc (shown like a price per round, `CHF 0.297`), per session, per period; none without stock shots. Defective rounds are in the cost (they leave the box) and not among the shots, so a bad batch makes a shot dearer. Foreign ammunition (no cost outside an event's settlement) and imported history (no boxes) are left out on both sides. A box without price counts 0 and marks the number incomplete |
| Cost per month | Sum of the costs of the month's sessions (`calc::total`); incomplete when one of them is |
| Shots per calibre and month | Sum of `shots` of all lines (foreign ammunition and history included; defective rounds are no shots) per month of the session's date and calibre: the product's, or the one named for foreign ammunition; foreign ammunition without a calibre is "Kaliber unbekannt". One chart per calibre, all on one scale. Shots per weapon per year and month stay on the item page (5.4 of flows, M2.5) |
| Price per round over time | Per product, one point per purchase: the live boxes of the product in that purchase with a price, `round_half_up(Σ price × 10 / Σ rounds)` thousandths of a franc (`calc::purchase_price_per_round`; for boxes of one price the box's price per round of 7.1). All purchases, not only the period's; boxes without price do not count, a purchase without one has no point |
| Pace (**for the owner to confirm**) | Rounds of the inventory's products consumed (`consumed`: defective and unallocated rounds included) by the live sessions of the last 12 months up to today (from the day after the same day a year before), per calibre of the product, imported history included; foreign ammunition not (it never was in the stock). Average per month `round_half_up(consumed / 12)` |
| Reach (**for the owner to confirm**) | Stock per calibre (7.4) and the pace: `floor(stock × 12 / consumed)` whole months that the stock lasts at least; none when nothing was consumed ("kein Verbrauch in den letzten 12 Monaten"). Calibres with rounds left or consumed, the shortest reach first. Shown as "weniger als 1 Monat", "N Monate", from 24 months on "über N Jahre", "aufgebraucht" at 0 rounds; below 3 months it is marked (word and colour) |

Bounds: counts of a sum (shots of a year, the stock of a calibre) 0 to 2^53 − 1, the window 1 to 2^31 − 1 months;
amounts as in 7.2. No class A value and no name in the answer: IDs, dates, counts and amounts (the page names
calibres, products and places from the lists it loads anyway); `no-store` like every answer, never cached by the
service worker. Discreet mode hides the whole page.

## 8. Other tables

| Table | Fields | Notes |
|---|---|---|
| `import_batches` | `file_name`, `file_type` (`xlsx`, `csv`), `summary jsonb` (per sheet its name, kind and counts; the entries created per list), `created_at`, `undone_at` | Every row the import creates (`items`, `categories`, `subcategories`, `manufacturers`, `vendors`, `calibres`; from M1.12 also `calibre_aliases`, `ammo_types`, `purchases`, `ammo_boxes`, `ammo_movements`) carries `import_batch_id` (with `inventory_id` in the foreign key), so a batch can be undone; undo deletes them and keeps the batch with `undone_at` |
| `import_rows` | `batch_id`, `sheet_kind`, `fingerprint` (32 bytes, HMAC with the `index-v1` key), `occurrence` | One per imported row, for "schon importiert"; the key is (inventory, kind, fingerprint, occurrence), so a row that appears twice is recorded twice. Deleted with the undo of its batch |
| `audit_log` | `at`, `user_id`, `action`, `target` (text, `kind:id`), `ip`, `details jsonb` | Sign-ins, failed sign-ins, settings, exports, imports, revealing all serial numbers, key events. Never field contents. `ip`: the full client address for 30 days, then its /24 or /48 ([security-and-privacy.md](security-and-privacy.md) 9) |
| `login_failures` | `username_hash` (SHA-256 of the typed name), `client_network` (IPv4 address or IPv6 /64), `at` | Failed sign-ins for the pauses, kept one day; a row is reserved before the password is checked |
| `login_known_networks` | `user_id`, `network_hash`, `last_success_at` | Networks an account signed in from, as hashes, kept 90 days: exempt from the account-wide pause |
| `key_slots` | `kind` (`file`, `recovery`; primary key), `wrapped_key` (73 bytes: format byte, nonce, wrapped key, tag), `params` (JSON object, empty so far), `created_at`, `confirmed_at` (recovery only: when the admin confirmed the kit is stored) | The wrapped data key ([security-and-privacy.md](security-and-privacy.md) 3); one row per way to open it. Built in M1.1 |

No table stores files: there are no attachments.

## 9. Deleting

| What | How |
|---|---|
| An item, a box, a session, an event | Trash for 30 days, then gone for good. An event only as a draft without live sessions; it takes the sessions in the trash with it when it goes for good (6.1). A box with movements from sessions cannot go to the trash; it is emptied or adjusted instead. Deleted for good before (M1.14): one row or the whole trash, with a step-up, audited; only rows in the trash |
| A session in the trash | Its movements are reversed at once and booked again on restore; what the stock no longer holds becomes unallocated (5.3) |
| A list row in use (calibre, vendor, …) | Merge into another row or hide; not deletable |
| An account | An admin disables it; deleting it deletes its inventory after a confirmation with step-up; the user can export first. The database refuses to delete an account whose inventory is still there, so the inventory is deleted explicitly, in the same transaction (M1.2) |
| Everything of one user | "Delete my inventory" in the settings, with step-up and typing the inventory's name |
