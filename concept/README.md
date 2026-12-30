# Kalibri concept

## Vision

Kalibri is a small, self-hosted, handcrafted "ERP" for one private person's weapons, tools, ammunition and shooting
sessions. It replaces a set of Excel sheets: an inventory of every item with its purchase data, every box of
ammunition with its own inventory number, a log of what was shot with which weapon, and the cost split of a shooting
event among the people who took part. Stock is booked like in a real ERP: a session takes rounds out of numbered
boxes, the oldest first, and every number can be traced back to a movement.

It is quick on the phone (a session at the range), comfortable on the desktop (inventory, long sessions,
settlement, import), German first and English second, and built for Switzerland (CHF, Swiss number and date
formats). Because a list of firearms with serial numbers is a theft target, privacy and security are a feature, not
an afterthought: the sensitive fields and the backups are encrypted, the app talks to no third party, and it is not
reachable from the internet unless the person who installs it decides so.

## Goals

- Everything the Excel sheets do today, with less typing and no formulas to break.
- One source of truth for stock: a round is booked out once (session or event) and every view agrees.
- A range session is logged on a phone in under a minute; a long one is typed quickly at the PC.
- The user's data stays his: import of the existing sheets, export of everything at any time.
- Installing and updating is `docker compose up -d` on the user's own server.

## Non-goals

- No shop, no marketplace, no price comparison, no ballistics or reloading.
- No club or business management (members, range bookings, invoices with VAT).
- No documents, scans, permit records or legal register, and no legal advice.
- No results, scores or kinds of shooting: a session has a remark.
- No sharing: one inventory belongs to one user and nobody else sees it.
- No public pages: every page needs a signed-in user.

## Success criteria

- The friend stops opening the Excel files: after 0.2.0 for inventory and ammunition, after 0.3.0 for the usage
  log, after 0.4.0 for settlements.
- A session with three weapons is logged in under 60 seconds on a phone; a purchase of ten identical boxes in
  under 30 seconds.
- His real file (a few dozen items, a few hundred boxes and usage rows) imports on his own instance without editing the file first.
- The stock in the app matches the shelf at a stock count; a difference is corrected with one booking.
- A settlement always adds up: the sum of all shares equals the total, to the Rappen.
- A stolen backup or a leaked database dump reveals no serial number.

## Files

| File | Content |
|---|---|
| [requirements.md](requirements.md) | Every requirement with an ID (R-xx), what the Excel files imply, ideas beyond the request (B-xx) |
| [data-model.md](data-model.md) | Entities, fields, relations, constraints, calculation rules |
| [flows.md](flows.md) | Core flows step by step |
| [security-and-privacy.md](security-and-privacy.md) | Threat model, encryption, sign-in, backups, privacy decisions |
| [architecture.md](architecture.md) | Stack recommendation, deployment, languages, testing |
| [repo-and-process.md](repo-and-process.md) | Repo layout, `.gitignore`, `.env.example`, checks, CI, releases, licence, `CLAUDE.md` outline |
| [build-plan.md](build-plan.md) | Milestones M0 to M4 with numbered steps, requirement coverage |
| [open-questions.md](open-questions.md) | What is still open, each with a default; what was answered |
| [design/](design/) | Name, logo, mockups (written separately) |

The concept is the source of truth; app and concept are kept in sync both ways.

## Roles in this concept

| Word | Meaning |
|---|---|
| Owner | The developer of this project |
| Friend | The first user; the person whose Excel sheets are replaced. He runs his own instance on his own server |
| User | Anyone with an account on an instance |
| Admin | The instance admin: manages accounts and instance settings |
| Installer | Whoever runs an instance |
| Participant | Someone who takes part in an event; a name typed into that event, no account |

## Glossary (German to English)

The interface uses the German terms the friend uses in his sheets (confirmed by him). Code, API and database use
the English ones.

| German (UI) | English (code, API) | Meaning |
|---|---|---|
| Bestand | `inventory` | Everything one user has in the app; the unit of access |
| Inventar | items | Weapons, blades, tools, accessories |
| Gegenstand | `item` | One row of the inventory |
| Art | `category` | Top-level class of an item (Schusswaffe, Messer, Werkzeug, Zubehör) or of ammunition (Pistolenpatrone, Gewehrpatrone, Schrotpatrone, Flintenlaufgeschoss, Armbrustbolzen) |
| Unterklasse | `subcategory` | Second level (Pistole, Fixed Blade, Schalldämpfer, Multitool) |
| Hersteller, Marke | `manufacturer` | Maker of an item; brand of ammunition |
| Bezeichnung, Modell | `model` | Product name |
| Kaliber, Grösse | `calibre` | Calibre of a weapon or of ammunition; for bolts the length |
| Seriennummer | `serial_number` | Sensitive, stored encrypted |
| Katalogpreis | `list_price` | Price according to the catalogue |
| Bezahlter Preis | `paid_price` | Price effectively paid |
| Kaufort | `vendor` | Shop, club or person something was bought from |
| Zubehör | `accessory` | Item that can be assigned to a weapon (scope, magazine, suppressor); an Art of its own |
| Verbaut an, zugeordnet | `mount` | An accessory is assigned to a weapon from a date to a date |
| Leihwaffe | borrowed item, `ownership = borrowed` | A weapon the user uses but does not own (army, club, friend) |
| Verleiher | `lender` | Who lent it; optional, stored encrypted |
| Munition, Mun | ammunition | |
| Munitionssorte, Produkt | `ammo_type` | The exact product: brand + calibre + load |
| Schachtel | `ammo_box` | One purchased box; the unit of stock |
| Inventarnummer, InvNr | `box_no` | Ascending number per product, written on the box by hand |
| Losnummer | `lot_no` | The maker's batch number printed on the box; optional |
| Stück | `rounds_initial` | Rounds in the box when bought |
| Verschleiss | `rounds_used` | Rounds no longer in the box (shot, lost, given away) |
| Noch verfügbar | `rounds_remaining` | Stück minus Verschleiss |
| Abbuchen | to book out, `ammo_movement` | Taking rounds out of a box, with a reason |
| Inventur | stock count | Comparing the app with the shelf |
| Korrekturbuchung | `adjustment` | Movement that corrects a box after a stock count |
| Fremdmunition | foreign ammunition | Ammunition that is not in the inventory (bought at the range, from a friend) |
| Fremdwaffe | foreign weapon | A weapon typed as text into one session line, for one-off cases |
| Schiessen, Schiesstag | `range_session` | One visit to a range, with one or more lines |
| Schiessdaten, Verbrauch | `session_line` | Shots with one weapon and one ammunition |
| Schuss | shot, round | |
| Defekt, Versager | `defective`, `defect_cause` | A round that did not fire or could not be used; leaves the stock, is no shot. Its cause (Ursache) is optional |
| Vorgeschichte unbekannt | `history_unknown` | The shots of a second-hand weapon before it was recorded are not known |
| Ort | `place` | The range or location |
| Anlage | `facility` | The facility inside a place (a hall, a 300 m range, a clay stand) |
| Anlass | `event` | A session with several people whose costs are split |
| Abrechnung | `settlement` | The cost split of an event |
| Teilnehmer | `participant` | Someone at an event |
| Standmiete | range rent | The main cost line besides ammunition |
| Material bereitstellen / Reinigung | preparation | An amount per weapon used at the event |
| Mich einbeziehen | `prep_include_self` | Whether the user's own shots count when the preparation is split |
| Sonstiges | other line | Any other cost |
| Zwischentotal | subtotal | |
| Kontrollsumme, Checksumme | checksum | Sum of all shares minus the total; must be 0 |
| Rappen | Rappen | 1/100 CHF; all money is stored as whole Rappen |
| Veräussert, verkauft | `disposed`, sold | An item that left the inventory; archived with a record, never deleted |
| Käufer | `buyer` | Who an item was sold to; stored encrypted |
| Papierkorb | trash | Deleted rows, kept 30 days |
| Diskretmodus | discreet mode | Hides sensitive values on the screen |
| Zwei-Faktor-Anmeldung | second factor, `totp` | A code from an authenticator app in addition to the password |
| Wiederherstellungscode | recovery code | Replaces one app code once, when the phone is lost |
| Wiederherstellungs-Kit | recovery kit | One file with the recovery code of the data key and the private key of the backups, kept away from the server |
| Wiederherstellungsschlüssel | recovery code (of the kit), `recovery` slot | Opens the data key when `secrets/data_key` is lost; not the account's Wiederherstellungscode |
| Datenschlüssel | data key | The key of the encrypted fields (class A); stored only wrapped, in key slots |
| Schlüsseldatei | key file, `secrets/data_key`, `file` slot | Opens the data key at every start |
| Anmeldung bestätigen | step-up | Password (and code) again before a sensitive action, or a new sign-in at the provider; valid 10 minutes |
| Single Sign-on | single sign-on, `oidc` | Signing in through an identity provider (OpenID Connect) instead of the password |
| Anmeldedienst | identity provider | The service single sign-on signs in at |
| verbinden, trennen | link, unlink | Connecting an account of the provider to the Kalibri account, and removing that |

## Decision log

Newest first. "F-n" and "O-n" are the question numbers of [open-questions.md](open-questions.md).

| Date | Decision | Why |
|---|---|---|
| 2026-12-30 | M3.1: the settlement (`calc::settle`, data-model 7.3) splits every line by largest remainder, ties to the earlier participant, so each line's shares add up to its total. Ammunition per box is the cost of the event's rounds from that box counted from 0, split by each participant's consumed rounds: defective rounds are paid by the shooter and carry no weight in splits by shots. Weights that add up to 0 (nobody with a weight shot, nobody ticked) are an error of that line only, also for a total of 0, never a silent fallback to another split. A box without price costs 0 and is flagged. "Mich einbeziehen" changes the preparation only (F-47), which is split as one total by total shots (F-49); cost lines default to `by_shots` (F-42). A cost line's total is `round_half_up(quantity × unit price)` with the quantity in thousandths. The hand-worked reference numbers are confirmed to the Rappen | One split rule everywhere keeps the checksum 0 by construction; counting from 0 keeps an event independent of other sessions (the box's ledger position, O-20, is for the stock view) and is what the reference numbers assume; an error the page shows is better than a split the user did not choose |
| 2026-12-30 | M2.8: the overview answer also has the last five sessions and every session with unallocated rounds. A session's cost there is read through the same path as its page (cost by place in the box's ledger); it is left out when the session took from no box, and marked incomplete when a box has no price or rounds are unallocated. Discreet mode hides shots and cost. A draft of a new session kept on this device is a task on the start page (read from the device, the server does not know it) | One cost rule; a sum that misses rounds must say so; a draft must not be taken for a saved session |
| 2026-12-30 | M2.7: an imported session is a session of the past (`range_sessions.history`): its lines never book stock, also after an edit, and take no boxes. Its shots count for the weapons (M2.5). The export of the sessions lists the boxes used, but the import does not read them | The Munition sheet already holds the used rounds per box (F-40 as decided 2026-12-26); a flag on the session keeps an edit from booking them a second time |
| 2026-12-30 | M2.7: a weapon of usage rows is matched by own label, then serial number (keyed hash), then maker and model; among the inventory's weapons and those the same file creates. Not found: kept as a foreign weapon by default ("Hersteller Modell (Kürzel)", never the serial number); several found: an error until one is chosen. A created weapon is marked "zu ergänzen" (`items.to_complete`, an open task, cleared by its first save) and gets its maker created only then | A friend's gun in the sheet should not become an item by accident; a guess between two own weapons would count shots for the wrong one |
| 2026-12-30 | M2.7: the usage sheet also takes the columns Defekt, Ursache, Ungefähr, Eigenes Kürzel and Bemerkung zum Schiessen, which the export writes; a Bemerkung that starts with "ca." marks the line approximate. Ort and Anlage are import lists, created with the batch and undone with it. More than 200 rows of one day and place become a second session | The export must read back through the import (round trip), defective rounds included; the old sheet wrote "ca." in the remark |
| 2026-12-30 | Defective rounds (R-57; extends F-18 to F-20, which only booked them out of a box): a session line has `defective` and `defect_cause` (null = "Ursache unbekannt"). They are part of `consumed` (default shots + defective; for reusable ammunition the defective ones, and a typed "verloren oder defekt" is at least them), booked with the line's `session` movements, not a movement of their own; they are no shots. A line of foreign ammunition records them for information. The form labels the count "Defekt" with a hint, not "davon defekt": the count comes on top of the shots. Desktop: Alt+V shows the count under the shots and the cause under the remark (Alt+D is the address bar in browsers on Windows and Linux). The product page lists defects from session lines and `defective` movements whose session or box is not in the trash, the latest 20, the movement's note as cause. For M3: defective rounds are the participant's ammunition cost but carry no weight in a split by shots (open: whether a bad batch may be handed back) | Owner's request; one stock ledger, and a cost that follows the rounds that left the box. A bad batch shows on the product |
| 2026-12-30 | M2.6: low stock keeps the one rule of M1: the stock of a calibre (boxes not in the trash) below `calibres.low_stock_rounds`; accepted calibres are not added to a chamber's stock. The minimum is set on the calibre in the lists, reached from the stock view. Accepted calibres order the pickers and drive the hint, also for foreign ammunition by its named calibre; never a block | The column, its merge rule (the target's minimum, else the source's) and the export were there since M1.3; a second rule or place to set it would drift apart |
| 2026-12-30 | M2.5: round counts are computed when read from the session lines outside the trash, whatever they book; "last used" also counts a line with 0 shots. With an unknown history the item page shows the recorded shots as "seit Erfassung" and names a starting value apart; the list sorts by all known shots. Sorting stays within the groups of the list | No second record to keep in step; an imported or foreign-ammunition line is history of the weapon like any other |
| 2026-12-30 | M2.4: the desktop table is the same route and form as the phone's cards, chosen by the window's width (64 rem); there is no page of its own | One draft, one set of rules, one address; a route of its own would need the same logic twice and a choice the user would have to know about |
| 2026-12-30 | M2.4: keys of the table: Alt+S boxes, Alt+C "ungefähr" (as "ca."; Alt+U is a dead key on a Mac), Alt+Shift+Delete removes a row, Ctrl or ⌘ with Enter saves (with Shift: and next session); Enter alone never saves | Alt chords collide neither with text editing nor with browser shortcuts in the fields; Ctrl+Delete deletes a word in a text field |
| 2026-12-30 | M2.4: a date typed without a year means the last such day up to today; the desktop shows it as `26.12.2026` in both languages | Sessions are written down after they happened; a native date field does not take `26.12.` |
| 2026-12-29 | M1.14: the overview is the start page, from one answer `GET /api/v1/overview` (`CurrentInventory`, `no-store`, never cached): counts and values as the item totals and the stock per calibre, the trash counted, no class A value and no item name. Open tasks of M1: accessories on no weapon, calibres below their threshold, boxes with rounds left and without a price, a closed data key; an admin also sees the instance's tasks from `GET /admin/recovery-kit` (no kit, kit not confirmed, `secrets/backup_identity` still on the server once the kit is confirmed). Items without a paid price are counted under the values, not a task. Unallocated rounds, items "zu ergänzen", open drafts and settlements come with M2 and M3 | What the app can know; the go-live checklist's other points (disk encryption, copies elsewhere, a restore tried) are outside it and stand in the wiki |
| 2026-12-29 | M1.14: the trash page lists items and boxes from `GET /api/v1/trash`; deleting for good is `DELETE /api/v1/trash/items/{id}`, `/trash/boxes/{id}` and `DELETE /api/v1/trash` (empty it), with `StepUp`, only rows that are in the trash (any other ID, also a live one, answers `404`), audited as `trash_emptied` with counts. Boxes in the API carry `deleted_at` like items. Rows older than 30 days still go lazily (no job runner yet) | Restoring and moving to the trash are for mistakes and stay without a step-up; deleting for good cannot be undone |
| 2026-12-30 | M2.3: "last used" comes from the saved sessions: a session in the list names its weapons and products (`item_ids`, `ammo_type_ids`). "Wie letztes Mal" copies weapons and ammunition of the last session at the picked place and facility, with empty counts, and is offered while nothing is typed yet. "Ganze Schachtel" sets the shots to the product's usual rounds per box | No new route and no second record of what was used; counts differ every time |
| 2026-12-30 | M2.3: a shortage is shown on the line at once and asked about once when saving: lower the count, keep the rest unallocated, or put the rest on a new line as foreign ammunition (named like the product). A draft keeps the answer until the count or the product changes | Nothing interrupts the typing; a session is never saved with open rounds unnoticed |
| 2026-12-30 | M2.3: when a `POST` answers with a session that differs from the draft (an earlier try got through although its answer did not), the draft replaces it with a `PUT` while nobody changed it since (version 1); a session meanwhile in the trash is saved anew | The draft's ID stops doubles, but what was typed after the lost answer must not be dropped silently |
| 2026-12-30 | M2.3: the trash holds sessions too: restore, delete for good (step-up, audited) and emptying, which deletes sessions first, so that a weapon named only by them goes too (replaces "emptying leaves it" of M2.2 for that case) | One place for everything deleted; after the sessions are gone nothing names the weapon |
| 2026-12-30 | M2.2 (O-20, **for the owner to confirm**): the cost of a session's rounds is counted by their place in the box's ledger (date, then booking): `first(before + n) − first(before)` with `before` what the earlier movements of the box took, computed when read and never stored (`calc::ledger_costs`). Deleting, editing or back-dating an earlier session moves a later session's cost by at most one Rappen per box | It is the rule of M1.4 (counted by position, the parts of a box add up to its price), it is deterministic from the ledger alone, a price typed later counts for every session, and a settlement counts from 0 and is frozen when final, so the shift never changes a settled event. Fixing the cost at booking would keep old numbers still but lose a box's sum after any deletion |
| 2026-12-30 | M2.2: a session's booking is recomputed from its lines (`calc::allocate`) and replaces all its movements in one statement (`db::ammo::book_all`, which `db::ammo::book` now calls for a single movement); the database checks each box after the statement | Neither "remove first" nor "add first" always fits a box that a stock count corrected; one statement checks only the result, so a valid edit is never refused half way |
| 2026-12-30 | M2.2: allocation order: chosen lines first, then the others in their order; an edited line keeps the boxes it had (as far as they hold the rounds), then oldest first, and a box another line of the session started counts as open. For chosen boxes, what a box no longer holds becomes unallocated; for the other lines more rounds come from the next boxes first | Editing a remark must not move rounds to other boxes; flows.md 3.3 names unallocated rounds for a box a later session emptied, which only a chosen box can meet; an automatic line has no reason to leave an open task while the product has stock |
| 2026-12-30 | M2.2: restoring a session from the trash books it again like a save (chosen boxes as chosen, the others oldest first) and is never refused: what the stock no longer holds becomes unallocated. The chosen boxes are kept in `session_line_boxes` for this | The trash is for mistakes; refusing would leave a session that cannot come back, while an unallocated count is an open task the user sees |
| 2026-12-30 | M2.2: the API is `/api/v1/range-sessions` (the name of the table; `/me/sessions` are the sign-in sessions); a double `POST` with the same `client_id` answers the first session with `200`; deleting a session into the trash needs no step-up, as for items and boxes. A box that a session took from cannot go to the trash; an item named by a session line stays in the trash (not deleted for good, also not by emptying it) | The form's draft makes the ID (flows.md 3.3); deleting into the trash is not deleting for good; a box's ledger and a weapon's round count must not lose the session behind them |
| 2026-12-30 | M2.2: purchases have no `client_id` yet: a double tap on "Kaufen" makes two purchases. Left for the purchase page (it needs a draft ID like the session form) | Not needed by this step and not trivial: the purchase route holds the product rows, not the inventory row, so two taps run side by side, and the page has no draft ID to send yet |
| 2026-12-30 | M2.1: places and facilities are lists like the others (hide, merge, delete while unused) and are not seeded. A facility stays in the place it was made in; merging places moves the facilities and folds equal names, facilities merge within one place only; rate and remark fill gaps. They are in the JSON export (format version 1: keys added, nothing changed) and in the demo seed | Real places cannot be guessed; the rules are those of categories and subcategories |
| 2026-12-29 | M1.14: the demo seed is `kalibri admin demo-seed <user>`, its data in the binary (`backend/crates/kalibri/src/demo.rs`), not in `testdata/demo/`: the image is built from `backend/` alone. It seals the class A values with the data key like the app, books through the one booking path, and refuses an inventory with any item, product, purchase or import (also in the trash) | Works on any install for trying the app and for the screenshots of M4.4, and can never mix invented rows into real data |
| 2026-12-29 | M1.12: a duplicate number within a product is an error of each of its rows and is listed with its product (`products[].duplicates`); the commit answers `422 products: duplicate_numbers` until it is resolved in the plan: `boxes[]` with `renumber` (the next number of the product) or `description` (another product), or the row left out | The user decides per box, in the same plan that preview and commit share; nothing is guessed |
| 2026-12-29 | M1.12: rows without a number, and renumbered ones, get numbers after the product's highest one (the file's kept numbers and `next_box_no`), by purchase date, then row; gaps in the old numbers are never filled | A gap may be a box of the old file that is gone; a number is never given twice (R-08) |
| 2026-12-29 | M1.12: undo of a batch deletes the products it created together with their numbers; a box it added to a product that was there before leaves its number given there and `next_box_no` past it, so the same file imported again reports those numbers as given (`number_given`) | M1.8: a number a product has given is never given again; the database refuses to forget it while the product exists |
| 2026-12-29 | M1.12: proposals are taken unless declined (`take_proposal: false`): a calibre spelled like one of the inventory (two spellings with a slash, or more or fewer words, pointing to exactly one calibre) is that calibre and its spelling becomes an alias (`alias: false` keeps it out); an Unterklasse of the accessory category named under another Art goes to the accessory category | The real file spells calibres freely and files a suppressor under "Schusswaffe" (R-19, R-22); the preview shows every proposal before anything is written |
| 2026-12-29 | M1.12: boxes of the same purchase date and Kaufort are one purchase; Verschleiss is one `opening` movement on the purchase date; "Noch verfügbar" is checked against Stück and Verschleiss (or gives it); a price per piece is read only where there is no total | The ledger holds from the first day; the old sheet's formula column is not taken for a typed price |
| 2026-12-29 | M1.11: the uploaded file stays in the server's memory between the steps of the wizard (one per session and inventory, at most 4 on the instance, 30 minutes after its last use, wiped on commit, discard, sign-out and replacement); the browser sends the mapping for preview and commit. The file comes base64 in JSON (the upload route alone takes 14 MiB) | The file is read once, not with every step; nothing of it reaches disk or database; JSON keeps the one CSRF rule for every write |
| 2026-12-29 | M1.11: limits: 10 MiB file, 64 MiB unpacked and 1000 zip entries, 20 sheets, 20 000 rows over all sheets, 100 columns, 200 000 cells, 5000 characters a cell, 8 MiB text; one file read at a time | Far above the real file (about 450 rows), and within the app container's 256 MiB |
| 2026-12-29 | M1.11: XLSX and CSV (`;`, `,` or tab; UTF-8 or Windows-1252); the type is told by the content. `calamine` (MIT) reads XLSX cell by cell; formula cells give their saved value, nothing is evaluated | A sheet saved as CSV by a spreadsheet program imports too; a formula never runs on the server |
| 2026-12-29 | M1.11: "schon importiert" is a keyed hash (HMAC with the `index-v1` key) over the kind of sheet and the non-empty cells with their header names, counted per occurrence; it needs the open data key | The order of the columns and the spelling of headers do not matter; the hash shows nothing of the row (a serial number is part of it) |
| 2026-12-29 | M1.11: undo is refused when a row of the batch was changed since (its version), is gone, or is used outside the batch; the batch stays listed with `undone_at` | "Exactly the batch": undo never deletes what the user did after the import |
| 2026-12-29 | M1.11: the engine imports the sheet kind Inventar with the checks of a typed item; Munition is recognised and skipped until M1.12 adds its kind (a `SheetKind`, its parser and writer, its tables with `import_batch_id`) | One concrete target proves preview, commit, undo and re-import end to end |
| 2026-12-29 | M1.10: exports are `POST /api/v1/export/{items,ammo-boxes,movements,all}` with the choice in the body; a file is made in memory per request and answered with `no-store` and `Content-Disposition: attachment; filename="kalibri-<what>-<day>.<ext>"` (no name, no instance); the page fetches it and hands it to the browser's download | A POST carries the choice outside the address and cannot be started by a link from another site; the step-up dialog of the page can ask and repeat the request |
| 2026-12-29 | M1.10: with sensitive fields the class A columns are added, without them they are left out entirely (not empty); a closed data key refuses such an export (`409 data_key_unavailable`), a single value that does not open is written as "nicht entschlüsselbar"; the file name says `mit-sensiblen-feldern` | No file pretends to hold values it does not; the file with serial numbers is recognisable by its name |
| 2026-12-29 | M1.10: formula neutralising: a text cell that starts with `=`, `+`, `-`, `@`, tab or CR gets a leading `'` in CSV; in XLSX it keeps its value as a text cell with Excel's quote prefix. Numbers and dates are written by the app as numbers, never neutralised (a negative booking stays a number) | OWASP's rule for CSV; in XLSX the quote prefix keeps the value exact and also stops a formula when the cell is edited |
| 2026-12-29 | M1.10: CSV is UTF-8 with a byte order mark, `;` between fields, `.` as decimal point, CRLF, ISO dates; XLSX (`rust_xlsxwriter`, MIT OR Apache-2.0) has numbers, date cells, a frozen bold header and a filter. Amounts are written from whole Rappen as decimal text (XLSX parses that text into its number type; nothing is calculated with it). Column headers, sheet and file names follow the account's language; the German ones are those of the old sheets | Opens as columns in a spreadsheet program set to Swiss German, and a German file can go back through the import (M1.11) by its headers |
| 2026-12-29 | M1.10: CSV and XLSX leave out rows in the trash; the JSON (`ExportDocument` in `backend/openapi.json`, `format: kalibri-export`, `version: 1`) has every row of the inventory, the trash and ended assignments included, IDs instead of names, no inventory name; Schiessdaten and the settlement text follow with sessions (M2.7) and events (M3.4) | The tables are for reading, the JSON is the complete copy for an import into an empty inventory |
| 2026-12-29 | M1.8: the database holds the ledger and the numbering: one trigger function keeps `rounds_remaining` (and `opened_on`, `emptied_on`) from the movements before every write of a box, a check keeps it within the box, movements cannot be changed; every number a product gives is recorded in `ammo_box_numbers` (kept until the product goes) and moves `next_box_no`, which never goes down | Stock and numbers must never drift, whatever path writes: the import (M1.12) and sessions (M2.2) get both rules without code of their own |
| 2026-12-29 | M1.8: a renumbered box's old number stays given; a gap never given (from the import) can be typed; merging products is refused while a box number of the product that goes was given by the other, and its given numbers stay given in the product that stays | "Never reused" without exceptions, and a collision is always resolved by renumbering a box that exists |
| 2026-12-29 | M1.8: products merge only within one calibre; merging brands or calibres merges the products that become equal, refused as a whole on a box-number collision | A product is brand, calibre and description; a merge across calibres would move stock between calibres unnoticed |
| 2026-12-29 | M1.8: a purchase holds only its products' rows (in ID order), other ammunition writes the inventory's row as items do; a purchase changes its products' values for the next purchase with a new `version` | Parallel purchases of different products do not wait for each other, and an open product form does not overwrite what a purchase set |
| 2026-12-29 | M1.8: the stock count is one request per product with what the page showed per box (`409 stock_changed` when a box changed since); the bullet weight travels in tenths of a grain | All adjustments of a count or none, and never against a count someone else changed; integers only in the API |
| 2026-12-29 | M1.8: `items.purchase_id` exists; the items API sets it with the page that links items to a purchase | An item form that does not know the field would clear it on every save |
| 2026-12-29 | M1.6: discreet mode is a setting of the device (browser storage), in the header of the pages that show values until the top bar comes; it hides prices, totals, group and round counts and names items by label or model; forms are not masked | Shoulder-surfing is about the screen of that device; a setting of the account would follow a user onto a desktop at home |
| 2026-12-29 | M1.6: a revealed class A value is also dropped when the app goes into the background; editing, a stored class A value stays out of its field until "Zum Ändern anzeigen", and an untouched field keeps it | A locked phone must not show a serial number when unlocked; a value that is not shown cannot be lost or leaked by a form |
| 2026-12-29 | M1.6: a version conflict on saving an item keeps the input and lets the person choose between the stored version and their own | Never overwritten silently, and nothing typed is lost |
| 2026-12-28 | M1.5: a class A field in a write is absent (kept), `null` or blank (cleared) or text (sealed); lists and details say only whether a value exists; `/sensitive` answers `readable` with the value or `unreadable`. With the data key closed, a write that would set a class A value is refused (`409 data_key_unavailable`), everything else works | One shape for create and update; a form that never loaded the values cannot clear them by accident; nothing typed is dropped in silence (security-and-privacy 4.3) |
| 2026-12-28 | M1.5: finding by the full serial number is `POST /api/v1/items/serial-search` with the number in the body; the text search `q` covers manufacturer, model, description and label only | A URL ends up in logs and the history; class A is never searched in SQL (3.2) |
| 2026-12-29 | M1.7: a change of an assignment names the weapon the page showed and is refused (`mount_changed`) if the accessory is elsewhere by now; assignments raise no item version | Two devices never overwrite each other silently, and an assignment does not spoil an open item form |
| 2026-12-29 | M1.7: the trash keeps assignments and hides them while one side is in it; an item deleted for good takes them along; an item with assignments, also ended ones, keeps its kind | The trash is for mistakes, so restoring brings everything back; a history must stay one of accessories on weapons |
| 2026-12-29 | M1.7: a disposal ends assignments on its date (on their start if later); accessories that go along get the same disposal without a price; its undo reopens what a disposal ended unless the accessory was assigned since, and leaves accessories that went along to their own undo | Undo is for a mistake, so the assignment comes back; a later decision is not overwritten |
| 2026-12-29 | M1.7: value as configured counts own paid prices only (weapon and assigned accessories), not times the quantity; the open task "Zubehör zuordnen" stands on the inventory list until the overview (M1.14) and counts own and borrowed accessories | The rules of the totals; the task needs a place now |
| 2026-12-28 | M1.5: the item list filters by status `active` unless asked (`disposed`, `all`), and by `kind`, category, subcategory, calibre and ownership; it sorts by manufacturer and model, other orders are the page's | Pickers get the active items without a rule of their own; a few hundred items sort in the browser |
| 2026-12-28 | M1.5: the list totals count and value own active items only (`calc::total`, with test vectors); borrowed and disposed items are counted apart, without a value | R-52 and R-41: one rule for every filter |
| 2026-12-28 | M1.5: a disposal is `PUT` and `DELETE` on `/api/v1/items/{id}/disposal`, with the version; `returned` only for a borrowed item, and such an item stays borrowed; undo clears buyer and remark; both are audited without them | A disposal is one state of the item with its own fields; undo is for a mistake, so what was typed for it goes too |
| 2026-12-28 | M1.5: the trash empties itself lazily: an item deleted more than 30 days ago is invisible at once and removed the next time an item of the inventory goes to the trash; emptying it by hand comes with the trash page (M1.14) | There is no job runner yet; nothing older than 30 days can be seen or restored, whenever the row goes |
| 2026-12-28 | M1.5: the label is unique per inventory in any case, including the trash; a subcategory must belong to the item's category, held by the database (a foreign key on both, following a merge) | A restored item must not collide; the merge of categories moves subcategories, and the database keeps both in step |
| 2026-12-28 | M1.5: `kalibri admin rotate-data-key` refuses while another client is connected, removes the recovery slot (a new kit is due), keeps values that do not open and changes no `updated_at`; no `--confirm`, nothing is lost | The running app would keep writing with the old key; the old kit opens only the old key; a rotation is no edit |
| 2026-12-28 | M1.4: the cost of rounds is a difference of rounded running totals of the box (data-model 7.1); `cost(box, n)` of settlement and stock value stays the case counted from 0 | Rounding each part on its own loses or adds Rappen; counted by position, the parts of a box add up to its price, and the hand-worked settlement numbers stay |
| 2026-12-28 | M1.4: a price per round is typed and shown in whole thousandths of a franc; a total for all boxes is split over them by largest remainder | Integers only; 3 decimals are what the app shows; the box prices add up to what was paid |
| 2026-12-28 | M1.4: weights that add up to 0 are refused also for a total of 0; amounts end at 2^53 − 1 Rappen, counts and weights at 2^31 − 1 | One rule for server and browser; the browser counts exactly up to there, and counts are `integer` columns |
| 2026-12-28 | M1.3: the starting values are written at the first use of the lists, not when the account is made, once per inventory (`lists_seeded_at`), in the owner's language then (else the instance's) | The wizard chooses the language after the first account exists; inventories from 0.1.0 get them the same way, without a second path |
| 2026-12-28 | M1.3: lists go with their inventory (`ON DELETE CASCADE` on `inventory_id`); links between lists, and later from items, have no delete action, so a row in use answers `409 in_use` | The lists are part of the inventory, and `RESTRICT` on the owner stays the guard against losing one by accident; the database refuses, whatever the code forgets |
| 2026-12-28 | M1.3: a calibre's aliases and its own list of accepted calibres are part of it (deleted with it); it is in use while another calibre accepts it | Every seeded calibre has spellings; treating them as use would make none deletable |
| 2026-12-28 | M1.3: deleting a list entry needs no step-up, only a confirmation on the page | Only an unused entry can be deleted, so no inventory data goes; step-up stays for deleting an inventory or account |
| 2026-12-28 | M1.3: `scope` and `kind` of a category are fixed once made; merging categories needs the same `scope` and `kind` | `kind` decides what the app does with items; a wrong one is replaced by a new category while nothing depends on it |
| 2026-12-28 | M1.3: name keys are lower case, letters and digits only, "×" as "x" (no Unicode normalisation); calibre names and aliases share one namespace; hidden entries keep their name | One rule for server and browser (`testdata/name-keys.json`); every spelling finds one calibre |
| 2026-12-28 | M1.2: a trigger on `users` makes the inventory in the same statement as the account; the migration makes one for every account from before. Its first name is the account's display name | No path that makes an account can forget it: first run, invitation, single sign-on, later ones, and a previous release running on the updated schema (the way back of `./dev upgrade-check`) |
| 2026-12-28 | M1.2: `inventories.owner_id` is `ON DELETE RESTRICT`: deleting an account fails while its inventory exists; the account deletion (with step-up, data-model 9) deletes the inventory first, in the same transaction | Data loss only on purpose: no cascade takes an inventory along with a row in `users` |
| 2026-12-28 | M1.2: the inventory ID reaches domain code only as `InventoryId` from `CurrentInventory`, made by the session lookup alone; the sample routes are `GET /api/v1/inventory` and `GET /api/v1/inventories/{id}` | Later steps cannot scope a query by an ID from the request by mistake; the sample shows the `404` rule without inventing a domain feature |
| 2026-12-28 | M1.1: `kalibri admin rotate-data-key` (a new data key, every value encrypted again, offline) comes with the first encrypted column (M1.5); M1.1 builds the rest of the rotation table: `rotate-key-file` (a new key file, the data key re-wrapped), `recover-data-key` and `replace-lost-data-key` | Before M1.5 there is no encrypted value to re-encrypt, and a command without a value to test would be untested |
| 2026-12-28 | M1.1: the kit file is a text file whose lines are all age comments except the backup private key, so the same file is the key for `kalibri-backup restore` and, on standard input, for `kalibri admin recover-data-key` | One file to keep, nothing to copy out of it by hand in a stressful moment |
| 2026-12-28 | M1.1: an instance set up before M1.1 is not sent back into the wizard; its admin makes the kit on Mehr → Sicherheit, where a missing or unconfirmed kit is shown | Sending a set-up instance back into the wizard would lock the user out of the app for a step the security page offers too |
| 2026-12-28 | M1.1: confirming that the kit is stored needs no step-up (making it does); a new kit replaces the recovery slot and has to be confirmed again | Confirming reveals and changes no key; the kit itself was made after a fresh sign-in moments before |
| 2026-12-28 | M1.1: the key file comes from `DATA_KEY`, else `secrets/data_key` (made at the first start, mode 0600, like `secret_key`), else the public development key on loopback only; it must differ from `SECRET_KEY`. The data key is made only while `key_slots` is empty; a key file that does not open it leaves class A closed but the app running, with a warning that names `recover-data-key`. `kalibri admin` never makes a key file | A restore without the data key must still sign in and show class B (3.4); a second data key made by mistake would orphan every value |
| 2026-12-28 | M1.1: version `0.2.0-dev` in the manifests while M1 is built; the changelog collects it under [Unreleased] | M1 ends with `v0.2.0`; the repo check wants the version in preparation to have its section |
| 2026-12-28 | M0.19: the full check runs whole (`./dev ci --full`) once on amd64 and once on arm64, each native, instead of Gefuel's split into jobs; one job `full check` sums them up for the release gate | The build plan asks for the full check on both architectures; Kalibri's is small enough, and one job per architecture needs no `--job` mode in `dev` |
| 2026-12-28 | M0.19: `image.yml` builds and publishes both images, app and backup, and tests them with `./dev e2e <app> <backup>` (the install checks and the first run on the phone) instead of Gefuel's `quickstart`; `rebuild.yml` also refreshes the backup's PostgreSQL base (`ARG BACKUP_BASE`, same tag) | The install needs both images; `e2e` already is the install test |
| 2026-12-28 | M0.19: Dependabot alerts only, no Dependabot pull requests, no `dependabot.yml` (as Gefuel) | They would create branches on GitHub, where only `main` is |
| 2026-12-28 | M0.19: npm licence check in `./dev audit`, over every package of the lock file, with the list of `deny.toml` plus `0BSD`, `BlueOak-1.0.0`, `Python-2.0` | The app is a static build, so devDependencies reach the browser; the lock file is read offline, with no new package |
| 2026-12-28 | M0.19: the wiki is copied to GitHub's wiki by the release (`wiki.yml`, `scripts/wiki.sh`, as Gefuel), with `Home.md` and `_Sidebar.md`; `scripts/wiki.sh check` replaces the link check of `repo-check.sh` and also checks anchors | One source in the repository; the install guide is the page the friend follows |
| 2026-12-27 | M0.17: pull to refresh depends on the installed look (standalone), not on the service worker; over plain HTTP at a private address there is no worker and no update prompt, and the pull works only where the page opens without the browser's bars | The same rule as Gefuel; in a browser tab the browser reloads itself |
| 2026-12-27 | M0.17 (O-11): name "Kalibri", the hummingbird tile as icon, no description in the manifest; no dark favicon, the tile reads on both | Nothing on the phone says "weapons" |
| 2026-12-27 | M0.17: push messages, share target and offline copies of Gefuel's worker are not taken over | Not in this app |
| 2026-12-27 | M0.15: encrypted backups. `init` makes a post-quantum age key pair once (`secrets/backup_identity`, readable by the app only; `secrets/backup_recipient`); the `backup` service pipes `pg_dump` straight into `age`, so no dump is ever on a disk in clear; restore and check are `kalibri-backup` commands of the backup image, with the private key on standard input; a restore goes only into an empty database, or with `--replace` after an encrypted copy of the state before (see [security-and-privacy.md](security-and-privacy.md) 5) | A stolen backup folder must open nothing (T1); only `init` may write to `secrets/`, and the backup container never needs the private key |
| 2026-12-27 | M0.15: the backup key reaches the wizard with the one recovery kit of M1.1, not as a step of its own; until then the wiki shows it on the host | 3.3 asks for one file with both keys; real data arrives only after M1.1 |
| 2026-12-27 | `kalibri admin list-users` added (replaces the "no list-users" of M0.13). The generated first password is still not replaced at a restart | The owner asked for it: an admin who renamed the account and forgot the name needs a way from the host |
| 2026-12-27 | M0.14b (owner's wish): plain `http://` at a private IP address, ported from Gefuel 0.13.2. Only when `PUBLIC_URL` says so, only for RFC 1918 and `fc00::/7` addresses, never for names or public addresses; the session cookie loses `Secure` and `__Host-`, no HSTS, `X-Forwarded-For` is ignored, single sign-on is refused; a warning in the log, on the administration and in the wizard. Everything laxer for development stays on loopback (see [security-and-privacy.md](security-and-privacy.md) "Without HTTPS") | Self-hosters try an app at home by IP address first; a refused sign-in there looked like a wrong password. Gefuel's review found the traps; each has its test |
| 2026-12-27 | M0.13: invitations and the admin user list ported from Gefuel 0.13.2, without invitations to vehicles, sharing and the "who may invite" switch. Admins only invite, so the routes sit under `/api/v1/admin/invitations`; the invitation page's three routes are public and strictly rate-limited | Kalibri has only Gefuel's admins-only value of that setting (4.4); the admin router keeps the check in one place |
| 2026-12-27 | M0.13: the step-up is required for creating an invitation and for every change to an account (disable, enable, admin role, both resets); listing and revoking need none | Gefuel asks for the password again at the same places; revoking only takes access away |
| 2026-12-27 | M0.16: browser tests on two projects, `phone` (360 px, WebKit; the short gate) and `desktop` (Chromium; full check only). The selection by change is a table (`frontend/tests/areas.txt`) as in Gefuel. A provider for single sign-on in the browser and the step-up dialog are not covered yet | Only what can differ is run twice; the single sign-on flows are tested at the API level |
| 2026-12-27 | M0.13: an invitation counts only while its admin is enabled and an admin; disabling, demoting and resetting that admin revoke the open ones for good. Sign-up through the provider with an invitation ends the session the browser had and counts as the step-up | As Gefuel with invitations limited to admins; a new account is a new sign-in |
| 2026-12-27 | M0.13: `kalibri` joins the reserved usernames; the CLI resets keep the invitations (as in Gefuel). No `kalibri admin list-users` | An official-sounding name is refused like `admin`; the command was not asked for |
| 2026-12-27 | M0.12: single sign-on ported from Gefuel 0.13.2. An identity is (issuer, subject), never matched by e-mail or name; `OIDC_SIGNUP` accepts only `invited`; an unknown identity is refused with a clear message; the provider is responsible for the second factor of its sign-ins | Same as Gefuel; invitations (M0.13) are the only way to a new account |
| 2026-12-27 | M0.12: the flow remembers the session it started from: the session cookie stays `SameSite=Strict`, the flow cookie is `SameSite=Lax`, and linking and step-up act on that session (it must still be live). A new sign-in through the provider ends that session | Keeps the strict session cookie, which the redirect back from the provider does not carry |
| 2026-12-27 | M0.12: unlinking ends the account's other sessions opened through the provider; linking replaces the session ID and keeps its step-up time | Stricter than Gefuel: a removed identity should not keep devices signed in |
| 2026-12-27 | M0.12: a sign-in through the provider counts as a step-up only with a fresh `auth_time`; the step-up through the provider is audited as `step_up` with `via: oidc` | A silent sign-in with an old provider session proves nothing new |
| 2026-12-27 | M0.12: a public `GET /api/v1/auth/options` replaces Gefuel's public instance endpoint; the client secret comes from the environment only; an http issuer only on loopback or with a local-development `PUBLIC_URL`; the plain-HTTP mode at a private address stays out | The sign-in page needs only these two facts; Gefuel reads no file for the client secret |
| 2026-12-27 | M0.12: the test provider runs inside the API tests (no container, no network); a provider for the browser tests follows with them (M0.16) | Lowest level that catches the bugs |
| 2026-12-27 | O-6 settled and built (M0.11): the second factor is required by default for password accounts, as an instance setting; `REQUIRE_SECOND_FACTOR=off` overrides it for an instance reachable only at home. Switching one's own factor off stays possible and leads straight back to the set-up while it is required | The careful default (T4) without locking out a home-only install; an override in the environment cannot be switched by a stolen session |
| 2026-12-27 | M0.11: step-up is one extractor (`StepUp`): the session's last full sign-in not older than 10 minutes, renewed by `POST /api/v1/me/step-up`; otherwise `403 step_up_required`, which the page answers with a dialog and a retry. Kalibri asks for it where Gefuel asked for the password in the body (second-factor set-up, switching off, new recovery codes) and on the "second factor required" switch | One rule in one place instead of a password field on each form; the same check serves the later sensitive actions |
| 2026-12-27 | M0.11: TOTP secrets and recovery codes are class A, sealed with keys derived from `SECRET_KEY` (not the data key); `SECRET_KEY` from the environment, from `secrets/secret_key` (made at the first start), or a public development key only on loopback | Account secrets must stay usable when the data key is replaced, and a restore without the data key must still allow signing in |
| 2026-12-27 | Name: Kalibri (working title before: "Ammo ERP"). The code, concept and settings use `kalibri` and `KALIBRI_` from M0.1; M0.18 shrinks to renaming the GitHub repository and the local folder | Owner's decision; renaming before any code exists costs nothing |
| 2026-12-27 | Pull to refresh works in the installed PWA; the implementation comes from Gefuel with the foundation | Owner's rule for all his projects: it works in a browser tab but not in an installed PWA without it |
| 2026-12-27 | The box-numbering setting is dropped: one rule, per product | The friend asked to keep it only if it costs nothing; it would cost a table and a second code path |
| 2026-12-27 | Vault mode and passkeys leave the plan (Later, on request); the plan ends with M4 = 1.0.0 | The friend runs his own server, so the operator is the user; disk encryption of that server covers the stolen-server case, for all data |
| 2026-12-27 | F-1: the inventory number counts per exact product. Imported numbers are kept; a product continues after its own highest number; a number that appears twice within one product is shown in the import preview to resolve | Friend's decision |
| 2026-12-27 | F-2: bolts and arrows are numbered like everything else | Friend's decision |
| 2026-12-27 | F-3: choosing a newer box while an older one exists gives a hint and never blocks | Friend's decision |
| 2026-12-27 | F-4: numbers are written by hand; box labels leave the plan | Friend's decision |
| 2026-12-27 | F-5: a low-stock threshold per calibre, set by the user | Friend's decision |
| 2026-12-27 | F-7: CHF only; no currency setting | Friend's decision |
| 2026-12-27 | F-8: no reloading, ever | Friend's decision |
| 2026-12-27 | F-9: Art and Unterklasse are freely extensible; "Zubehör" is an Art of its own | Friend's decision |
| 2026-12-27 | F-10: there is no separate accessories sheet. Accessories are normal inventory entries, assigned to a weapon and movable later. The assignment moves into M1 and stores from/to dates from the start; a history view comes later | The inventory import already brings accessories |
| 2026-12-27 | F-11: catalogue price and paid price; no current value | Friend's decision |
| 2026-12-27 | F-12: no storage-place field, anywhere | Friend's decision; the most sensitive field is the one that does not exist |
| 2026-12-27 | F-13, F-16: no documents, scans, permit records or firearms pass. Attachments and file storage leave the plan (Later, only on request) | Friend's decision; removes upload handling and a class of sensitive data |
| 2026-12-27 | F-14: a disposal records date, price, buyer and remark; buyer and remark are encrypted | The buyer is a third person's name |
| 2026-12-27 | F-15: borrowed weapons are inventory entries marked "Leihwaffe" with an optional lender. They appear in sessions, book ammunition, count rounds, and are left out of value sums. The free-text foreign weapon stays for one-off cases | Friend's decision |
| 2026-12-27 | F-17: no offline capture and no sync. The session form keeps unsent input on the device, and the desktop gets a fast entry for many lines | Without signal he types at home, and long sessions at the PC anyway. This reverses the decision of 2026-12-26 |
| 2026-12-27 | F-18, F-19, F-20: a session has a date and a remark: no time, no kind of shooting, no results; malfunctions go into the remark, defective rounds can be booked out of a box | Friend's decision |
| 2026-12-27 | F-21: no maintenance log and no reminders | Friend's decision |
| 2026-12-27 | F-24: participants pay the purchase price of the box; a price can be typed for one event | Friend's decision |
| 2026-12-27 | F-25: every cost line is split by shots by default; an equal split stays available. Typed weights are dropped | Friend's decision; an equal split among chosen participants covers the old sheet |
| 2026-12-27 | F-26: preparation and cleaning is an amount per weapon used at the event, the total split by shots; the switch "mich einbeziehen" per event decides whether the user's own shots count | Friend's decision; replaces hours × rate of the old sheet |
| 2026-12-27 | F-27: no rounding to 5 Rappen: exact Rappen with largest remainder | Friend's decision |
| 2026-12-27 | F-28: a settlement gives a text to copy per participant and a "bezahlt" tick. Print view and XLSX of a settlement are Later | Friend's decision |
| 2026-12-27 | F-29: participants are names typed per event, completed from earlier events; no list to manage, no access for them | Friend's decision |
| 2026-12-27 | F-30, F-31: old settlements stay in Excel; range rent is the main other cost, the rest goes under "Sonstiges" | Friend's decision |
| 2026-12-27 | F-32: one user, no sharing features. Several accounts on one instance stay possible and isolated (O-12), nothing more | Friend's decision |
| 2026-12-27 | F-33, O-1: the instance runs on the friend's own server, not in the owner's homelab | Friend's decision; the operator is the user |
| 2026-12-27 | F-34: phone at the range, PC for inventory and settlement | Friend's answer |
| 2026-12-27 | F-35: the real file has a few hundred box and usage rows and a few dozen items, in the structure of the samples. Import stays in the MVP; fixtures stay invented; the real file is only ever imported on his own instance | Friend's answer |
| 2026-12-27 | F-36: the German terms of the glossary are confirmed | Friend's answer |
| 2026-12-26 | Stack as in Gefuel: Rust/Axum API, SvelteKit static PWA, PostgreSQL; the foundation is taken over from Gefuel (see [architecture.md](architecture.md)) | Sign-in, hardening, checks and PWA are built and tested there; the new work is the domain |
| 2026-12-26 | Sensitive fields are encrypted in the application, backups are encrypted, the key is not in the database (see [security-and-privacy.md](security-and-privacy.md)) | A dump or a backup alone must be worthless to a thief |
| 2026-12-26 | Stock is a ledger of movements per box; "used" and "remaining" are never typed | One booking, every view agrees; a stock count is a booking too |
| 2026-12-26 | Imported shooting history counts for the weapons but does not book stock | The sheets already hold the used rounds per box; booking both would count twice (still to be confirmed, F-40) |
| 2026-12-26 | ~~Box numbers count per brand and calibre~~ (replaced 2026-12-27, F-1) | |
| 2026-12-26 | ~~Sessions can be captured offline and are booked at the next sync~~ (replaced 2026-12-27, F-17) | |
