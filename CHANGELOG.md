# Changelog

All notable changes to Kalibri are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/).

The version in `backend/Cargo.toml`, `frontend/package.json` and the top section of this file must agree
(`scripts/repo-check.sh` checks it). While a release is in preparation the version ends in `-dev` and the top
section is `[Unreleased]`; a release replaces `-dev` and renames that section to `[X.Y.Z] - date`.

## [Unreleased]

Events and settlements (milestone M3): an event with its participants, the shots per person, the preparation, rent
and other costs, and what each one owes, calculated to the Rappen, finalised, copied as text and ticked off as paid.
Statistics (M4.1; the entries marked so can be released on their own): cost per session and per shot, shots per
calibre and month, the price per round over time and the reach of the stock.
Accessory history (M4.2): which accessory was on which weapon when, and how many shots it has seen.
Wiki and demo (M4.4): the wiki covers installation shapes, VPN, backup, restore, update and privacy, with screenshots.
Security review (M4.3): every defence of the threat model has its test; your own log and your signed-in devices on
the security page; `./dev migrate-check` checks an update on a copy of your own dump.

### Added

- Security review (M4.3): start page → Sicherheit lists the devices you are signed in on, with "Abmelden" for one and
  "Alle anderen abmelden", and your own log (sign-ins, failed sign-ins, changes of your account, exports and imports),
  newest first with the address; admins also see the log of the instance (accounts and settings of everyone, never what
  others do with their inventory). In the API: `GET /api/v1/me/audit` and `GET /api/v1/admin/audit`.
- Security review (M4.3): `./dev migrate-check <dump> < key` restores one of your encrypted dumps into a throwaway
  database, starts this version on it and checks that the update keeps every row and rule, without printing a value
  (wiki: Updates). `./dev restore-check` runs it on its own dump.
- Security review (M4.3): tests for every defence of the threat model (concept: security-and-privacy 2.1): one API
  test tries every route of the inventory with a second user, the routes that ask for a fresh sign-in are a fixed
  list, every page the browser tests check has the title "Kalibri", a link is a link only with `http(s)`; the
  repository check wants `permissions: {}` in every workflow, every image from elsewhere by digest and
  `rel="noopener noreferrer"` on every new tab.
- Wiki and demo (M4.4): new wiki pages on the inventory, the ammunition and privacy; installation with HTTPS for a
  local name, access through a VPN and single sign-on; updating from older 0.x releases; screenshots of the demo data,
  taken with `./dev pictures`.
- Statistics (M4.1): a page (start page → Statistik) for the last 12 months or a year: cost per month, per session
  and per shot (defective rounds cost but are no shots; foreign ammunition and imported sessions have no cost),
  shots per calibre and month, the price per round of every purchase of a product, and how many months the stock of
  each calibre lasts at the pace of the last 12 months. The charts are drawn by the app; each has a description and
  its values as a table. Discreet mode hides the page. Wiki page on statistics.
- Accessory history (M4.2): the pages of a weapon and of an accessory list the past assignments with the shots in
  each; an accessory has its own round count since it was first assigned, with years, months and sessions
  ("Verwendung"). The day of a move counts for the new weapon.
- Accessory history (M4.2) in the API: `GET /api/v1/items/{id}/usage` answers for accessories and has `periods`;
  `round_count` and `last_used` of an accessory are those numbers.
- Statistics (M4.1) in the API: `GET /api/v1/statistics` (`year`, or the 12 months up to `today`), with the cost of a
  session by the same rule as its page; the cost per shot, the price per round of a purchase and the reach are
  calculations of their own with test vectors.

- Event pages (start page → Anlässe): participants, the shots per participant (a table on the computer, cards on the
  phone), preparation with "mich einbeziehen", rent and other costs, prices for boxes without one, the settlement
  with a preview while typing, "Abschliessen", "Text kopieren" and "bezahlt" per participant. Events are on the trash
  page and open ones among the tasks of the start page. Wiki page on events.
- Events (Anlässe) in the API: `/api/v1/events` with participants typed per
  event (completed from earlier events), sessions of the event with a participant per line (`event_id` and
  `participant_id` on `/api/v1/range-sessions`; they book stock and count for the weapons once, like any session),
  the preparation amount per weapon used (kept in step with the sessions, changeable per event), rent and other
  cost lines split by shots, equally or as typed amounts, a price per box typed for one event, and the settlement
  with the stock of each box. "Abschliessen" freezes the settlement (later price corrections do not change it) and
  makes the event and its sessions read-only until it is reopened; "bezahlt" per participant. Events go to the
  trash like sessions (only drafts without sessions); the trash and the overview count them.
- The calculation of an event's settlement (ammunition per box, preparation with and without "mich einbeziehen",
  cost lines by shots, equal or typed, subtotals, totals and checksum), in the server and the browser alike.
- Events in the full export (JSON): the events with their participants, preparation amounts, cost lines, shares,
  typed box prices and the frozen settlement of a finalised one, the trash included; sessions name their event and
  each line its participant and the price of foreign ammunition. The file cannot be imported; to move or restore an
  installation use the backup.

### Fixed

- Security review (M4.3): entries of the audit log are deleted after 400 days, as promised (the network of the address
  was already kept after 30 days); with every new entry and at each start.
- Security review (M4.3): the message for a closed data key, the command-line tools and the API document named "Mehr →
  Sicherheit"; the page is start page → Sicherheit ("Übersicht → Sicherheit").
- Event settlement on the phone: an amount no longer breaks in the middle of the number; the label beside it wraps
  instead. The same for the totals of the statistics.
- The tables of the computer (Schiessen, event): the label of a button such as "defekt" no longer breaks inside the
  word.
- Security review (M4.3): every action of the audit log now has to say whether it is about an account or an
  inventory, so a later one cannot show up in the admin's log by default. What admins see is unchanged.
- The wiki's trial restore says to give the copied dump and `secret_key` to the containers' users; without that they
  could not be read.

### Changed

- The export of the sessions (XLSX or CSV) has the columns "Anlass" and "Teilnehmer" at the end. The import ignores
  them: a file read back makes sessions, not events.

## [0.3.0] - 2026-12-31

Shooting (milestone M2): places and facilities, sessions that book their rounds out of the numbered boxes, a form
for the phone and a table for the computer, round counts and usage per weapon, low stock, defective rounds, import and
export of past sessions, and an overview with the last sessions, their cost and the rounds still to allocate.

### Added

- The overview shows the last five sessions with date, place, shots, defective rounds and cost ("unvollständig" when
  a box has no price or rounds are unallocated), and an open task for every session with rounds that no box could
  give, leading to its edit page, and for a new session that was started on this device and not saved. Discreet mode
  hides counts and money there too. In the API: `recent_sessions` and `unallocated_sessions` among the tasks of
  `GET /api/v1/overview`, and `to_complete` as a filter of `GET /api/v1/items`.
- Wiki page on shooting sessions: phone and computer (with the table's keys), defective rounds, too little stock,
  drafts, the trash.
- Import of the shooting history (start page → Import, the sheet "Schiessen (Verbrauch)", e.g. "Waffen
  Verbrauch"): the rows of one date, place and facility become one session. A new step "Waffen und Munition" asks
  for each weapon of the sheet whether it is one of yours (found by own label, serial number or maker and model),
  a new one (also as a borrowed weapon; marked "zu ergänzen" until saved once, an open task on the start page) or
  a foreign one, and matches the ammunition to a product or keeps it as foreign ammunition. Places and facilities
  are created like the other lists. **The import books no stock**: the boxes stay as the ammunition sheet says,
  also when such a session is edited later; the shots count for the weapons. Defective rounds, their cause,
  "ungefähr" and a remark on the session are read too. Undo removes the sessions again until one is edited.
- Export of the sessions (start page → Export → "Schiessen", XLSX or CSV): one row per line with weapon,
  ammunition, shots, place, facility, defective rounds and the boxes the rounds came from; the serial numbers only
  with the sensitive fields. The import reads the file back. In the API: `POST /api/v1/export/range-sessions`,
  `history` on sessions, `to_complete` on items, `items_to_complete` among the overview's tasks, and `weapons`,
  `ammo` in the import's plan and preview.
- Defective rounds: a line of a session takes how many rounds did not fire or could not be used ("Defekte
  Munition"), with an optional cause (empty: "Ursache unbekannt"). They leave the stock with the line and cost like
  fired rounds, but are no shots, so the weapon's round count leaves them out. On the desktop Alt+V shows the fields
  in the row. The session and its list show them, the full export (JSON) has them, and a product's page lists its
  defective rounds from sessions and from boxes ("defekt" on the box page, whose remark is now "Ursache"), so a bad
  batch shows. In the API: `defective` and `defect_cause` on session lines, `defective` on sessions, and
  `GET /api/v1/ammo/types/{id}/defects`.
- Low stock and fit: the mark "Wenig Bestand" on the start page and the stock view now has an icon and names the
  minimum; "Mindestbestand" under each calibre of the stock view opens that calibre to set it. When logging
  foreign ammunition, the calibres of the weapon come first, and a calibre that does not fit is pointed out, as
  for the products from the stock.
- How much a weapon was used, and when (the weapon's page, "Verwendung"): the round count with the shots from before
  the app, "seit Erfassung" when the history is unknown and "ca." when a line was entered as approximate; when it was
  last used; the shots per year and month; and its sessions, each a tap away. The list of items sorts by "Zuletzt
  benutzt" and "Schusszahl". In the API: `GET /api/v1/items/{id}/usage`, and `round_count`, `rounds_approximate` and
  `last_used` on each item.
- Places and facilities (start page → Listen → Orte): where you shoot, and the facilities inside a place (a hall, a
  300 m range, a clay stand), each with an optional rent per hour. Rename, hide, merge and delete them like the other
  lists; merging two places moves the facilities, and two of the same name become one. The full export (JSON) holds
  them, and the demo data brings invented ones.
- Logging shooting on the phone (start page → "Schiessen erfassen"): date, place and facility (the last ones are
  filled in), then a line per weapon and ammunition with the shots. The pickers show what fits the weapon and was
  used last first, with the stock; the form shows which boxes the rounds come from, lets you choose others (with a
  note when an older one has rounds left), and asks what to do when the stock does not suffice. "Wie letztes Mal"
  takes over weapons and ammunition of the last visit. The draft stays on the device until it is saved, also
  without a connection. A list of the sessions, each with its boxes and cost, to edit or move to the trash.
- Logging shooting on the computer: in a wide window the session form is a table for the keyboard. Type the date as
  "26.12.", then a row per weapon and ammunition: a few letters pick them, Tab moves on, Enter adds the next row
  with the same weapon. Keys open the box choice, mark "ungefähr", remove a row and save; "Speichern und nächstes
  Schiessen" keeps place and facility for the next date.
- The trash page lists deleted sessions too: restore them or delete them for good.
- Shooting sessions in the API (`/api/v1/range-sessions`): a session has a date, a place and
  facility, a remark and its lines; a line names a weapon of the inventory (own or borrowed) or a foreign one, and
  ammunition from the stock or foreign ammunition, with shots, rounds consumed, "approximately" and a remark.
  Saving books the rounds out of the boxes in the same step: oldest first, a started box before a sealed one, or
  the boxes chosen, with a hint when an older box still has rounds. What the stock does not hold stays open as
  unallocated rounds. Bolts and arrows leave the stock only when lost or broken. Editing books again and keeps a
  line's boxes; saving the same form twice makes one session. Deleting puts the session in the trash and gives its
  rounds back; restoring books them again. Each session shows what its rounds cost. The full export (JSON) holds
  the sessions.

### Changed

- The demo data brings a few invented sessions, booked from its boxes; an inventory with a session is not empty
  for it.
- The overview task "zu ergänzen" leads to just those items, and "Zurück" on the lists page returns to the stock view
  when it was opened from "Mindestbestand".
- A box that a session took rounds from can no longer be put in the trash; correct it with a booking instead. A
  weapon named by a session stays in the trash and keeps its kind.

## [0.2.0] - 2026-12-30

The inventory (milestone M1): items with their accessories, ammunition with numbered boxes and a ledger of every
round, the lists behind them, encryption of the sensitive fields with a recovery kit, export to CSV, XLSX and JSON,
the import of an existing spreadsheet with undo, the overview and the trash.

### Added

- Overview on the start page: the open tasks (accessories on no weapon, calibres low on stock, boxes without a price,
  the data key closed; for admins also a recovery kit not made or not confirmed and the backup key still on the
  server), the stock per calibre with its value and low-stock mark, the own, active items per kind with borrowed and
  archived ones apart, and the values of the items, the ammunition and both together. Discreet mode hides the counts
  and the money; pulling down loads it again. The task "Zubehör zuordnen" leads to the free accessories.
- Trash page (start page → Papierkorb): the items and ammunition boxes deleted in the last 30 days, the last deleted
  first, each to restore or to delete for good, and "Empty the trash". Deleting for good asks first, then for the
  sign-in when the last one is older than 10 minutes, takes only what is in the trash, and is recorded in the audit
  log with counts only.
- Demo data: `kalibri admin demo-seed <user>` fills an empty inventory with an invented one (weapons with
  accessories, a borrowed and a sold one, ammunition in numbered boxes with bookings, one product without a price);
  every serial number starts with `DEMO-`. It refuses an inventory that holds anything, also in the trash.
- Wiki pages: first steps (the first sign-in, the recovery kit, removing the backup key from the server, demo data),
  import (the steps of the wizard, what is kept, undo), the phone (plain HTTP at a private address or HTTPS,
  installing it, discreet mode, a lost phone) and the go-live checklist (disk encryption, recovery kit, backup key,
  copies elsewhere, a restore tried once); the page on backups explains what `before-restore/` holds and how to try a
  restore once.
- Import pages (start page → Import): choose the file, say what each sheet is, map the columns, decide for every
  new maker, vendor, calibre and category, resolve box numbers that appear twice within a product, see a preview of
  every row and import; every earlier import can be undone from the same page. The column mapping is remembered on
  the device for the same kind of file; nothing else of the file is kept there.
- Import of the ammunition sheet and the remaining rules of the inventory sheet: one
  box per row, its product found from brand, calibre and description (spellings that differ only in case, spaces
  or punctuation are one product); the box numbers of the old file are kept, also where they were counted per brand
  and calibre, rows without a number get the next ones, and each product continues after its highest number; a
  number twice within a product is listed and blocks the import until one box is renumbered, moved to another
  product or left out; the rounds used become an opening booking, a price "-" is unknown and a price per round
  without a total gives the box price. Calibre spellings like "7.5x55" are proposed as aliases of the known
  calibre, a suppressor filed under "Schusswaffe" is proposed for "Zubehör"; a purchase date in the future and a
  serial number seen twice are warnings, not errors. Undo also removes the boxes, products and bookings of the
  import; the numbers it gave in a product that was there before stay given.
- Import engine: upload an XLSX or CSV file after confirming the sign-in, see its
  sheets with the proposed header row and fields, choose for every new maker, vendor, calibre, category and
  subcategory whether it is created or an existing entry is used, preview every row without writing anything, and
  import the inventory sheet in one step, all or nothing. Rows imported before are recognised and skipped; an import
  can be undone as long as nothing of it was changed or used since. The file is kept in memory only, at most 30
  minutes, and refused beyond clear limits (10 MB, 20 000 rows); formulas are never run. Invented example files with
  the structure of the old sheets are in `testdata/import/` (`scripts/make-import-fixtures`).
- Export (start page → Export): the inventory, the ammunition boxes and the bookings as XLSX or CSV with the
  columns of the old sheets, and everything as one JSON file. "Without sensitive fields" is chosen first; with them,
  the serial numbers, private notes, lenders and buyers are in the file. Each export asks to confirm the sign-in
  when the last one is older than 10 minutes and is recorded in the audit log (what, format, with or without
  sensitive fields; never a value). Text that starts like a formula cannot run in a spreadsheet program; files are
  not kept on the server or cached.
- Ammunition pages (start page → Munition): the stock by calibre, product and box with the oldest and the open boxes
  marked, value and low stock; "Record a purchase" with several products, price per box, per round or for all boxes,
  a preview of the numbers, new products on the way and a result screen with the numbers in large type; a page per
  box (book rounds out, edit, trash with undo) and per product (stock count, edit, merge, delete).
- Ammunition API: products (brand, calibre, description, bullet weight and kind, values for the next
  purchase); a purchase of N boxes per product in one step, with consecutive inventory numbers per product, also when
  two devices save at once; the price per box, per round or for all boxes, or unknown; boxes with their numbers
  (editable, never given twice within a product, also after a box is deleted), oldest first; booking rounds out
  (used before, given away or sold, defective, lost) and the stock count, all as movements of a ledger that the
  database keeps within the box; the stock per calibre, product and box with value and low stock; merging a product
  spelled twice (refused while box numbers collide); the trash for boxes.
- Accessories on weapons: assign an accessory to a weapon, move it to another one or remove it, from both pages,
  with the date; the section "Zubehör" of a weapon with the value as configured; a new accessory directly from the
  weapon; "Assigned to" when an accessory is recorded; the open task "Zubehör zuordnen" on the inventory list;
  disposing of a weapon asks which accessories go with it.
- Inventory pages (start page → Inventar): the list with search, filters by category, subcategory, calibre and
  status, sorting, groups by category with "Leihwaffen" and "Archiv" of their own, and totals of the own, active
  items; an item's page; the form in two parts ("Was" and "Kauf") with "Save and next", pickers that create
  subcategories, manufacturers, calibres and vendors, a hint when a serial number exists already, and a clear message
  instead of overwriting a change made elsewhere; disposal and its undo; moving an item to the trash with undo.
- Sensitive values (serial number, notes, lender, buyer, remark) are masked until tapped, one at a time, and hidden
  again after 30 seconds, when the page is left or the app goes into the background; a full serial number is found
  through its own search field.
- Discreet mode: a switch that hides prices, totals and counts and names items by label or model only, remembered
  on the device.
- Forms keep their draft through one shared component; sensitive fields are never part of a draft.
- Items API: weapons, blades, tools and accessories with category, subcategory, manufacturer, model,
  description, own label, quantity, calibres (the first is the primary one), own or borrowed, prices, purchase,
  condition, starting round count with "history unknown" and the preparation amount. Created, read and changed with
  a version check; a list with search, filters and totals (borrowed and disposed items are left out of every value);
  disposal with date, price, buyer and remark, and its undo; trash with restore for 30 days.
- The sensitive fields of an item (serial number, private notes, lender, buyer and remark of a disposal) are stored
  encrypted and never shown in a list or detail; `GET /api/v1/items/{id}/sensitive` reveals those of one item, at
  most 30 times a minute. Equal serial numbers are pointed out, and an item is found by its full serial number,
  without the server reading the numbers. Without the data key they show as not decryptable and cannot be changed.
- `kalibri admin rotate-data-key`: a new data key with every encrypted value encrypted again, offline, in one step.
- `./dev restore-check` makes an item with a serial number: not in clear in the database or the dump, readable after
  the restore, not decryptable without the data key and readable again with the recovery code.
- The money calculations (not yet used by a page): the cost of rounds from a box, box price and price per round,
  the split of an amount by shots and the sum of amounts, in whole Rappen, the same in the server and in the browser.
- Lists (start page → Listen): categories and subcategories for items and ammunition, calibres with other spellings,
  low-stock threshold and accepted calibres, manufacturers and vendors. Entries are renamed, hidden, merged, or deleted
  while nothing uses them. Each inventory starts with common categories and calibres in its owner's language, also
  after the update from 0.1.0.
- A picker with type-ahead that creates a missing entry from the list itself.
- Field encryption for the sensitive fields to come (class A): a data key of 32 random bytes, encrypted values bound
  to their table, column, row and inventory (XChaCha20-Poly1305), and a keyed hash for finding a full serial
  number. The data key is stored only wrapped, in two key slots: one opened by the key file `secrets/data_key`
  (made at the first start like `secret_key`, or `DATA_KEY`), one by the recovery code of the recovery kit.
- The recovery kit, a step of the first-run wizard that cannot be skipped and a section of Mehr → Sicherheit for
  admins: the recovery code of the data key and, while `secrets/backup_identity` is on the server, the private key
  of the backups, in one file to download or print (it also works as the key for `kalibri-backup restore`), with the
  request to delete that file from the server. Making a kit needs a fresh sign-in and replaces the previous one;
  making and confirming it are audited.
- `kalibri admin key-status`, `recover-data-key` (the recovery code or the kit file on standard input),
  `rotate-key-file` and `replace-lost-data-key`.
- `./dev restore-check` also restores without the data key: the app starts, accounts and settings work, the data
  key stays closed until the recovery code opens it. `./dev e2e` checks `secrets/data_key` like `secret_key`.
- Inventories: every account has exactly one, made together with the account; the update makes one for every
  existing account, named after its display name. All inventory data to come is bound to the inventory of the
  signed-in account; another account's inventory answers like an unknown one (`404`). `GET /api/v1/inventory` and
  `GET /api/v1/inventories/{id}` show the own inventory. An account can no longer be deleted directly in the
  database while its inventory exists.
- `./dev upgrade-check` checks that every account has its inventory after the update.

### Changed

- The start page is the overview, with the links to every part below it (the trash among them).
- Ammunition boxes in the API carry `deleted_at` (set only for a box in the trash, as for items).
- The wiki, `.env.example` and the hints in the log (first run, closed data key) call the admin commands as
  `docker compose exec app /app/kalibri admin ...`: the image has no `kalibri` on its path.

## [0.1.2] - 2026-12-29

### Fixed

- `kalibri-backup check` and `kalibri-backup restore` refused every dump bigger than about 64 KiB unpacked with
  "the key does not open it, or the file is damaged", although the dump and the key were fine: `pg_restore` stops
  reading before the end of the archive, and the decryption in front of it then failed. Both now read the whole
  file, which also lets the decryption check all of it. Dumps made by earlier versions are not affected and can be
  restored with this version.

## [0.1.1] - 2026-12-29

### Fixed

- The backup container's health check failed now and then once two or more dumps were less than 26 hours old,
  so the container showed as "unhealthy" although every dump had worked.

## [0.1.0] - 2026-12-28

The first release (milestone M0): an empty app with sign-in, user administration, a hardened install with encrypted
backups and the installed app on the phone. It holds no inventory yet.

### Added

- Concept, licence and repository checks.
- Backend skeleton: configuration that lists every problem at once, JSON or text logging, problem+json errors,
  `GET /api/v1/health`, the `healthcheck` subcommand and `./dev serve`.
- Database base: `DATABASE_URL`, migrations that run at start, the first tables (instance settings, users,
  sessions, audit log), a health check that answers `503` without a database, and `./dev prepare`.
- Frontend skeleton: SvelteKit static app with a start page, light and dark design tokens, the first base
  components, German and English texts, and Swiss number, money and date formats.
- Serving and headers: the backend serves the built web app from `STATIC_DIR` (client-side routes get
  `index.html`, precompressed files when the browser takes them), with a strict Content-Security-Policy that
  allows only the app's own origin and the hash of the start script, the other security headers on every
  response, and cache rules (`no-store` for every API answer, `immutable` for hashed files). `./dev serve`
  serves `frontend/build`.
- Password sign-in (`POST /api/v1/auth/login`, `/auth/logout`): Argon2id, enumeration-safe answers, a session
  cookie `__Host-kalibri_session` (`SameSite=Strict`) that ends after 7 days without use and after 30 days in
  any case, the cross-site check on every changing request, rate limits and sign-in pauses per account and
  client network (`TRUSTED_PROXIES` for the address behind a reverse proxy), and audit entries with the client
  address (full for 30 days, then shortened). `GET /api/v1/me`, the list of one's own sessions with "end" and
  "end all others". A plain sign-in page in the web app.
- Access layer: every API route is public by an explicit list, or needs a session, or (under `/api/v1/admin/`) an
  instance admin; anything else is refused by default (`401`, `403 forbidden`), and a session that must change its
  password can only sign out (`403 password_change_required`). A test walks every route. The API is described by
  an OpenAPI document generated from the code (`backend/openapi.json`, `./dev openapi`), the web app's API types
  are generated from it, and `./dev test` or `./dev check` fails when either is stale.
- First run: the first start creates the account `admin` (instance admin) with `INITIAL_ADMIN_PASSWORD` or a
  generated password that is printed once to the log, in the line marked `KALIBRI FIRST RUN`; it must be changed
  at the first sign-in, and until then that session can only change the password or sign out. `DEFAULT_LANGUAGE`
  sets the instance's language at that start. `POST /api/v1/me/password` changes the password (12 to 128
  characters, not a common password, not the username), ends every session of the account and lets an admin pick
  another username at the same time; wrong current passwords are paused like sign-ins and ten of them end the
  session. A wizard for admins (`/setup`: name and language of the instance; `GET`/`PUT /api/v1/admin/instance`,
  `POST /api/v1/admin/setup/complete`) follows the new password; later steps add the second factor, the recovery
  kit and the import to it. Forms keep a draft on the device, never a password. `kalibri admin reset-password
  <user>` gives a user a new password on the host (generated, or from standard input), ends their sessions and
  lifts their sign-in pauses.
- Second factor (M0.11, ported from Gefuel): TOTP with a QR code drawn by the page, the key as text and an
  `otpauth://` link; 10 single-use recovery codes stored as hashes, renewable; replay protection, pauses on wrong
  codes and a stop for app codes after 100 wrong ones; the secret sealed with XChaCha20-Poly1305 under a key from
  `SECRET_KEY` (environment, `SECRETS_DIR/secret_key`, or a public development key on loopback only). Sign-in
  with a second factor answers `202` and waits for the code at `POST /api/v1/auth/totp` (5 minutes, 3 codes);
  that waiting session reaches nothing else. Routes `GET /api/v1/me/totp`, `POST /me/totp/setup`,
  `/me/totp/confirm`, `/me/totp/disable`, `/me/totp/recovery-codes`; `kalibri admin reset-totp <user>`.
- Instance setting "second factor required", on by default (`PUT /api/v1/admin/instance/second-factor`);
  `REQUIRE_SECOND_FACTOR=off` overrides it. While it is required and not set up, a password session reaches only
  the set-up, the password change, the step-up and sign-out; the first-run wizard starts with the second factor.
- Step-up: `POST /api/v1/me/step-up` (password and code) confirms the sign-in for 10 minutes; routes that need
  it answer `403 step_up_required`, and the page asks in a dialog and retries. Required for the second-factor
  routes and the "second factor required" switch.
- Pages: the code step of the sign-in (with a recovery code), "Sicherheit" (status, set-up, new recovery codes,
  switch off, the admin switch) and the second-factor step of the first run.
- Single sign-on (M0.12, ported from Gefuel): OpenID Connect with PKCE, state and nonce, the ID token checked
  for signature, issuer, audience, expiry and nonce; off unless `OIDC_ISSUER`, `OIDC_CLIENT_ID` and
  `OIDC_CLIENT_SECRET` are set (`OIDC_NAME` names the button, `OIDC_SIGNUP` accepts only `invited`). An identity
  is never matched by e-mail or name, and one linked to nobody is refused. Routes `GET /api/v1/auth/options`,
  `POST /auth/oidc/start`, `GET /auth/oidc/callback` (public), `GET /me/oidc`, `POST /me/oidc/link`,
  `POST /me/oidc/step-up`, `DELETE /me/oidc/{id}`. Linking and unlinking need the step-up; the provider can
  confirm a step-up with a new sign-in (`max_age=0`). Sign-ins through the provider are not asked for Kalibri's
  second factor: the provider is responsible for it.
- Break-glass: an admin can limit the password form to admins (`PUT /api/v1/admin/instance/password-login`)
  while single sign-on is on; `kalibri admin enable-password-login` opens it again from the host.
- Pages: the provider's button and the folded admin sign-in on the sign-in page, connect and disconnect under
  "Sicherheit", the admin setting for the password form, and "confirm with the provider" in the step-up dialog.
- Invitations (M0.13, ported from Gefuel): admins create single-use links valid for 7 days
  (`POST /api/v1/admin/invitations`, with the step-up; at most 20 open per admin), list and revoke them
  (`GET /api/v1/admin/invitations`, `DELETE /admin/invitations/{id}`). Only a hash of the token is stored; the
  link is shown once. The invitation page uses `POST /api/v1/invitations/check`, `/invitations/accept` (username
  and password) and `/invitations/accept/oidc` (through the identity provider), public and strictly
  rate-limited; a wrong, used, revoked or expired link gets one answer. `OIDC_SIGNUP=invited` now signs up a
  person who has an invitation.
- Users (M0.13): the admin list of accounts with sign-in methods and last activity (`GET /api/v1/admin/users`),
  disable and enable (all sessions end, sign-in with password and provider is refused), give and take the admin
  role, reset the password (a one-time password shown once) or the second factor; each with the step-up and an
  audit entry. There is always at least one enabled admin. Pages "Verwaltung" (invitations and users) and
  "Einladung".
- `kalibri admin list-users`: the accounts with display name, admin, disabled, sign-in methods and last active
  day, for an operator who forgot a username. No secrets or e-mail addresses.
- Image and install (M0.14, ported from Gefuel): the production image (`deploy/docker/Dockerfile`: the server and
  the built web app on distroless, base images pinned by tag and digest, user 65532, no shell, `kalibri
  healthcheck` as its health check) and `deploy/compose.yaml`: install with `docker compose up -d` in an empty
  folder, update with `docker compose pull && docker compose up -d`. A one-shot `init` service gives `postgres/`
  and `secrets/` their owners and writes `secrets/db_password` once; the app generates `secrets/secret_key`. The
  containers run read-only, without capabilities, with `no-new-privileges`, memory and process limits and no core
  dumps; the database is on an internal network; the port is published on `127.0.0.1:8080` only
  (`KALIBRI_BIND`, `KALIBRI_PORT`), and both networks have explicit private subnets (`KALIBRI_SUBNET`,
  `KALIBRI_INTERNAL_SUBNET`). The server reads the database password from `DATABASE_PASSWORD` or
  `SECRETS_DIR/db_password` when `DATABASE_URL` holds none (so does `kalibri admin`). `deploy/.env.example` lists
  the settings of an install; wiki pages for installation (asks for disk encryption) and updates.
- Try it at a private IP address without HTTPS (M0.14b, ported from Gefuel 0.13.2):
  `PUBLIC_URL=http://192.168.10.20:8080` together with `KALIBRI_BIND`. Only when set, only for private addresses
  (RFC 1918, `fc00::/7`), never for names; with a warning in the log, on the administration and in the setup
  wizard: nothing is encrypted, the session cookie has no `Secure`, there is no installed app, `X-Forwarded-For`
  is ignored and single sign-on is refused. Copy and share buttons appear only where the browser has them.
- Signing in at an address Kalibri is not set up for says so and names `PUBLIC_URL`, instead of "Something went
  wrong".
- Encrypted backups: a `backup` service in `compose.yaml` (the PostgreSQL image plus `age`, hardened like the
  others, only on the internal network) dumps the database at the start when no dump from the last 24 hours exists
  and every night at `BACKUP_HOUR` (03:00 UTC), and keeps 30 daily and 12 monthly dumps (`BACKUP_KEEP_DAILY`,
  `BACKUP_KEEP_MONTHLY`) in `backup/` (`BACKUP_PATH`). Each dump is piped straight from `pg_dump` into `age`: it is
  never written in clear, and a failed one leaves nothing behind. The dumps are encrypted to
  `KALIBRI_BACKUP_RECIPIENTS`, or to a post-quantum key pair that `init` makes once in `secrets/` (the private key
  `backup_identity` is readable by the app only, never by the backup container; store it away from the server and
  delete the file). `kalibri-backup check` and `restore [--replace]` read the private key from standard input; a
  restore goes only into an empty database, or with `--replace` after keeping the state before, encrypted. New wiki
  page "Backups".
- Kalibri installs on the phone like an app (name "Kalibri", the hummingbird as icon). It opens without a connection
  and says that the server cannot be reached; no data is kept on the device for that. A new version is offered with
  "Reload". This needs HTTPS (or localhost).
- In the installed app, pulling the page down loads it again; what is typed stays.
- Development tooling: the `./dev` script with pinned PostgreSQL, Rust and Node.js containers (only Docker is
  needed), an explicit network range per checkout, resource limits and a build lock.
- Gates: `./dev check`, `test`, `audit` (cargo-deny with `backend/deny.toml`, npm audit), `fmt` and `ci`, which
  prints the time of each step and records the checked tree for the `pre-push` hook.
- `./dev image`, `./dev e2e` (the install from an empty folder: smoke checks, hardening of the running containers
  seen from outside, generated secrets, sign-in, restart and update) and `./dev upgrade-check` (the previous
  release, or before the first release the schema of the first migration, updated to this checkout with every
  row, constraint and session kept); `./dev ci` runs all three.
- Development tooling: `./dev image` also builds the backup image (`kalibri-backup:dev`); `./dev e2e` checks the
  backup service, the key pair and the first dump; `./dev restore-check` (part of `./dev ci`) proves that a dump is
  not readable without the key, that no plain or partial dump is ever in the backup folder, the retention, and a
  restore into an empty database with the same tables, rows and contents, on which the app starts and its accounts
  and sessions work.
- Browser tests (Playwright, in `./dev e2e`): the first run from the generated password to the home page on a
  360 px phone, sign-in and password change also with the keyboard alone, and accessibility, 44 px targets and width
  checks on every page so far; every test fails on a request to another server, a Content-Security-Policy violation
  or an error in the console. `./dev ci` runs those the change touches on the phone, `./dev ci --full` all of them
  also on a desktop browser.
- Development tooling: `./dev fmt` does not wait for the build lock; `DEV_SUBNET` is the checkout's `/24` (the dev
  network takes its first half, the test install of `./dev e2e` the second).
- CI and release (M0.19, ported from Gefuel): `./dev ci --full` runs on GitHub for every push to `main` and every
  night, natively on amd64 and arm64 (`.github/workflows/checks.yml`). A tag `vX.Y.Z` on `main` publishes
  `ghcr.io/madotha/kalibri` and `ghcr.io/madotha/kalibri-backup` for both architectures (with provenance and SBOM
  attestations) and a GitHub release with `compose.yaml` and `env.example`, only when the full check of exactly that
  commit is green (`release.yml`, `image.yml`, `scripts/release-gate.sh`); it copies `docs/wiki/` to the GitHub wiki
  (`wiki.yml`). A weekly rebuild brings security updates of the base images to the newest release (`rebuild.yml`).
  Every action is pinned by commit SHA; every job has only the permissions it needs.
- Development tooling: `./dev check` runs `actionlint` on the workflows and checks the wiki's links and anchors
  (`scripts/wiki.sh`); `./dev audit` also checks the licences of all npm packages against the list that
  `backend/deny.toml` allows (`scripts/npm-licences.mjs`). `./dev e2e` takes the images to test.
