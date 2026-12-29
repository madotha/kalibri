# Architecture

## 1. Stack recommendation

**Recommended: the Gefuel stack.** Rust with Axum as an API-first backend, a SvelteKit (TypeScript) static PWA
served by the backend, PostgreSQL, one hardened Docker image on GHCR. The foundation (everything that is not about
fuel) is taken over from Gefuel instead of being written again.

### Comparison

| Criterion | A. Small (Python, Flask, SQLite, server-rendered pages) | B. Like Gefuel (Rust/Axum, SvelteKit PWA, PostgreSQL) |
|---|---|---|
| Time to the first screen from zero | Short | Long from zero, **short with Gefuel's foundation** |
| Sign-in (password, TOTP, OIDC, break-glass, step-up, throttling) | Exists in a smaller project of the owner in a simpler form; would be adapted | Exists in Gefuel, tested at API and browser level; taken over |
| Phone entry at the range | Server-rendered forms; every tap is a round trip | App-like forms, steppers and pickers exist as components |
| Drafts that survive a lost connection; fast keyboard entry of many lines | Would be hand-written script on top of server pages | Natural in a client-side app |
| Stock ledger, numbering, settlement | SQLite does it; one writer at a time is fine for one user | PostgreSQL does it with row locks, constraints and exact integers; compile-time checked queries |
| Encryption of class A fields | Either stack can do it in the application | In the application; mature Rust crates |
| Calculation shared between server and browser preview | Two implementations in two languages either way | Same; Gefuel's shared test vectors pattern (`testdata/calc`) is reused |
| Operations on the friend's own server | One container, one file to back up | Two containers and a backup service, but one `compose.yaml` that generates its secrets; exists and is tested |
| Checks and release | Would be set up again | `dev` script, repo checks, push hook, CI, image and release workflows exist |
| Owner's familiarity | Known | Known and current |
| Risk | Outgrowing it (settlement matrix, import wizard, desktop entry) and rewriting | More moving parts than one user strictly needs |

Decision: **B**. The work that makes this app safe (sign-in, access layer, headers, hardening, checks) is the
expensive part and is already done and tested in Gefuel. The friend's answers made the app smaller (one user, no
offline sync, no files), which makes A look closer than before; it still loses because that foundation would have
to be built and tested again, and because install and update on his server are already one command with B.

### What is taken from Gefuel, and what is not

| Taken over (adapted, renamed) | Left behind |
|---|---|
| `dev` script, dev containers with pinned versions, compose files, Dockerfiles, `init` and `backup` services | Vehicles, fuel stops, consumption and price calculations |
| Config, logging, error type, health check, static serving, security headers and CSP, cache rules | Stations, maps, map tiles, OpenStreetMap data, the stations workflow |
| Users, sessions, CSRF, throttling, TOTP with recovery codes, OIDC with break-glass, invitations, admin user list, first-run wizard, `admin` subcommands, audit log | Exchange rates (ECB), fuel price links |
| Central access layer with the deny-by-default route test; OpenAPI document and generated TypeScript types | Vehicle sharing, roles per vehicle, share links |
| Frontend shell: design tokens, UI components, toasts, session store, i18n with the key-parity test, theme, PWA manifest and service worker with update prompt, **pull to refresh** | API tokens and the widget API |
| Test base: API harness with a fresh database per test, Playwright projects, axe, the 44 px helper, the CSP and third-party request guards | The offline outbox and its sync |
| `repo-check.sh`, `pre-push` hook, `release-gate.sh`, `smoke.sh`, `upgrade-api.sh`; workflows `checks`, `image`, `release`, `rebuild`, `wiki` | Gefuel's import, wiki content, screenshots, name and logo |

Gefuel is AGPL-3.0-or-later and has the same owner, so its code can be copied; this repo takes the same licence
([repo-and-process.md](repo-and-process.md) 8). The copy is made from Gefuel's current `main` (not from its first
release), then cut down. From then on the two projects are separate; a fix that matters to both is ported by hand.

Invitations and the admin user list come with the account system and stay: removing them would cost as much as
keeping them, and a second account (for a test, or another person's own inventory) is then not blocked. Nothing is
built on top of them.

## 2. Components

| Component | What | Why |
|---|---|---|
| `app` container | One Rust binary: JSON API under `/api/v1`, the static PWA, background jobs (trash clean-up, session clean-up, audit retention) | One process to run, update and secure |
| `db` container | PostgreSQL 18, pinned by minor version and digest | Constraints, row locks, native `uuidv7()` |
| `init` container (one-shot) | Owners of the bind-mounted folders, writes `secrets/db_password` unless it exists | The hardened containers cannot fix owners themselves |
| `backup` container | Nightly `pg_dump` piped through `age`; prunes to 30 daily and 12 monthly | Encrypted backups from the first day ([security-and-privacy.md](security-and-privacy.md) 5). Its image is the database image plus `age`, built and published with the app image |
| Reverse proxy or VPN | Not part of the app | The installer's choice (section 3) |

The app keeps no state on disk except `secrets/`; everything else is in PostgreSQL, and the app stores no files at
all. *Why: a backup is one dump.*

Crates: `calc` (pure calculations: cost of rounds, largest-remainder split, settlement, oldest-first allocation;
no I/O, no floating point), `crypto` (key slots, field encryption, keyed hash; no I/O besides the key file) and the
server binary `kalibri`.

## 3. Deployment

The friend runs the instance on his own server. Install and update must be simple (R-48).

### Install and update

- Install: `compose.yaml` alone in an empty folder and `docker compose up -d`: no settings needed. The first start
  generates `secrets/` (`db_password`, `secret_key`, `data_key` from M1.1, the backup key pair), creates `postgres/` and
  `backup/` next to `compose.yaml`, and prints the first admin password once to the log. The app answers on
  `http://127.0.0.1:8080`.
- Update: `docker compose pull && docker compose up -d`. The app migrates its database at the start. Instances
  follow a major-version image tag, so a breaking release never arrives with a plain pull.
- Every release must start on the previous release's database and the previous release on the new one
  (`./dev upgrade-check`), so an update can be taken back.
- The wiki has one page for each of: install, reach it from the phone, backup and restore, update.

What his server is (hardware, system, Docker, reachable from outside) is still open
([open-questions.md](open-questions.md), F-43); the image is built for amd64 and arm64, so a small ARM board or a
NAS works as well as a PC.

### Shapes

| Shape | How | For |
|---|---|---|
| A. Local only (default) | Port on `127.0.0.1` | Trying it; one desktop |
| B. Home network | `KALIBRI_BIND` to the LAN address, behind a reverse proxy with HTTPS and a certificate for a local name | PC and phone at home. Sessions are typed at home after the range |
| C. VPN | As B; the phone reaches it through WireGuard or a similar VPN | Logging at the range where there is signal, without exposing anything |
| D. Internet | Reverse proxy with HTTPS, `PUBLIC_URL` set, `TRUSTED_PROXIES` set, second factor required | Only by decision of the installer; the guide lists what it exposes |

A PWA needs HTTPS to be installable and to run its service worker, also inside the home network: shape B is
therefore not "just open the port", and the wiki page shows the shortest way to a certificate for a local name.

`PUBLIC_URL` must be `https://` except for localhost; the app never trusts the `Host` header; `X-Forwarded-For` only
from `TRUSTED_PROXIES`. All as in Gefuel. To try it at home without HTTPS, `PUBLIC_URL` may also be `http://` at a
private IP address (M0.14b, as Gefuel 0.13.2): unencrypted, no installed app, `X-Forwarded-For` ignored, no single
sign-on ([security-and-privacy.md](security-and-privacy.md) 4.1 "Without HTTPS").

### Hardening

As in Gefuel: distroless base pinned by digest, non-root, `read_only`, `cap_drop: [ALL]`, `no-new-privileges`,
`tmpfs` for `/tmp`, memory and PID limits, health check as a subcommand, database on an internal network.
`./dev e2e` checks these properties on the running containers.

Built in M0.14 (ported from Gefuel 0.13.2):

| Part | What |
|---|---|
| Image (`deploy/docker/Dockerfile`) | Three stages: the SvelteKit build (Node), the release build of `kalibri` (Rust, queries from `backend/.sqlx`), and `gcr.io/distroless/cc-debian13:nonroot` with only `/app/kalibri` and `/app/public`. All bases pinned by tag and digest, the same Node and Rust as the dev images. User `65532:65532`, no shell, `HEALTHCHECK` runs `kalibri healthcheck` |
| `init` | The PostgreSQL image as root with only `CHOWN`, `DAC_OVERRIDE`, `FOWNER`, no network: `postgres/` → `70:70` mode 700, `secrets/` → `65532` mode 711, `secrets/db_password` written once (32 letters and digits, or `DB_PASSWORD`), `70:65532` mode 440. Changes nothing when everything is in place, so it runs at every `up` |
| `app` | `read_only`, `tmpfs /tmp` (16 MB), `cap_drop: [ALL]`, `no-new-privileges`, user `65532`, no core dumps, 256 MB, 128 processes; on `web` and `internal`; port `${KALIBRI_BIND:-127.0.0.1}:${KALIBRI_PORT:-8080}`; `secrets/` is its only writable folder (`secret_key`, generated at the first start, mode 600) |
| `db` | PostgreSQL 18 pinned like the dev database, user `70`, `read_only` with `tmpfs` for `/tmp` and `/run/postgresql`, `cap_drop: [ALL]`, `no-new-privileges`, 512 MB, 200 processes; only on `internal` (`internal: true`), never published |
| Networks | `web` and `internal` with explicit private subnets (`KALIBRI_SUBNET`, `KALIBRI_INTERNAL_SUBNET`, documented as changeable); `TRUSTED_PROXIES` defaults to the `web` subnet, which is where a proxy on the host (through the bridge gateway) or in a container on `web` comes from |
| Install, update | Install: `compose.yaml` alone, `docker compose up -d`. Update: `docker compose pull && docker compose up -d`. The image tag `0` follows the newest 0.x release (`KALIBRI_VERSION`, `KALIBRI_IMAGE`) |

Added in M0.15 ([security-and-privacy.md](security-and-privacy.md) 5):

| Part | What |
|---|---|
| Backup image (`deploy/docker/backup.Dockerfile`) | The `db` image (same tag and digest) plus `age` 1.4.0 (release archive pinned by SHA-256 per architecture, fetched in a pinned curl stage) and `kalibri-backup` (`deploy/docker/backup.sh`); user `70:70`; built by `./dev image` as `kalibri-backup:dev`; `KALIBRI_BACKUP_IMAGE` names another (tag `0` and `KALIBRI_VERSION` as the app) |
| `init` | Now runs the backup image (for `age-keygen`); also gives `backup/` to `70:70` mode 700 and makes the backup key pair once (`secrets/backup_identity` 0400 and `secrets/backup_recipient` 0444, both owned by the app) unless `KALIBRI_BACKUP_RECIPIENTS` is set |
| `backup` | `read_only`, `tmpfs` for `/tmp` (8 MB) and for `/var/lib/postgresql` (the base image declares a volume there; the tmpfs keeps Docker from making an anonymous one), `cap_drop: [ALL]`, `no-new-privileges`, user `70`, no core dumps, 256 MB, 64 processes; only on `internal`, no port; `backup/` its only writable folder, `secrets/` read-only; health check `kalibri-backup health` |

## 4. Backend

| Topic | Decision |
|---|---|
| API | JSON under `/api/v1`; resources: `items` (with `accessories` and `mount` under an item), `ammo-types`, `ammo-boxes`, `purchases`, `movements`, `sessions`, `events`, the lists, `import`, `export`, `stats`, plus Gefuel's `auth`, `me`, `admin` |
| Contract | OpenAPI document generated from the code (`utoipa`) and committed as `backend/openapi.json`; TypeScript types generated from it (`openapi-typescript`); `./dev openapi` writes both; a unit test (`./dev test`) fails when the document differs from the code, and `./dev check` when the types differ from the document. The app does not serve the document (Gefuel does, publicly): nothing at runtime needs it, and it would be one more public route |
| Database access | `sqlx` with compile-time checked queries and migrations; query metadata committed for offline builds |
| Transactions | Every booking (purchase, session, adjustment, import batch) is one transaction. Order of locks: product row, then boxes by ID, so two bookings cannot deadlock |
| Idempotency | Creating a session takes the `client_id` of its draft; sending it twice creates it once |
| Concurrency | `version` per row; a stale update is a `409` with the current row |
| Errors | One error type; field errors by name; no row contents in messages |
| Import | XLSX read on the server with a read-only parser (`calamine`), in memory, with limits; the server keeps the read file in memory for the wizard (one per session, at most 4, 30 minutes idle; M1.11), the browser keeps the mapping and sends it for preview and commit |
| Export | CSV and XLSX (`rust_xlsxwriter`, no default features, in memory), JSON; made per request and sent, never stored (M1.10, `src/export/`, `api/export.rs`) |
| Jobs | In the app process on a timer: trash older than 30 days, ended sessions, audit entries older than 400 days |
| Admin CLI | `kalibri admin …`: list the accounts, reset a password or second factor, list key slots, rotate keys. Checking and restoring a dump is `kalibri-backup check` and `restore` in the backup image (M0.15), which has the PostgreSQL tools |

## 5. No offline mode, but drafts

Decided 2026-12-27 (F-17): no offline capture, no sync. Without signal the friend types the session at home, and
long sessions at the PC anyway.

| Considered | Verdict |
|---|---|
| Outbox on the phone with sync (as Gefuel does for fuel stops) | No: it needs pick lists stored on the phone, conflict rules for stock, and tests for all of it, for a case the user does not have |
| Full offline copy | No, for the same reasons, more so |
| **Draft on the device** | **Yes**: every form keeps what was typed in the browser's storage until it is saved or discarded |

What the draft does and does not do:
- It survives a lost connection, a reload, a pull to refresh, a closed tab and a locked phone.
- It is one draft per form kind and device, not a queue. Saving needs the server.
- Starting a session without a connection works only as far as the pick lists were loaded on that page before;
  the app does not promise more.
- It holds no class A ([security-and-privacy.md](security-and-privacy.md) 6) and is deleted on sign-out.
- A session draft carries its `client_id`, so "save" after a timeout cannot book twice.

The service worker still makes the app open without a connection (to its shell and the draft), and shows that the
server is not reachable.

## 6. Languages and formats (R-42)

| Topic | Decision |
|---|---|
| Languages | German and English from the first screen; German is the source language and the fallback. Messages in `frontend/messages/de.json` and `en.json` (Paraglide, as in Gefuel); a test fails when the key sets differ |
| German | Swiss standard German: "ss" instead of "ß", neutral wording without "Sie/du" where possible, else "du" |
| Server texts | The server sends codes, never sentences; the browser translates. The first-run log line and the CLI are English |
| Seeded lists | Categories and common calibres are seeded in the language chosen in the wizard and are ordinary rows afterwards |
| Numbers | `de-CH` in both languages: `1'234.50`, grouped with the plain apostrophe whatever the browser's ICU writes; the keypad accepts comma and point, and a single one is always the decimal separator; money always with two decimals, price per round with three |
| Dates | `26.12.2026` in German, `26 Dec 2026` in English; ISO in exports |
| Currency | CHF only, written "CHF 12.50" |
| Glossary | The terms of [README.md](README.md) are binding for the German interface (confirmed by the friend) |

## 7. Frontend

| Topic | Decision |
|---|---|
| Build | SvelteKit with the static adapter; client-side routing; no server-side rendering |
| Layout | Phone: bottom navigation, sheets for pickers. Desktop: side bar, tables with keyboard entry (session lines, settlement matrix, lists, import) |
| Design | Tokens, colours, logo and icon from [design/](design/); light and dark, following the system; the system's font stack, no font files |
| Components | Gefuel's set, plus: stepper with chips, picker with create and type-ahead, masked value, money field with the per-box/per-round toggle, box allocation list, editable table with keyboard navigation (session lines, participant matrix), draft store |
| Calculation preview | The browser shows costs and splits live with a TypeScript copy of `calc`, held to the same test vectors; the server's result is what is stored |
| PWA | Installable; opens without a connection to the shell, which says so; update prompt; no `/api` response in any cache. Built in M0.17 from Gefuel 0.13.2: manifest (name "Kalibri", nothing about weapons) and icons drawn from `design/logo-kalibri-icon.svg` (`./dev npm run icons`, committed); the service worker keeps `index.html` and the build's and static files of its version, nothing fetched later (`frontend/src/lib/pwa/cache-rules.ts`), fetches the shell again with each page load so new headers arrive, and waits until the person asks before a new version takes over. It is registered by the app, only where `canInstall()` allows: not over plain HTTP at a private address |
| Pull to refresh (R-51) | In the installed app (`display-mode: standalone`, or opened from an iPhone's Home Screen), pulling down on a page loads its data again in place. Built in M0.17 as in Gefuel: passive touch events; not on the sign-in, first-run and invitation pages, not under an open dialog or from a focused field; typed text and unsaved choices stay. A page with data of its own names its load with `onPullRefresh()`. It needs no service worker, so it also works over plain HTTP where the page opens without the browser's bars; in a browser tab the browser's own gesture stays |
| Accessibility | axe checks in the browser tests; labels on every control; focus order; contrast in both themes; nothing that depends on colour alone (low stock has an icon and a word) |

## 8. Testing and CI

Follows the owner's rule: each behaviour once, at the lowest level that can catch the bug.

| Level | What is tested there |
|---|---|
| Unit (`calc`, `crypto`, frontend helpers) | Cost of rounds, largest remainder, every split, preparation with and without "mich einbeziehen", the reference settlement, oldest-first allocation with override and shortage; encrypt/decrypt, tampering, wrong key, value moved to another row, key slots, rotation; draft store (save, restore, clear, no class A) |
| API (real PostgreSQL, a fresh database per test) | Every route: validation, access (a second user gets `404` everywhere; the route test fails for an unguarded route), numbering per product under concurrency, the ledger invariant after every booking path, session edit and delete, double submit, import preview/commit/undo with the old numbering, export contents and formula neutralising, step-up, sign-in, throttling, audit entries, no class A in list responses or logs |
| Browser (Playwright) | Only what needs a browser: the phone flows (purchase, session) on a phone size, the desktop entry of a session and a settlement with the keyboard, targets of 44 px, axe, masked values and discreet mode, CSP and no third-party request, the wizard, a draft surviving reload and pull to refresh. Other sizes and browsers check only what differs there |
| Image | Smoke test against the built image, hardening properties, install from an empty folder, backup and restore with and without the data key, upgrade and way back |

The API tests of a crate are one test program, `tests/server/main.rs` with one `mod` line per test file next to it,
not one program per file: much less compiling and linking, and the tests share the processor until the end.

Browser tests run against the production image on an install with a fresh database per test file
([repo-and-process.md](repo-and-process.md) 6), on two projects: `phone` (360 px wide, WebKit) and `desktop`
(Chromium). The short gate runs the phone only; the desktop, where the engine and the wide layout can differ, is part
of the full check.

Runs: `./dev check` (seconds to a minute), `./dev test` (leaves out ignored tests: the wall-clock timing with real
Argon2, run by `./dev ci --full`), `./dev ci` (the short gate before a merge: all checks, of
the browser tests the core and what the change touches), `./dev ci --full` on GitHub-hosted runners after every push
to `main` and for a release. Security and data-loss tests are part of every gate. No retries: a test that fails
sometimes is a bug. The duration of `./dev ci` is printed; when it grows clearly, the step that grew is named and
fixed.
