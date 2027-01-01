# Repo and process

The repository is public and must be installable on any machine. Nothing in it says who built it, for whom, or
where it runs. This app adds one rule to those of its siblings: **no real inventory data, ever**, not in tests, not
in screenshots, not in an issue, not in a commit message.

## 1. What never enters the repository

| Never | Instead |
|---|---|
| Real names, e-mail addresses, the friend's identity, names of participants, buyers and lenders | The pseudonym of the local git config; invented names in demo data ("Person 1", "Alex Muster") |
| Hostnames, domains, IP addresses, ports of an install, home paths, mounted shares | `.env` (ignored) with `.env.example` (committed); chat or the local `TODO.md` |
| Real serial numbers, the friend's Excel files or anything copied from them, real purchase data, the names of the shops and ranges he uses | Invented demo data in `testdata/`; serial numbers of the form `DEMO-0001`; invented vendors and places ("Musterwaffen AG", "Schiessanlage Beispiel") |
| Secrets: keys, passwords, tokens, the recovery kit | `secrets/` and `.env`, both ignored |
| Database dumps, backups, exports, import files | Ignored patterns below; real dumps are tried outside the checkout |
| Screenshots with real data | `./dev pictures` (M4.4, `frontend/tests/pictures.shots.ts`) takes them from the demo seed (`kalibri admin demo-seed <user>`, M1.14) into `docs/wiki/images/` |

The friend's sample files are analysed outside the repository; his real file never leaves his own instance. The
import tests use files generated from invented data by a script (`scripts/make-import-fixtures`), with the same
headers, size and oddities as the real one (box numbers counted per brand and calibre included). Decided in M1.11:
the files in `testdata/import/` are committed (so a test needs no build step and a change shows in the diff); their
content is written by `backend/crates/kalibri/tests/server/import_fixtures.rs`, and an API test fails while the
committed files differ from it. `repo-check.sh` reads CSV files byte-wise, so a Windows-1252 fixture is checked too. M1.12
adds two box files: one numbered per brand and calibre that imports with every number unchanged, and a small one
with a number twice within a product.

## 2. Layout

```
backend/              Cargo workspace
  crates/calc/        pure calculations (no I/O, no floating point)
  crates/crypto/      key slots, field encryption, keyed hash
  crates/kalibri/     the server binary
  migrations/         sqlx migrations
  .sqlx/              query metadata for offline builds (committed)
  deny.toml           licence and advisory policy
  openapi.json        generated, committed (./dev openapi)
frontend/             SvelteKit app
  messages/           de.json, en.json
  src/                routes, lib (api, calc, drafts, ui, …), service worker
  tests/              Playwright; areas.txt maps test files to areas
testdata/
  calc/               shared test vectors (JSON) for Rust and TypeScript
  import/             generated import fixtures (invented)
deploy/
  compose.yaml        the install: init + app + db + backup; also a release asset
  compose.dev.yaml    dev stack and tool containers
  compose.e2e.yaml    overlay for ./dev e2e
  .env.example        settings of an install (release asset env.example)
  docker/             Dockerfile, backup.Dockerfile with backup.sh, rust.dev.Dockerfile, node.dev.Dockerfile
.github/              actionlint.yaml, ISSUE_TEMPLATE/; workflows/: checks, image, release, rebuild, wiki
concept/              this concept (source of truth)
docs/                 logos; wiki/: the pages of the GitHub wiki, their screenshots in images/
scripts/              repo-check.sh, hooks/pre-push, release-gate.sh, smoke.sh, browser-tests.sh,
                      upgrade-api.sh, wiki.sh, ci-volumes.sh, npm-licences.mjs, make-import-fixtures
dev                   the one helper script
.env.example          every development setting, with comments
CHANGELOG.md  CLAUDE.md  LICENSE  NOTICE  README.md  SECURITY.md
```

## 3. `.gitignore`

```gitignore
# Keep this repo generic: nothing machine-specific, personal or secret.

# Local, machine-specific configuration and overrides
config.env
docker-compose.override.yml
compose.override.yaml
*.local
*.local.*
local/
.claude/settings.local.json
.claude/worktrees/

# Secrets
.env
.env.*
!.env.example
*.key
*.pem
*.age
secrets/
recovery-kit*
kalibri-backup-key*

# Runtime data of an install next to its compose.yaml
/deploy/postgres/
/deploy/backup/
/deploy/secrets/
# Test installs of ./dev e2e (removed at the end; ./dev clean removes leftovers)
/.e2e/
data/
*.db
*.db-*
*.sqlite
*.sqlite3
*.dump
*.dump.age
*.sql
!backend/migrations/*.sql
logs/
*.log

# Real-world data: spreadsheets, exports, imports, scans. Fixtures are generated into testdata/.
*.xlsx
*.xlsm
*.xls
*.ods
*.csv
*.tsv
*.pdf
!testdata/**/*.xlsx
!testdata/**/*.csv
/import/
/export/
# The JSON export of the app (kalibri-alles-…, kalibri-all-…).
kalibri-alles-*.json
kalibri-all-*.json
/private/

# OS and editor files
.DS_Store
Thumbs.db
.vscode/
.idea/

# Personal TODO list (local only)
TODO.md

# Build output and dependencies
backend/target/
frontend/node_modules/
frontend/build/
frontend/.svelte-kit/
frontend/test-results/
frontend/playwright-report/

# Local list of forbidden strings for scripts/repo-check.sh (names, hosts, shops, serial numbers)
.repo-check.local
```

## 4. `.env.example` keys

Development file in the repository root; `deploy/.env.example` holds the same server keys for an install, grouped
from "try it" to a full setup. Every key gets a comment in the step that introduces it.

| Key | Default | Meaning |
|---|---|---|
| `DEV_DB_NAME`, `DEV_DB_USER`, `DEV_DB_PASSWORD` | `kalibri`, `kalibri`, `change-me-dev-only` | Throwaway development database |
| `DEV_PORT` | `8080` | Host port of `./dev serve`, bound to `127.0.0.1` |
| `DATABASE_URL` | unset | Only to point the server at another PostgreSQL |
| `COMPOSE_PROJECT_NAME` | unset: `kalibri-dev`, in a git worktree `kalibri-dev-<folder>` | Name of the dev containers, volumes and network |
| `DEV_SUBNET` | unset: a `/24` per project name from the range in `dev` | The checkout's range: the dev network takes its first half, the test install of `./dev e2e` the second (its `web` and `internal` networks); every Docker network has an explicit one |
| `CARGO_BUILD_JOBS`, `DEV_RUST_CPUS`, `DEV_RUST_MEMORY`, `DEV_NODE_CPUS`, `DEV_NODE_MEMORY` | `4`, `4`, `4g`, `2`, `2g` | Limits of the tool containers |
| `DEV_MIN_FREE_GB` | `8` | Heavy commands refuse to start with less free space on Docker's disk |
| `DEV_CI_WARN_MIN`, `DEV_CI_MOST_MIN` | `15`, `20` | Test time of `./dev ci` above which it warns (minutes) |
| `DEV_QUEUE_WARN_MIN`, `KALIBRI_LOCK_DIR` | `30`, `~/.cache/kalibri-dev` | One heavy command at a time, first come, first served (`./dev queue`); `fmt` does not wait (section 6) |
| `PUBLIC_URL` | `http://localhost:8080` | The one public origin; `https://` except for localhost and, unencrypted, an IP address of a private network (RFC 1918, `fc00::/7`; no single sign-on, `TRUSTED_PROXIES` ignored) |
| `BIND_ADDR` | `0.0.0.0:8080` | Inside the container |
| `KALIBRI_BIND`, `KALIBRI_PORT` | `127.0.0.1`, `8080` | Where compose publishes the port |
| `TRUSTED_PROXIES` | empty; in `compose.yaml` the `web` network (`KALIBRI_SUBNET`) | CIDR ranges whose `X-Forwarded-For` is trusted; no effect while `PUBLIC_URL` is `http://` at a private address |
| `LOG_LEVEL`, `LOG_FORMAT` | `info`, `json` | `error` to `trace`; `json` or `text` |
| `SECRET_KEY` | public development key, accepted on localhost only | Protects second factors; else read from or generated into `secrets/secret_key` |
| `DATA_KEY` | public development key, accepted on localhost only | The key file that opens the data key of the encrypted fields (`file` slot); else read from or generated into `secrets/data_key` at the first start; must differ from `SECRET_KEY` |
| `SECRETS_DIR` | `/secrets` | Generated keys, and `db_password` written by the install's `init` |
| `DATABASE_PASSWORD` | unset: `SECRETS_DIR/db_password` if there is one | Password of the database user when `DATABASE_URL` holds none |
| `DB_PASSWORD` | unset: `init` generates `secrets/db_password` | Install only: the database password, passed to the database and as `DATABASE_PASSWORD` to the app |
| `INITIAL_ADMIN_PASSWORD` | empty | Password of the first `admin` (must be changed at the first sign-in). Empty: a random one is printed once to the log. Ignored once there is an account |
| `REQUIRE_SECOND_FACTOR` | unset | Unset: the instance setting decides (on by default); `off` forces it off for an instance that is local only |
| `OIDC_ISSUER`, `OIDC_CLIENT_ID`, `OIDC_CLIENT_SECRET`, `OIDC_NAME`, `OIDC_SIGNUP` | empty | Single sign-on; off unless the first three are set; sign-up `invited` |
| `KALIBRI_BACKUP_RECIPIENTS` | empty | `age` public keys for the dumps, comma-separated; empty: `init` generates a key pair (`secrets/backup_identity`, `secrets/backup_recipient`) |
| `BACKUP_HOUR` | `3` | Hour of the nightly dump (UTC, 0 to 23) |
| `BACKUP_KEEP_DAILY`, `BACKUP_KEEP_MONTHLY` | `30`, `12` | How many daily dumps, and first dumps of a month, are kept (`BACKUP_KEEP_MONTHLY=0`: none) |
| `POSTGRES_PATH`, `BACKUP_PATH`, `SECRETS_PATH` | `./postgres`, `./backup`, `./secrets` | Bind mounts of an install |
| `KALIBRI_SUBNET`, `KALIBRI_INTERNAL_SUBNET` | private ranges in `compose.yaml`, changeable | Explicit subnets of the install's networks `web` and `internal` |
| `KALIBRI_VERSION`, `KALIBRI_IMAGE`, `KALIBRI_BACKUP_IMAGE` | `0`, `ghcr.io/…/kalibri:<version>`, `ghcr.io/…/kalibri-backup:<version>` | Images of the install: the tag follows the newest 0.x release; a full version pins it; `KALIBRI_IMAGE` and `KALIBRI_BACKUP_IMAGE` name self-built images |
| `DEFAULT_LANGUAGE` | `de` | Language of the instance at the first start (`de` or `en`), for everyone who has not picked one; afterwards the instance setting decides |

There is no key that turns on a third-party request.

## 5. Checks before anything becomes public

| Check | What it does |
|---|---|
| Local git identity | A fresh clone gets `git config user.name` and `user.email` set to the pseudonym before the first commit; `./dev hooks` refuses to install when the local identity is unset; `repo-check.sh` fails when the last commits carry another identity |
| `scripts/repo-check.sh` | No secrets (private keys, token formats, real-looking passwords, `age` secret keys); no machine-specific strings (home paths, private IPv4 addresses, plus the ignored `.repo-check.local` with one regular expression per line for names, hosts, shops, ranges and real serial numbers); no spreadsheet anywhere in the checkout and no dump or PDF that could be committed, except in `testdata/`; in `testdata/` (spreadsheets unpacked) a serial number field or CSV column is empty or starts with `DEMO-`, and no value looks like a serial number (1 to 4 capitals followed by 4 or more digits); the last commits carry the local git identity; workflows pinned by SHA with top-level `permissions:` and no `pull_request_target`; released migrations unchanged; versions in `Cargo.toml`, `package.json` and `CHANGELOG.md` agree; no dead link in `README.md` and `docs/wiki/`. A line may carry `repo-check: allow` |
| `scripts/hooks/pre-push` | Installed by `./dev hooks` (before M0.2: copied by hand). Only `main` and tags may be pushed; `main` only when its tree has passed `./dev ci` (recorded by tree hash). For a commit without `./dev ci` (before M0.7; the hook looks for the name of the record file in `dev`): only `main`, from a clean checkout that passes `repo-check.sh` |
| Branches | `main` is the only branch on GitHub. Work happens on local branches that are never pushed, and reaches `main` by squash merge; the squash commit body is the description a pull request would have |
| Pushing | Never without the owner's OK; first show `git log origin/main..main` and `git diff --stat` |
| GitHub settings | Dependabot alerts on, but no Dependabot pull requests (version or security updates) and no `dependabot.yml`: they would create branches on GitHub, and only `main` is there; alerts are answered on a local branch like any change. Secret scanning with push protection on; issues on with a template that says "never post real serial numbers or inventories" (its config links the private report); private vulnerability reporting on (`SECURITY.md`); the workflow token read-only by default (each job asks for more in its `permissions:`); the two packages on GHCR public (the install pulls them without signing in; `upgrade-check` pulls the previous release) |

## 6. Tests and CI

The levels and what each tests: [architecture.md](architecture.md) 8. The short run leaves out a browser test file that skips itself on the phone as a
whole (a line starting `test.skip(({ isMobile }) => isMobile,`), so no database is set up for it.

| Run | When | Content |
|---|---|---|
| `./dev check` | While working | Formatting, linters (no floating point in the calculations: `scripts/float-check.sh`, ESLint), type checks, `sqlx prepare --check`, TypeScript types up to date with the committed OpenAPI document, i18n key parity, repo checks, `actionlint` |
| `./dev test` | While working | Unit and API tests (one fails while the committed OpenAPI document is stale), frontend unit tests, frontend build |
| `./dev ci` | Before every squash merge | `check` + `test` + dependency audit + image with smoke and hardening checks + `upgrade-check` + `restore-check` + the browser tests that matter for the change (`frontend/tests/areas.txt`), on the phone |
| `./dev ci --full` | GitHub (`checks.yml`), after every push to `main`, every night and by hand; required green for a release | The same with the tests marked ignored (real Argon2 timing), every browser test on phone and desktop, natively on amd64 and on arm64 |
| Nightly on GitHub | | The full check again: new advisories (`audit`), base images that moved under their tags |
| Weekly on GitHub | | `rebuild.yml`: the newest release on the newest digests of its base images (section 7) |

Each part of `ci` joins with the step that builds it. Since M0.7: tool images, `check`, `test` and `audit`;
`--full` adds `cargo test -- --include-ignored`: the sign-in timing with real Argon2, a wall-clock test that the
short run and `./dev test` leave out (the short run checks that every refused sign-in computes exactly one hash).
Since M0.19 GitHub runs it (`checks.yml`, below); before that it was run by hand. Since M0.14 both runs also build
the production image (`./dev image`, a build step) and run `./dev upgrade-check` and `./dev e2e` (test steps), in that
order, only when the image was built; the hardening checks are in `e2e`, so they are part of every gate before a merge
and a release. `e2e` installs `deploy/compose.yaml` alone in an empty directory under `.e2e/` (no settings file;
`compose.e2e.yaml` only takes the port away) and checks: the port on `127.0.0.1:8080` by default, the smoke checks
(`scripts/smoke.sh`), user, read-only root, capabilities, `no-new-privileges`, limits, core dumps and networks of the
running containers seen with `docker inspect` and `/proc`, the generated secrets (owners, modes, not in the log),
sign-in with the first password, a restart and an update that keep key and data, and last (M0.14b) a `.env` with
`PUBLIC_URL=http://` at the app's own address on the install's private `web` network: the warning in the log,
sign-in with a cookie without `Secure` and `__Host-`, no HSTS, another origin refused. `upgrade-check` starts the previous
release (the newest `vX.Y.Z` tag, image from GHCR or `UPGRADE_FROM_IMAGE`), fills it through its API
(`scripts/upgrade-api.sh`), updates to this checkout and goes back again, as in Gefuel; until `0.1.0` exists it starts
instead from the schema of the first migration (applied with `sqlx-cli`) filled by SQL, updates it and checks rows,
constraints, instance settings and the two sessions, without a way back. Both remove everything they created,
also on failure. Since M0.15 `./dev image` also builds the backup image, `e2e` checks the `backup` service too (its
hardening, the key pair made by `init` with owners and modes, the first dump at the start: mode, owner, age header,
opened with the generated key; the private key and `secret_key` not readable by the backup container on a Linux
host, no private key in the logs, the key pair kept by an update), and `restore-check` runs last: the throwaway
instance of `upgrade-check` filled through its API, the backup container hardened as in `compose.yaml` with its folder
in memory, a key pair made for the run (held in the script's memory, passed through pipes only). It checks that the
dump is not readable without the key (age header; no archive header, SQL or stored value in clear; no key, another
key refused), that no plain or partial file is ever in the backup folder (after good dumps and after a failing
`pg_dump`, an invalid key, a private key given as recipient), the retention, the restore into an empty second
database (same tables, row counts and contents by hash, valid constraints), the app on it (accounts, sessions,
settings, invitations through the API), and that a restore with another key, over a filled database or while the
app is connected is refused, and `--replace` keeps the state before, encrypted. Since M1.1 it also restores "without
data key": the app on the restored database with another key file starts, accounts, sessions and settings work, the
data key stays closed (`data_key_available` false, no kit can be made), a made-up recovery code is refused and the code
of the kit made in the setup opens it again through `kalibri admin recover-data-key` (on standard input, not in the
log). Since M1.5 the setup also makes an item with a made-up serial number and note: neither is in a
plain dump of the database nor in clear in the encrypted one, the restored app shows both only through `/sensitive`,
without the data key the item's other fields are intact while its serial number answers `unreadable` and a new one
is refused (`409 data_key_unavailable`), and after the recovery code it is readable again. `e2e` checks `secrets/data_key` like `secret_key` (mode, owner, 32 bytes, not in the log, not readable by the
backup container, kept by a restart).
The image with `upgrade-check` and `e2e` from M0.14, `restore-check` from M0.15,
the browser tests in `e2e` from M0.16, the API document and types from M0.9 (the document as a unit test in `test`), `actionlint` (pinned
image, with shellcheck on the workflows' scripts) and the wiki's links and anchors (`scripts/wiki.sh check`) in
`check` since M0.19, the npm licence check in `audit` since M0.19 (section 8).
`./dev ci` stops at the first failure (`--keep-going` runs the rest), prints the time of each step, warns when the
test time of a short run is above `DEV_CI_WARN_MIN` (15) and `DEV_CI_MOST_MIN` (20) minutes, and records the tree
only from a clean working tree. `audit` runs `npm audit` over all packages: the app is a static build, so what
reaches the browser is listed under `devDependencies`, which `--omit=dev` would skip.

Build lock: the commands that compile, test or install run one at a time across checkouts. `fmt` does not wait: it
compiles and installs nothing and writes a source file only when its text changes (a build running in the same
checkout can at worst fail on a half-written file and is then run again). It takes a lock of its own checkout, so
two `fmt` runs never write the same file, and it waits for the build lock after all when a tool image or
`node_modules` is missing or out of date.

Rules: the owner's global rules apply (lowest level, no dropped security or data-loss tests, no retries, watch the
duration). CI runs on GitHub-hosted runners only: the repository is public, so no self-hosted runner ever touches
it.

Workflows (M0.19, ported from Gefuel 0.13.2; every action pinned by full commit SHA with its version as a comment,
`permissions: {}` at the top and per job only what it needs, no `pull_request_target`, no secret but the built-in token,
which reaches `docker login` and `git` only through standard input or the environment):

| Workflow | Starts on | Does | Rights |
|---|---|---|---|
| `checks.yml` | push to `main`, nightly, by hand | `./dev ci --full --keep-going` on `ubuntu-26.04` (amd64) and `ubuntu-26.04-arm` (arm64), each native; then the job `full check`, green only when both are | `contents: read`; the last job none |
| `release.yml` | tag `v*`; by hand: a dry run that builds and tests only | Tag `vX.Y.Z` on `main`, versions and changelog section match, compose follows the major tag of both images, `repo-check.sh`; waits for the green full check of exactly the tagged commit (`scripts/release-gate.sh`); `image.yml`; the GitHub release; `wiki.yml` for the newest release | `contents: read`, `actions: read` (the gate), `packages: write` (images), `contents: write` (release, wiki) |
| `image.yml` | called by `release.yml` and `rebuild.yml` | App and backup image per architecture on its own runner, `./dev e2e` with exactly these images (install checks and the first run on the phone), then pushed by digest with provenance and SBOM attestations and joined into multi-arch tags | `contents: read`, `packages: write` |
| `rebuild.yml` | weekly, by hand | The newest release on the newest digests of `RUNTIME_BASE` (distroless) and `BACKUP_BASE` (PostgreSQL, same tag); a scheduled run does nothing while both published images have them | `contents: read`, `packages: write` |
| `wiki.yml` | called by `release.yml`, by hand | `docs/wiki/` replaces GitHub's wiki (`scripts/wiki.sh`) | `contents: write` |

`checks.yml` has no concurrency group, so a newer push never cancels the run a release needs; `release.yml`,
`rebuild.yml` and `wiki.yml` have one each that never cancels. Gefuel splits its full check into more jobs (browser tests
in three, arm64 only for the image and one phone size); Kalibri's is small enough to run whole once per architecture,
which is what the build plan asks for. The tool images' layer cache and the cargo and npm volumes
(`scripts/ci-volumes.sh`) are kept with `actions/cache`, per architecture.

Browser tests (M0.16, ported from Gefuel): the last part of `./dev e2e`. One Playwright container (the official image,
pinned by tag and digest, version equal to `@playwright/test`; the packages come read-only from the dev stack's
`node_modules`, so nothing is downloaded at test time) on the install's `web` network; `tests/forwarder.ts` lets the
browser see the app as `http://localhost:8080`, the default `PUBLIC_URL`. Every test file runs once per project, each
time on a database created just before, with the first password read from the log. Projects
(`frontend/playwright.config.ts`): `phone` (360 x 640, WebKit) and `desktop` (Chromium, full check only). Every test
runs under guards that fail it on a request to another origin, a CSP violation, a console error or an uncaught
exception (the one exemption: the style attribute of SvelteKit's route announcer). The page checks (`checkPage`): axe
without serious or critical findings, targets of at least 44 px, fields with 16 px text, nothing wider than the
window.

A new browser test is a file `frontend/tests/<name>.spec.ts` that imports `test` from `fixtures.ts`, plus its line in
`frontend/tests/areas.txt`: `core` for what the short check always runs (sign-in, access rights, data loss), else `-`
and the `when` lines that select it. `./dev check` fails on a file without a line. `./dev e2e` alone runs everything;
`E2E_ONLY='^pages:' ./dev e2e` one part; screenshots and traces of failures are in `frontend/test-results/`.

## 7. Releases

- SemVer; `CHANGELOG.md` in Keep a Changelog format, written with each change.
- A release is a commit on `main` that sets the version (no `-dev`) in `Cargo.toml` and `package.json` and renames
  `[Unreleased]` to `[X.Y.Z] - date`, as in Gefuel; it is pushed, the full check turns green on GitHub, then the tag
  `vX.Y.Z` is pushed. The tag builds the multi-arch images (`ghcr.io/madotha/kalibri` and
  `ghcr.io/madotha/kalibri-backup`, amd64 and arm64) and publishes them to GHCR with the tags `X.Y.Z`, `X.Y`, `X` and
  `latest` (the last two only for the newest release of the line), only when the full check of exactly that commit is
  green; the release carries `compose.yaml` and `env.example` with the changelog section as notes.
- A weekly rebuild brings base-image security updates to the newest release: tags `X.Y`, `X`, `latest` and
  `X.Y.Z-<date>`; `X.Y.Z` never changes.
- `0.1.0` = M0 (empty app with sign-in), `0.2.0` = M1 (first usable), `0.3.0` = M2, `0.4.0` = M3, `1.0.0` = M4.
- Before each release from `0.2.0` on: tried on a phone and a PC with real data on the friend's own instance, by
  the friend, after a fresh backup. The owner has no access to that instance or its data.
- The wiki pages (`docs/wiki/`) change in the same commit as what they describe; the release copies them to
  GitHub's wiki.
- The code uses the final name, Kalibri, from M0.1 (identifier `kalibri`, prefix `KALIBRI_`). The GitHub
  repository and the local folder are renamed in M0.18, before `0.1.0` is tagged.

## 8. Licence

AGPL-3.0-or-later, as Gefuel: code taken from Gefuel keeps its licence, and whoever hosts a changed version for
others must share the changes. The name and the logo are excluded (all rights reserved), stated in `NOTICE`.
`cargo deny` and a licence check for npm packages keep the dependencies compatible. The npm check (M0.19,
`scripts/npm-licences.mjs`, in `./dev audit`) reads the licence npm records for every package in `package-lock.json`
(no network, no extra package) and accepts an SPDX expression only when it can be met with licences of its list: that
of `backend/deny.toml` plus `0BSD`, `BlueOak-1.0.0` and `Python-2.0` (all permissive or GPL-compatible). A package
without a licence fails. Every package counts, devDependencies too: the app ships as a static build, so what reaches
the browser is listed there, and tools and bundled code cannot be told apart from the lock file.

## 9. `CLAUDE.md` outline for this repository

Short, like Gefuel's; details stay in the concept.

1. **What this is**: two sentences; the concept in `concept/` is the source of truth, kept in sync both ways; the
   stack in one line with a pointer to `concept/architecture.md`; `TODO.md` is local and ignored.
2. **Keep the repo generic**: public repository; commits use the pseudonym of the local git config (check it in a
   fresh clone); no real names, hosts, paths or secrets; machine-specific values in ignored files with a committed
   example; new ignored kinds of files are added to `.gitignore` in the same change.
3. **No real inventory data**: never real serial numbers, shops, ranges, persons or the friend's files, in code,
   tests, fixtures, screenshots, commit messages or issues; demo data is invented and serial numbers start with
   `DEMO-`; real files are read outside the checkout only.
4. **Sensitive fields**: class A fields go through the `crypto` crate, are never logged, never part of list
   responses, never cached; a new field is classified (A, B or C) in `concept/security-and-privacy.md` in the same
   change.
5. **Money and counts**: whole Rappen and integers; calculations only in `calc`, with a test vector for every rule;
   no floating point.
6. **Branches**: `main` only on GitHub; local branches, squash merge; the `pre-push` hook; `./dev ci` before a merge;
   look at the full check on GitHub after a push; never push without the owner's OK.
7. **Tests**: the owner's global rules, plus the pointer to `concept/architecture.md` 8; every new route gets its
   access test with a second user.
8. **Languages**: every text in `de.json` and `en.json`; German terms from the glossary; Swiss German spelling.
9. **Phone and desktop rules**: 44 px targets, 16 px inputs, numeric keypads; a new form is tried at 360 px and
   with the keyboard alone; forms keep a draft on the device; pull to refresh works in the installed PWA.
10. **Not in this app** (decided, see the decision log): storage places, documents and files, permit records,
    offline sync, sharing, other currencies. Do not add them without a new decision.
