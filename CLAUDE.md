# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

Kalibri is a self-hosted, phone-first web app for one private person's weapons, tools, ammunition and shooting
sessions, with cost settlements for shooting events. The concept in `concept/` is the source of truth (keep app and
concept in sync both ways): Rust/Axum API-first backend, SvelteKit static PWA, PostgreSQL, see
`concept/architecture.md`.

- `TODO.md` tracks planned work. It is gitignored and stays local, so it may be missing in a fresh clone.

## Keep the repo generic

The repo is public on GitHub (`git@github.com:madotha/kalibri.git`) and meant to be
installable on any machine. Commits use the pseudonym set in the repo's local git config (`user.name`, `user.email`);
the global git config may hold a real name, so check the local one is set in a fresh clone before committing. Never
commit real names, personal email addresses or other personal data.

- Don't commit host-specific facts, setup notes or TODOs about a particular machine or deployment: usernames, home
  paths, hostnames, domains, IPs, ports of a particular install, mounted shares, installed versions, the state of a
  local install. Mention them in chat or put them in the local `TODO.md`.
- Secrets (tokens, passwords, keys, `.env`) and local config or overrides go in files that `.gitignore` covers. When
  adding a new file or directory of that kind, or one not needed to install the app elsewhere (runtime data, caches,
  editor files), add it to `.gitignore` in the same change.
- When code needs a machine-specific value, prefer a gitignored local file plus a committed example
  (e.g. `.env` + `.env.example`) over hard-coding it.
- `scripts/repo-check.sh` checks this. Names, hosts, shops and other strings that must never appear go into the
  gitignored `.repo-check.local`, never into a committed file.

## No real inventory data

- Never real serial numbers, shops, ranges, persons or a user's files, in code, tests, fixtures, screenshots, commit
  messages or issues.
- Demo data is invented, and serial numbers start with `DEMO-`.
- Real files are read outside the checkout only.

## Sensitive fields

Class A fields go through the `crypto` crate, are never logged, never part of list responses, never cached. A new field
is classified (A, B or C) in `concept/security-and-privacy.md` in the same change.

## Sign-in-sensitive routes

- A route that needs a fresh sign-in (export, import, revealing secrets, sign-in settings, deleting, admin actions on
  users) takes the `StepUp` extractor next to its guard, e.g. `(admin: AdminUser, _fresh: StepUp)`; the page needs
  nothing extra (`withStepUp` in the client asks and retries).
- The routes a half-signed-in session may reach are the fixed lists in `access.rs`
  (`PASSWORD_CHANGE_ROUTES`, `SECOND_FACTOR_SETUP_ROUTES`, `PENDING_SESSION_ROUTES`); a change there changes the
  test that pins them.

## Money and counts

Whole Rappen and integers; no floating point. Calculations only in `calc`, with a test vector for every rule.

## Dev tooling

- Everything runs in Docker through `./dev` (`./dev help`); don't install or call Rust or Node.js on the host.
- `./dev check` (fast; also `actionlint` on `.github/workflows/` and the wiki's links) and `./dev test` while working,
  `./dev fmt` to format, `./dev ci` before a merge (tool images, check, test, dependency and licence audit, images,
  install and browser tests). GitHub runs `./dev ci --full` on amd64 and arm64 after every push to `main`.
- `cargo`, `npm`, `build`, `clean`, `prepare`, `openapi`, `check`, `test`, `audit` and `ci` wait for one build lock
  (first come, first served; `./dev queue`). `fmt` does not, unless a tool image or `node_modules` is missing. Just
  run them; don't write loops that wait for other processes. They refuse to start when Docker's disk is nearly full.
- `./dev ci --full` also runs the ignored tests (the real-hash timing test); run it before a release.
- Every Docker network has an explicit subnet, also in one-off commands; `repo-check.sh` checks the compose files.
  A git worktree gets its own compose project and range; `./dev down` it when the work is done.
- Tool images are pinned by tag and digest. After changing a Dockerfile in `deploy/docker/`, run `./dev build`.
- After changing a query or a migration, run `./dev prepare` and commit `backend/.sqlx/`.

## Branches

- `main` is the only branch on GitHub. Development happens on local branches that are never pushed.
- Finished work goes into `main` with a squash merge (`git merge --squash <branch>`), so only the result becomes
  public, not the local history and its commit messages. The squash commit body is the description a pull request
  would have.
- The `pre-push` hook (`scripts/hooks/pre-push`, installed into `.git/hooks/` by `./dev hooks`) refuses to push any
  branch other than `main`, and a `main` whose tree has not passed `./dev ci`; tags are allowed. `./dev ci` records
  the tree only from a clean working tree: commit first, then run it.
- `./dev ci` before a squash merge. The full check runs on GitHub after the push, and a release needs it green for
  exactly the tagged commit: look at its result.
- Never push without the user's OK: show what would be pushed first (`git log origin/main..main`, `git diff --stat`).

## Routes and the API contract

- Every `/api/v1` route is registered in `backend/crates/kalibri/src/api/mod.rs` with `#[utoipa::path]` in one of
  three routers: `public()` (the explicit list; a new entry also changes `PUBLIC` in `tests/server/access.rs`),
  `authenticated()` (handler takes `CurrentUser`) or `admin()` under `/admin` (handler takes `AdminUser`). The guard
  in `access.rs` refuses everything that is not public without a session, so a forgotten guard stays closed.
- Domain routes take `CurrentInventory` and filter every query by its `id()`, never by an ID from the request;
  another user's ID answers `404`. Their access tests use `common::two_users`.
- After changing a route or a type in the API, run `./dev openapi` and commit `backend/openapi.json` and
  `frontend/src/lib/api/schema.d.ts`; `./dev test` fails while the document is stale, `./dev check` while the types
  do not match the document. The frontend takes API types from
  `schema.d.ts` (through `src/lib/api/client.ts`), never writes them by hand.

## Tests

Test each behaviour once, on the lowest level that can catch the bug; see `concept/architecture.md` 8. Never drop tests
for security, data loss or updates, and no retries that hide flaky tests. Every new route gets its access test with a
second user.

- API tests are one program, `backend/crates/kalibri/tests/server/main.rs`: add a new test file as a `mod` line
  there, never as its own file under `tests/`.
- API tests hash passwords with the cheap test hasher (`common::auth_app`, `create_user`; `Hasher::cheap_for_tests`
  exists only in debug builds). Only tests about the hash itself or the timing of answers use `Hashing::Real`.
- Browser tests (`frontend/tests`, run by `./dev e2e`, one file with `E2E_ONLY='^<file>:' ./dev e2e`): import `test`
  from `fixtures.ts` (the CSP, console and third-party guards), call `checkPage` once a new page or state is there, no
  fixed sleeps. Each file gets a fresh database and needs its line in `frontend/tests/areas.txt` (`core`: every short
  run); `desktop` runs in `./dev ci --full` only. See `concept/repo-and-process.md` 6.

## Languages

Every text in `de.json` and `en.json`. German terms come from the glossary in `concept/README.md`; Swiss German
spelling (no ß).

## Frontend

- Components use only the custom properties of `frontend/src/app.css`; a new colour pair is added to
  `src/lib/theme.test.ts`.
- Numbers, money and dates are shown and read only through `src/lib/number.ts`.
- No `style` attributes and no inline scripts (the Content-Security-Policy forbids them), nothing loaded from another
  server.
- A page or part that loads data of its own names it with `onPullRefresh()` (`src/lib/pwa/refresh.ts`); that load
  never overwrites what is typed or chosen and not yet saved.
- The service worker caches the app shell only; what may be cached is decided in `src/lib/pwa/cache-rules.ts`.

## Phone and desktop

44 px touch targets, 16 px inputs, numeric keypads. A new form is tried at 360 px and with the keyboard alone. Forms
keep a draft on the device through `src/lib/draft.ts`, never a password. Pull to refresh works in the installed PWA.

## Not in this app

Decided (see the decision log in `concept/README.md`): storage places, documents and files, permit records, offline
sync, sharing, other currencies. Do not add them without a new decision.
