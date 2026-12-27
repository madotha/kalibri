# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

Kalibri is a self-hosted, phone-first web app for one private person's weapons, tools, ammunition and shooting
sessions, with cost settlements for shooting events. The concept in `concept/` is the source of truth (keep app and
concept in sync both ways): Rust/Axum API-first backend, SvelteKit static PWA, PostgreSQL, see
`concept/architecture.md`.

- `TODO.md` tracks planned work. It is gitignored and stays local, so it may be missing in a fresh clone.

## Keep the repo generic

The repo is public on GitHub (`git@github.com:madotha/ammo-erp.git`, to be renamed to `kalibri`) and meant to be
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

## Money and counts

Whole Rappen and integers; no floating point. Calculations only in `calc`, with a test vector for every rule.

## Branches

- `main` is the only branch on GitHub. Development happens on local branches that are never pushed.
- Finished work goes into `main` with a squash merge (`git merge --squash <branch>`), so only the result becomes
  public, not the local history and its commit messages. The squash commit body is the description a pull request
  would have.
- The `pre-push` hook (`scripts/hooks/pre-push`, installed into `.git/hooks/` by `./dev hooks`) refuses to push any
  branch other than `main`, and a `main` whose tree has not passed `./dev ci`; tags are allowed. Until `./dev` exists
  (step M0.2), copy the hook by hand; it then pushes only a `main` that passes `scripts/repo-check.sh`.
- `./dev ci` before a squash merge. The full check runs on GitHub after the push, and a release needs it green for
  exactly the tagged commit: look at its result.
- Never push without the user's OK: show what would be pushed first (`git log origin/main..main`, `git diff --stat`).

## Tests

Test each behaviour once, on the lowest level that can catch the bug; see `concept/architecture.md` 8. Never drop tests
for security, data loss or updates, and no retries that hide flaky tests. Every new route gets its access test with a
second user.

## Languages

Every text in `de.json` and `en.json`. German terms come from the glossary in `concept/README.md`; Swiss German
spelling (no ß).

## Phone and desktop

44 px touch targets, 16 px inputs, numeric keypads. A new form is tried at 360 px and with the keyboard alone. Forms
keep a draft on the device. Pull to refresh works in the installed PWA.

## Not in this app

Decided (see the decision log in `concept/README.md`): storage places, documents and files, permit records, offline
sync, sharing, other currencies. Do not add them without a new decision.
