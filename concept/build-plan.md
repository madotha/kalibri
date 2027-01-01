# Build plan

Milestones M0 to M4. Each step is one local branch and one squash merge, small enough for one agent, and ends with
`./dev ci` green. A step names its goal and scope, the tests it adds (at the lowest level that can catch the bug,
[architecture.md](architecture.md) 8) and when it is done. "Covers" lists requirement IDs from
[requirements.md](requirements.md); the coverage table at the end shows that none is missing.

Rules for every step:
- The step updates the concept when it decides something, `CHANGELOG.md`, `.env.example` when it adds a setting,
  both message files when it adds text, and the wiki page it affects.
- Every new route gets its access test with a second user; every new field is classified A, B or C.
- Only invented data in tests and fixtures. The friend's real file is never in the repository or on a development
  machine; it is imported on his own instance only.

Revised 2026-12-27 after the friend's answers: 50 steps (before: 57). Dropped: offline capture, attachments,
maintenance, permit records, box labels, the persons list, settlement print/XLSX, vault mode, passkeys. Added:
accessories on weapons in M1, borrowed weapons, fast desktop entry of sessions, preparation per weapon, pull to
refresh.

## Overview

| Milestone | Release | Content | The friend can stop using |
|---|---|---|---|
| M0 Foundation (19 steps and M0.14b) | 0.1.0 | Repository hygiene, skeleton, sign-in, hardened image, encrypted backups, PWA shell with pull to refresh, CI | Nothing yet: an empty app on his server |
| M1 Inventory and ammunition (14 steps) | 0.2.0 | Field encryption, lists, items with borrowed weapons and accessories assigned to weapons, products, boxes numbered per product, purchases, ledger, import of two sheets, export | **The sheets "Weapons & Tools" and "Amunation"** (and the habit of noting accessories in the description) |
| M2 Shooting (8 steps) | 0.3.0 | Places, sessions with oldest-first booking, foreign ammunition and weapons, phone form with draft, fast desktop entry, round counts, low stock, import of the usage sheet | **The sheet "Waffen Verbrauch"** |
| M3 Settlement (4 steps) | 0.4.0 | Events with participants, ammunition per participant, preparation per weapon, rent and other costs, text to copy, "bezahlt" | **The "Abrechnung" sheets** for new events (old ones stay in Excel) |
| M4 Depth and 1.0 (5 steps) | 1.0.0 | Statistics, accessory history, threat-model review, restore drill, wiki and demo | Excel entirely |

Real data enters his instance only from 0.2.0 on, after step M1.14.

## M0 Foundation (0.1.0)

Most steps take the matching part from Gefuel's current `main`, rename it and cut it down
([architecture.md](architecture.md) 1). "Port" below means exactly that, including its tests.

| # | Step | Goal and scope | Tests | Done when | Covers |
|---|---|---|---|---|---|
| M0.1 | Repository hygiene | `.gitignore`, `LICENSE`, `NOTICE`, `README.md` (stub), `CLAUDE.md`, `SECURITY.md`, `.env.example`, `scripts/repo-check.sh`, `scripts/hooks/pre-push`, issue template; local git identity set to the pseudonym; the concept is the first commit | `repo-check.sh` fails for a seeded home path, a fake key, a real-looking serial number in `testdata/`, a spreadsheet outside `testdata/` | First commit on `main` is clean; nothing pushed yet | R-47 |
| M0.2 | Dev containers and `dev` script | Port: pinned tool images, `./dev up/down/logs/cargo/npm/psql/hooks` | | `./dev cargo --version` and `./dev npm --version` work with only Docker installed | R-48 |
| M0.3 | Backend skeleton | Port: workspace (`calc`, `crypto` empty, `kalibri`), config, logging, error type, `GET /api/v1/health`, `healthcheck` subcommand | Health endpoint; a bad config lists all problems | Test passes | |
| M0.4 | Database base | Port: pool, migrator, first migration (`instance_settings`, `users`, `sessions`, `audit_log`), API test harness with a fresh database per test | One API test against PostgreSQL | `./dev test` runs it | |
| M0.5 | Frontend skeleton | Port: SvelteKit static, design tokens from `concept/design/`, base components, i18n with German and English, Swiss formats (number, date, money helpers) | Key-parity test; unit tests for `1'234.50`, comma input, dates | Static build; parity test fails when a key is removed | R-42 |
| M0.6 | Serving and headers | Port: static serving, security headers, CSP with the script hash, cache rules | Unit test pins the CSP and the headers | The backend serves the PWA | R-46 |
| M0.7 | Gates | Port: `./dev check`, `test`, `audit`, `ci`, `cargo-deny`, the tree-hash record for the push hook | `./dev ci` fails for a seeded formatting error, lint error and fake secret | `./dev ci` passes | R-50 |
| M0.8 | Password sign-in | Port: sign-in, sessions (7 days idle, 30 days absolute, `__Host-` cookie), CSRF check, throttling, sign-out, session list | API tests: sessions, CSRF, throttling, enumeration-safe answers | All pass | R-44 |
| M0.9 | Access layer | Port: routers, `CurrentUser`, `AdminUser`, deny-by-default route test, OpenAPI document and generated types | A route without a guard fails the test | Check passes | R-49 |
| M0.10 | First run | Port: `admin` creation, generated password printed once, forced change, wizard pages, `kalibri admin` subcommands | API tests of the whole first-run flow | Pages exist | R-44 |
| M0.11 | Second factor and step-up | Port: TOTP with recovery codes. New: instance setting "second factor required" (on by default), step-up sign-in with a 10-minute window as a reusable guard | API tests: replay, wrong codes, forced set-up, step-up required and expired | All pass | R-44 |
| M0.12 | OIDC | Port: sign-in, linking, break-glass, test providers; step-up through the provider (`max_age=0`) | API tests of the flow, refused matching, provider down | All pass | R-44 |
| M0.13 | Invitations and users | Port as it is, nothing added: invitations (admins only), admin user list (disable, admin rights, resets), "always one admin" | The ported API tests: expired, used, revoked, last admin, audit | All pass | R-44, R-49 |
| M0.14 | Image and compose | Port: production image, `deploy/compose.yaml` with hardening, `init`, generated secrets, port on `127.0.0.1`; install and update are one command each | `./dev e2e`: smoke, hardening properties, install from an empty folder | The container runs read-only as non-root | R-48 |
| M0.14b | Plain HTTP at a private address | Added 2026-12-27 (owner's wish). Port from Gefuel 0.13.2: `PUBLIC_URL=http://<IP>:<port>` only for an RFC 1918 or `fc00::/7` address, rebuilt from the parsed address; plain session cookie, no HSTS, `X-Forwarded-For` ignored, single sign-on refused at the start; a warning in the log, on the administration and in the wizard; "not set up for this address" instead of "something went wrong"; copy and share buttons only where the browser has them. Development laxness stays on loopback | Config unit tests for every accepted and refused form; API tests: cookie, no HSTS, other origins refused with `cross_site`, `X-Forwarded-For` ignored, second factor and step-up, OIDC refused at the start, the start warning; frontend unit tests for the guards and the notice | All pass; the install guide has the section "Try it at an IP address, without HTTPS" | R-48 |
| M0.15 | Encrypted backups | New: `backup` image (database image + `age`), dumps encrypted to `KALIBRI_BACKUP_RECIPIENTS` or a generated key pair, retention; `./dev restore-check` | Image test: a dump is not readable without the key; restore into an empty database gives the same row counts; no plain dump is ever in `backup/` | `restore-check` is part of `./dev ci` | R-45 |
| M0.16 | Browser test base | Port: Playwright projects, axe, 44 px helper, guards for CSP and third-party requests | Sign-in and wizard on a phone size from a fresh database | Pass | R-43, R-46, R-50 |
| M0.17 | PWA shell | Port: manifest, icons from `concept/design/`, service worker with update prompt (registered only when `canInstall()` of `src/lib/secure-context.ts` says so: over plain HTTP at a private address there is none, M0.14b), **pull to refresh** (it works without a service worker there too) as built and tested in Gefuel 0.13.2, so M1.6 ports nothing for it | Installable; opens without a connection to the shell; no `/api` in any cache; the ported pull-to-refresh test in the installed-PWA mode | Pass | R-43, R-51 |
| M0.18 | Rename repository and folder | Done 2026-12-27, right after M0.8: the GitHub repository (still empty) and the local folder are renamed to `kalibri`; remote URL and `CLAUDE.md` updated. The code, concept and images use the final name since M0.1 | | Remote URL and folder say `kalibri` | |
| M0.19 | CI and release | Port: `checks.yml`, `image.yml`, `release.yml`, `rebuild.yml`, pinned actions, Dependabot alerts, secret scanning; first push with the owner's OK; tag `v0.1.0`; wiki pages install and update | Full check green on amd64 and arm64 | Images on GHCR; the empty app runs on the friend's server, installed by the wiki page alone | R-47, R-48, R-50 |

## M1 Inventory and ammunition (0.2.0, first usable)

| # | Step | Goal and scope | Tests | Done when | Covers |
|---|---|---|---|---|---|
| M1.1 | `crypto` crate and key slots | Field encryption, keyed hash, data key, `file` and `recovery` slots, key file generation, `kalibri admin` key commands; recovery kit in the wizard ([security-and-privacy.md](security-and-privacy.md) 3), with the backup private key `secrets/backup_identity` of M0.15 when it is still there, the three sentences of [flows.md](flows.md), and the request to delete that file; `./dev restore-check` adds "without data key" | Unit: round trip, tampering, wrong key, value moved to another row or column, slots. API: kit needs step-up and is audited. Image: restore without the data key leaves class A unreadable and the rest intact | The wizard cannot be finished without confirming the kit | R-45 |
| M1.2 | Inventory scope | `inventories` (one per user, created with the account), the guard that binds every domain query to it, the two-user test helper | API: a second user gets `404` on a sample route; an account created by invitation has its inventory | Helper is used by every later step | R-49 |
| M1.3 | Lists | Categories and subcategories (items and ammunition, with `kind` and `reusable`; "Zubehör" seeded as its own Art), manufacturers, vendors, calibres with aliases and accepted calibres; seeds in the chosen language; rename, merge, hide; API and settings pages; picker component with create | API: unique keys, merge moves references, a row in use cannot be deleted; unit: alias and name keys. Browser: create from a picker on a phone | All lists editable | R-16, R-17, R-22, R-26, R-31, B-02, B-03 |
| M1.4 | `calc`: money | Rappen helpers, cost of rounds from a box, box price from a price per round, largest-remainder split; shared vectors in `testdata/calc/` for Rust and TypeScript; lint against floating point | Vectors pass in both languages | | R-24 |
| M1.5 | Items API | `items`, `item_calibres`; ownership `own` or `borrowed` with lender; starting round count, `history_unknown`, default preparation amount; create, read, update with `version`, list with search, filter and totals (borrowed and disposed left out of values); `/sensitive` endpoint; disposal with date, price, buyer, remark, and undo; trash | API: validation, optional fields, duplicate serial hint through the keyed hash, no class A (serial, notes, lender, buyer, remark) in list or detail responses or logs, rate limit of `/sensitive`, disposal hides from pickers, a borrowed item is not in any value total, trash and restore | | R-01, R-02, R-03, R-18, R-19, R-20, R-41, R-52, R-56, B-07 |
| M1.6 | Items pages | List with search, filters, grouping (with "Leihwaffen" and "Archiv") and totals; detail; form in two parts with "save and next"; masked values with reveal; discreet mode; the draft store (shared component: keeps a form on the device, without class A) | Unit: draft store. Browser (phone): add an item, reveal and re-mask a serial number, discreet mode hides values, dispose, a draft survives a reload; axe | A knife, a pistol and a borrowed rifle can be recorded on a phone | R-01, R-04, R-43, R-52, R-54, B-09 |
| M1.7 | Accessories on weapons | `mounts` with from/to dates; assign, move to another weapon, remove, from both pages; section "Zubehör" on the weapon with the value as configured; disposal asks about assigned accessories; open task "Zubehör zuordnen" | API: one open assignment per accessory, kinds, dates, moving closes the old one, disposal closes them. Browser: assign and move on a phone | The friend can say what is on which weapon | R-05, R-20, B-12 |
| M1.8 | Ammunition API | `ammo_types` with `next_box_no`, `purchases`, `ammo_boxes`, `ammo_movements`; purchase of N boxes with consecutive numbers per product; editable numbers; merging two products; movements (`opening`, `adjustment`, `given`, `defective`, `lost`); stock per calibre, product and box; oldest-first order | API: numbering under concurrent purchases (no duplicate, no gap inside one purchase), a number is never reused within a product, merge refused on a number collision, the ledger invariant after every path, remaining never below 0 or above the box size, unknown price, either price form | | R-06, R-07, R-08, R-10, R-23, R-24, R-25, R-26, B-04 |
| M1.9 | Ammunition pages | Stock view calibre → product → boxes with oldest and open boxes marked; purchase form ([flows.md](flows.md) 2) with result screen; box page with its movements; stock count | Browser (phone): buy ten boxes and see the numbers; stock count books an adjustment; axe | Ten boxes in under 30 seconds by hand | R-09, R-10, R-21, R-25, R-43 |
| M1.10 | Export | CSV and XLSX for items, boxes and movements; JSON of everything; "without sensitive fields"; step-up; audit | API: contents match the database, formula neutralising, step-up required, audit entry, `no-store` | Files open in a spreadsheet program with the old sheets' columns | R-40 |
| M1.11 | Import engine | Upload in memory with limits, sheet and header detection, column mapping, list resolution, preview, commit as a batch, undo, skip of rows imported before; `scripts/make-import-fixtures` builds invented files with the real file's structure, size (about 40 items, 270 boxes and 120 usage rows) and oddities | API: preview writes nothing; commit is all or nothing; undo removes exactly the batch; limits; formula text | | R-39 |
| M1.12 | Import of items and ammunition | Rules of [flows.md](flows.md) 6 for the two sheets: optional fields, future dates, accessory rows proposed for the Art "Zubehör", product resolution from brand, calibre and description, **old numbers kept, duplicates within a product reported for resolution, each product continues after its highest number**, `opening` movement from Verschleiss, price "-", price per piece without total, calibre alias proposals, brand keys | API with the generated fixtures: every oddity gives the documented result; a fixture with numbers counted per brand and calibre imports unchanged; a duplicate within a product blocks the commit until resolved | The fixture files import without an error | R-08, R-18, R-19, R-22, R-24, R-39 |
| M1.13 | Import pages | Wizard: file, sheets, columns, lists, products and numbers, preview, result, undo | Browser (desktop): the fixture file from upload to undo, including resolving one duplicate number | | R-39 |
| M1.14 | Overview, trash, release | Overview v1 (counts, stock per calibre, value, open tasks), trash page, wiki pages (backup and restore, first steps, import, reaching it from the phone), demo seed; **go-live checklist**: disk encryption on the server, recovery kit stored, backup copied elsewhere, restore tried once | Browser: overview on a phone; `./dev ci --full` green | `v0.2.0` tagged; the friend imports his two sheets on his instance | R-04, R-09 |

## M2 Shooting (0.3.0)

| # | Step | Goal and scope | Tests | Done when | Covers |
|---|---|---|---|---|---|
| M2.1 | Places and facilities | Lists with optional rate; API and pages; pickers | API: CRUD, merge | | R-27, B-06 |
| M2.2 | `calc`: allocation, and sessions API | Oldest-first allocation with open boxes first, override, shortage; `range_sessions` (date, place, facility, remark), `session_lines` with a weapon of the inventory (own or borrowed) or foreign text, stock or foreign ammunition, `shots` and `consumed`, `approximate`, `books_stock`, `unallocated`; save, edit and delete in one transaction; `client_id` idempotency; the "an older box exists" flag for a chosen box | Unit: allocation vectors (exact, across boxes, override, shortage, reusable). API: the combinations of weapon and ammunition, a borrowed weapon books and counts, ledger invariant after save, edit and delete, edit after a box was emptied by a later session, double submit creates one session, trash reverses the booking | | R-11, R-13, R-14, R-21, R-27, R-28, R-29, R-30, R-52, B-01 |
| M2.3 | Session form on the phone | [flows.md](flows.md) 3.1: quick mode, "like last time", pickers sorted by fit and last use, box preview, "choose boxes" with the non-blocking hint for a newer box, "approximately", draft kept on the device, "no connection" state | Browser (phone): three lines in one session, override of a box with the hint, shortage dialog, a draft survives a reload and a failed save; axe; 44 px | Three weapons in under 60 seconds by hand | R-10, R-11, R-14, R-28, R-29, R-30, R-31, R-43, R-54, B-11 |
| M2.4 | Session entry on the desktop | [flows.md](flows.md) 3.2: the editable table component with keyboard navigation and type-ahead, "save and next session" | Browser (desktop): twenty lines typed with the keyboard only, saved once; axe | A long session is typed without the mouse | R-54 |
| M2.5 | Round counts and usage | Round count per item with the starting value and "Vorgeschichte unbekannt"; timeline of sessions per item; shots per year and month; "last used"; sort by use in the list | API: counts for items of the inventory only, foreign weapon lines excluded, imported history included, the unknown-history flag in the response | The item page answers "how much was it used, and when" | R-12, R-56, B-05 |
| M2.6 | Low stock and fit | Threshold per calibre set by the user, marks on the overview and the stock view; accepted calibres drive the picker order and the hint | API: threshold maths; unit: picker order | | R-09, R-31, B-03, B-10 |
| M2.7 | Import and export of sessions | Usage sheet rules of [flows.md](flows.md) 6: grouping into sessions, weapon matching with "create, create as borrowed, map, or foreign", ammunition matching, **no stock booking**; export of sessions with the boxes used | API with fixtures: weapons that are not in the inventory, calibre spelled differently, products that are not in stock; stock is unchanged by the import | The fixture imports; the friend imports his usage sheet | R-30, R-39, R-40 |
| M2.8 | Overview v2 and release | "Schiessen erfassen" button, last sessions, open tasks for unallocated rounds, cost per session; wiki pages | `./dev ci --full` green; tried on his phone and PC | `v0.3.0` | R-12, R-13 |

## M3 Settlement (0.4.0)

| # | Step | Goal and scope | Tests | Done when | Covers |
|---|---|---|---|---|---|
| M3.1 | `calc`: settlement | Ammunition per box and participant; preparation as the sum of amounts per weapon, split by shots, with and without "mich einbeziehen"; cost lines `by_shots` (default), `equal` among ticked participants, `direct`; subtotals, totals, checksum; the reference vector and its variants ([data-model.md](data-model.md) 7.3) | Unit: the reference vector to the Rappen (this confirms the hand-worked numbers of the concept); a participant with 0 shots; nobody with a weight shot; every line's shares add up | Rust and TypeScript agree on all vectors | R-32, R-33, R-34, R-35, R-36, R-53 |
| M3.2 | Events API | `events`, `event_participants` (names per event, suggestions from earlier events), sessions of an event with a participant per line, `event_prep_rates` kept in step with the weapons used, `cost_lines`, `cost_shares`; the calculated sections with the stock of each box; price typed for one event; draft and final with snapshot; reopen; "bezahlt" | API: shots of an event book stock once and count for the weapon; a weapon added to or removed from the event adds or removes its amount; a final event is read-only and shown from the snapshot; a price change afterwards does not change it; removing a participant with lines is refused | | R-15, R-32, R-37, R-38, R-53, B-07, B-08 |
| M3.3 | Event pages | [flows.md](flows.md) 4: participants, capture per participant (matrix on the desktop, cards on the phone), preparation section with the switch, rent and other lines with split choice, result table with subtotals and checksum, flag for boxes without price, finalise, "Text kopieren" per participant, "bezahlt" ticks | Browser (desktop): the reference event entered with the keyboard gives the reference totals and the copied text. Browser (phone): one participant's shots entered; axe | The friend settles one real event without Excel | R-15, R-33, R-34, R-35, R-36, R-43, R-55 |
| M3.4 | Release | Events in the JSON export, open settlements on the overview, wiki page | API: export holds the events; `./dev ci --full` green | `v0.4.0` | R-15, R-40 |

## M4 Depth and 1.0 (1.0.0)

M4.1 and M4.2 can be released on their own (0.4.x) once done.

| # | Step | Goal and scope | Tests | Done when | Covers |
|---|---|---|---|---|---|
| M4.1 | Statistics | Cost per session and per shot, shots per calibre and month, price per round over time per product, reach of the stock; charts drawn by the app's own code | Unit: every number with a vector; browser: charts have text alternatives | | R-12, B-13 |
| M4.2 | Accessory history | View of past assignments per weapon and per accessory; round count of an accessory from the time it was assigned | API: counts from assignment periods | | R-05, B-14 |
| M4.3 | Threat-model review | Walk through T1 to T13 and write the missing test for each defence; dependency and licence audit; `./dev migrate-check` on a copy of the friend's data, run by him or with him on his machine; a full restore on a second machine | Each threat names its test in [security-and-privacy.md](security-and-privacy.md) | No open finding | R-45, R-46, R-49, R-50 |
| M4.4 | Wiki and demo | Complete wiki (install shapes, VPN, backup, restore, update, privacy), screenshots from the demo seed, `README.md` | `wiki.sh check` | | R-47, R-48 |
| M4.5 | 1.0.0 | Changelog, upgrade path from every 0.x release checked, tag | `./dev ci --full` green for the tagged commit | `v1.0.0` | |

M4.3, state after the review (2027-01-01): every defence of T1 to T13 names its test in
[security-and-privacy.md](security-and-privacy.md) 2.1; the findings are built or corrected there, the corrections
wait for the owner's confirmation in the decision log. Two points stay **open** and are not an agent's to do, because
only the friend handles his real data:

- `./dev migrate-check <his dump> < his recovery kit`, run by him (or with him) on his machine, with the version to be
  released; it prints no data. How: wiki, Updates, "Check an update on your own data".
- A full restore of his backup on a second machine, as the wiki's Backups, "Try a restore once" describes.

M4.5 waits for both.

## Coverage

Every requirement and the steps that deliver it.

| ID | Steps | ID | Steps | ID | Steps |
|---|---|---|---|---|---|
| R-01 | M1.5, M1.6 | R-20 | M1.5, M1.7 | R-39 | M1.11, M1.12, M1.13, M2.7 |
| R-02 | M1.5 | R-21 | M1.9, M2.2 | R-40 | M1.10, M2.7, M3.4 |
| R-03 | M1.5 | R-22 | M1.3, M1.12 | R-41 | M1.5 |
| R-04 | M1.6, M1.14 | R-23 | M1.8 | R-42 | M0.5 |
| R-05 | M1.7, M4.2 | R-24 | M1.4, M1.8, M1.12 | R-43 | M0.16, M0.17, M1.6, M1.9, M2.3, M3.3 |
| R-06 | M1.8 | R-25 | M1.8, M1.9 | R-44 | M0.8, M0.10, M0.11, M0.12, M0.13 |
| R-07 | M1.8 | R-26 | M1.3, M1.8 | R-45 | M0.15, M1.1, M4.3 |
| R-08 | M1.8, M1.12 | R-27 | M2.1, M2.2 | R-46 | M0.6, M0.16, M4.3 |
| R-09 | M1.9, M1.14, M2.6 | R-28 | M2.2, M2.3 | R-47 | M0.1, M0.19, M4.4 |
| R-10 | M1.8, M1.9, M2.3 | R-29 | M2.2, M2.3 | R-48 | M0.2, M0.14, M0.14b, M0.19, M4.4 |
| R-11 | M2.2, M2.3 | R-30 | M2.2, M2.3, M2.7 | R-49 | M0.9, M0.13, M1.2, M4.3 |
| R-12 | M2.5, M2.8, M4.1 | R-31 | M1.3, M2.3, M2.6 | R-50 | M0.7, M0.16, M0.19, M4.3 |
| R-13 | M2.2, M2.8 | R-32 | M3.1, M3.2 | R-51 | M0.17 |
| R-14 | M2.2, M2.3 | R-33 | M3.1, M3.3 | R-52 | M1.5, M1.6, M2.2 |
| R-15 | M3.2, M3.3, M3.4 | R-34 | M3.1, M3.3 | R-53 | M3.1, M3.2 |
| R-16 | M1.3 | R-35 | M3.1, M3.3 | R-54 | M1.6, M2.3, M2.4 |
| R-17 | M1.3 | R-36 | M3.1, M3.3 | R-55 | M3.3 |
| R-18 | M1.5, M1.12 | R-37 | M3.2 | R-56 | M1.5, M2.5 |
| R-19 | M1.5, M1.12 | R-38 | M3.2 | | |

Check, run from `concept/` after every change of the plan: it reads the "Covers" column of every step and
compares it with the requirement IDs of `requirements.md` and with the table above.

```sh
python3 - <<'EOF'
import re
plan = open('build-plan.md').read()
ids = sorted(set(re.findall(r'^\| (R-\d\d) ', open('requirements.md').read(), re.M)))
steps = {m.group(1): set(re.findall(r'R-\d\d', l.split('|')[-2]))
         for l in plan.splitlines() if (m := re.match(r'\| (M\d\.\d+) \|', l))}
table = plan.split('## Coverage')[1].split('## Risks')[0]
cells = [c.strip() for l in table.splitlines() if l.startswith('| R-') for c in l.strip('|').split('|')]
ok = True
for r in ids:
    actual = {s for s, v in steps.items() if r in v}
    named = set(re.findall(r'M\d\.\d+', cells[cells.index(r) + 1])) if r in cells else set()
    if not actual or actual != named:
        ok = False
        print(r, 'steps:', sorted(actual), 'table:', sorted(named))
print(len(ids), 'requirements,', len(steps), 'steps,', 'consistent' if ok else 'NOT consistent')
EOF
```

## Risks and how the plan answers them

| Risk | Answer |
|---|---|
| The port from Gefuel drags in fuel-specific code | M0 steps port one part at a time, each with its tests; the route test and `repo-check` catch leftovers |
| Real data arrives before the protection is complete | Field encryption is M1.1 and encrypted backups M0.15, both before any domain table; go-live checklist in M1.14 |
| Old numbers (per brand and calibre) under the new rule (per product) | Imported numbers are kept; duplicates within a product are resolved in the preview; M1.12 tests it with a fixture counted the old way. One thing stays for the friend to decide (F-46): a new box can get a number that an old box of the same brand and calibre, but another load, already carries |
| The products of the import depend on how consistently the descriptions were typed | The wizard has a step that groups near-identical descriptions and lets the user confirm or split (M1.12, M1.13) |
| The real file behaves differently from the invented fixtures | The fixtures copy its structure and size; nobody but the friend sees the real file, so the first real import is a preview on his instance with the owner at hand, and undo exists |
| A draft on the device is mistaken for a saved session | The form shows "nicht gespeichert" until the server confirms; the overview lists an open draft |
| The settlement rules are still moving (F-41, F-42, F-47) | They are parameters of `calc` (rate per weapon per event, split per line, the switch), not structure; the defaults are built and a changed answer changes a default |
| The short gate gets slow | Its duration is printed per part; browser tests run by area; anything wide runs on GitHub |
