# Security and privacy

A list of firearms with serial numbers and the name of their owner is a target for theft and is legally sensitive.
This app therefore goes further than its siblings. Requirements from the first line of code; every decision has its
reason.

The first line of defence is what the app does not hold: no storage place, no documents, no scans, no permit
records, no photos, no persons list (decided 2026-12-27). What is not stored cannot leak.

## 1. What is protected

| Class | Data | Handling |
|---|---|---|
| A, secret | Serial numbers; private notes on items; the lender of a borrowed weapon; buyer and remark of a disposal; the TOTP secrets and recovery codes of accounts (keyed from `SECRET_KEY`, section 4.1) | Encrypted in the application before they reach the database (section 3); masked on screen; never in lists, logs, caches or drafts |
| B, private | What is owned (make, model, calibre), stock, prices, sessions, places, participants' names, settlements | Access control, encrypted backups, disk encryption of the server (asked for in the install guide); in the database in clear so that it can be summed and sorted |
| C, account | Password hashes, the state of second factors, sessions, audit log | As in Gefuel: Argon2id, session tokens stored as hashes |

Honest limit: class B in a leaked database still says that someone owns certain weapons, and the accounts table
says who has an account. Class A keeps the fact a thief or a forger needs (which exact weapon) and the names of
third persons out of it.

## 2. Threat model

The instance runs on the user's own server (F-33): the person who operates it and the person whose data it holds
are the same.

| # | Threat | What the attacker has | Defence | What remains |
|---|---|---|---|---|
| T1 | Stolen backup, or a backup in a cloud that leaks | Encrypted dump files | Backups are encrypted to a key that need not be on the server (section 5); class A is encrypted again inside | Nothing readable without the key |
| T2 | Leaked database (dump without the keys, SQL injection, a copied database folder) | Tables | Class A is ciphertext; the key is not in the database. Queries are parameterised and compile-time checked | Class B is readable |
| T3 | Stolen server, powered off | Disk with database and `secrets/` | Disk encryption of the server: the install guide asks for it and the go-live checklist ticks it. It covers classes A, B and C alike | Without disk encryption: everything. Said plainly in the install guide. Vault mode (B-19) would protect class A alone and is not planned |
| T4 | Compromised account (phished or reused password, stolen unlocked phone) | A signed-in session | Second factor required for password accounts; short sessions; step-up sign-in for export, import, the recovery kit and recovery codes, sign-in settings, deleting for good and admin actions on accounts; serial numbers come one at a time from a rate-limited endpoint (all of them only in an export, with step-up and audit); session list with "sign out all others"; audit log shown to the user | What the screens show to a signed-in user, one item at a time |
| T5 | Another account on the same instance | Their own account | Not expected (one user), but not left open: every query is bound to the user's inventory; unknown and foreign IDs answer the same `404`; a test tries every route with a second user | Nothing |
| T6 | Someone else operating the server | Root on the host | Does not apply to the friend's instance. For anyone who lets another person host: the operator can read everything; the wiki says so (Privacy; the app has no "about this instance" page, M4.3) | Trust in the operator |
| T7 | Shoulder-surfing at the range, a phone handed to someone | A look at the screen | Masked serial numbers, discreet mode, the page title is always "Kalibri" and the app sends no notifications, a neutral name and icon are possible (design) | What the user opens on purpose |
| T8 | Network attacker | Traffic | Not reachable from the internet by default; HTTPS required for anything but localhost and, set on purpose, a private IP address ("Without HTTPS" in 4.1); HSTS; cookies `Secure`, `HttpOnly`, `SameSite=Strict` | |
| T9 | Malicious content (import file, pasted text, a link in "Kaufort") | Input | Strict CSP without inline scripts; output escaping by the framework; links only `http(s)`, opened with `noopener noreferrer`; import limits; formula neutralising in exports | |
| T10 | Supply chain | A dependency or an action | Lock files, `cargo deny`, `npm audit`, the npm licence check, actions pinned by SHA, image by digest, weekly rebuild, no script from a CDN; workflows with `permissions: {}` and per-job rights, no `pull_request_target`, no secret but the built-in token; released images carry provenance and SBOM attestations; Dependabot alerts, secret scanning with push protection | |
| T11 | Data loss (disk failure, wrong update, lost key) | | Nightly backups with retention, a restore that is tested in CI, the recovery kit, updates that can be taken back | A lost recovery kit together with a lost server means class A is gone; said in the wizard |
| T12 | The public repository | The code and its history | No personal data, no real inventory, no hostnames; repo checks and the push hook ([repo-and-process.md](repo-and-process.md)) | |
| T13 | A draft left on a shared or lost device | The browser's storage | Drafts hold no class A and never a password; they are deleted on save, discard and sign-out; the phone's own lock is the protection | Lines of an unsaved session (weapon, product, counts) |

### 2.1 How each defence is tested (M4.3)

The review of M4.3 walked through T1 to T13 and named, for each defence, the check that fails when it breaks. API tests
are in `backend/crates/kalibri/tests/server/` (file::test), unit tests next to their code, browser tests in
`frontend/tests/`, the install and backup checks in `dev` (`./dev e2e`, `restore-check`, `upgrade-check`,
`migrate-check`; each prints its `ok` lines) and the repository checks in `scripts/repo-check.sh` (numbered).

| # | Defence | Test |
|---|---|---|
| T1 | Dumps only encrypted, never in clear on a disk; another or no key opens nothing | `restore-check`: "it starts with the age header", "no PostgreSQL archive header, SQL or stored value in clear", "no key: age refuses", "another key: refused", "a restore with another key is refused", "every file in the backup folder is age-encrypted; no partial file", "a private key given as recipient is refused"; `e2e`: "the dump is age-encrypted", "the backup container cannot read secrets/…" |
| T1 | Class A encrypted again inside the dump | `restore-check`: "the item's serial number and note are not in the database in clear"; after a restore without the data key `upgrade-api.sh data-key-closed` |
| T2 | Class A is ciphertext, bound to its place; the key is not in the database | `items.rs::class_a_is_never_in_lists_details_or_logs`; `crypto/src/field.rs::a_value_moved_to_another_row_column_table_or_inventory_does_not_open`, `::another_data_key_does_not_open_a_value`, `::a_tampered_value_does_not_open`, `::nothing_prints_a_key`; `sensitive.rs::a_value_opens_only_in_its_place`; `database.rs::key_slots_take_only_wrapped_keys_of_the_two_kinds`; `items.rs::every_sealed_column_is_known_to_the_data_key_rotation` |
| T2 | The serial index is a keyed hash only | `crypto/src/field.rs::serial_numbers_match_after_normalising_only_under_the_same_key`; `items.rs::duplicate_serial_numbers_are_a_hint_through_the_keyed_hash` |
| T2 | Parameterised, compile-time checked queries | `./dev check` (`sqlx prepare --check`); `db/items.rs::search_text_is_taken_literally`; `database.rs::a_database_error_for_the_log_quotes_no_values` |
| T3 | Disk encryption asked for | Not automatable: the install guide (Installation) and the go-live checklist ask for it; Privacy says what it covers |
| T4 | Second factor required by default | `config.rs::require_second_factor_can_only_be_switched_off`; `second_factor.rs::while_required_a_password_account_must_set_up_its_second_factor_first`; `access.rs::a_session_that_must_set_up_its_second_factor_can_do_nothing_else` |
| T4 | Short sessions (7 days idle, 30 at most) | `sessions.rs::sessions_end_after_seven_idle_days`, `::use_extends_the_idle_time_but_never_past_thirty_days`, `::sessions_end_after_thirty_days_even_when_used` |
| T4 | Step-up on exactly the sign-in-sensitive routes | `access.rs::exactly_the_sign_in_sensitive_routes_need_a_fresh_sign_in` (new: the fixed list `STEP_UP`); `access.rs` unit `step_up_is_fresh_for_ten_minutes`; the per-area tests (`export.rs::every_export_needs_the_step_up_and_is_audited_without_values`, `import.rs::every_step_but_discarding_and_the_list_needs_the_step_up`, `admin_users.rs::every_change_needs_the_step_up`, `trash.rs::one_item_or_box_is_deleted_for_good_only_with_a_fresh_sign_in`, …); `frontend/src/lib/step-up.test.ts` |
| T4 | One serial number at a time, rate-limited | `items.rs::the_sensitive_values_are_limited_to_30_a_minute_per_user`; `frontend/src/lib/items/reveal.test.ts` |
| T4 | Session list, sign out one or all others | `sessions.rs::users_list_and_end_only_their_own_sessions`, `::ending_all_other_sessions_keeps_this_one_and_other_users`; `pages.spec.ts` step "/security" (new: the page) |
| T4 | A change of password or second factor ends the sessions | `password_change.rs::a_password_change_ends_all_own_sessions_and_rotates_the_current_one`; `second_factor.rs::enrolment_shows_the_secret_once_and_starts_with_a_confirmed_code`; `admin_users.rs::disabling_ends_the_sessions_and_the_sign_in` |
| T4 | Audit log shown to the user, kept 400 days | `audit.rs::each_user_sees_their_own_entries_only`, `::an_admin_sees_account_entries_of_everyone_but_no_inventory_actions_of_others`, `::entries_are_deleted_after_400_days`, `::the_list_comes_in_pages_of_fifty` (new); `sign_in.rs::audit_addresses_are_shortened_after_thirty_days`; `frontend/src/lib/security/audit.test.ts` (every action has a name); `pages.spec.ts` step "/security" |
| T5 | Every domain route is bound to the inventory; foreign IDs answer `404` | `isolation.rs::a_second_user_gets_nothing_of_the_first_on_any_domain_route` (new: every domain route of the API document with the first user's IDs, lists checked for her IDs, her data unchanged); the per-area tests `items.rs`, `ammo.rs`, `mounts.rs`, `events.rs`, `range_sessions.rs::another_inventory_answers_404_on_every_…_route`, `lists.rs::a_second_user_gets_404_for_the_first_users_entries`, `trash.rs::another_inventory_neither_sees_nor_deletes_the_trash`, `import.rs::another_users_or_sessions_upload_and_batch_answer_404`, `export.rs::another_inventory_never_appears_in_an_export` (her IDs in his bodies) |
| T5 | Deny by default; the public and half-signed-in lists are fixed | `access.rs::the_public_list_is_exactly_this`, `::every_route_outside_the_public_list_answers_401_without_a_session`, `::admin_routes_answer_403_to_everyone_but_admins`, `::the_guard_closes_admin_routes_without_the_extractor`, `::a_session_that_must_change_its_password_can_do_nothing_else`, `::a_password_step_waiting_for_its_code_can_reach_nothing_else` |
| T6 | The operator can read everything, said plainly | Not automatable: wiki Privacy ("Whoever runs the server") |
| T7 | Masked serial numbers, dropped after 30 s and when hidden | `frontend/src/lib/items/reveal.test.ts`; `items.spec.ts` step "the serial number: masked, revealed, masked again, never kept" |
| T7 | Discreet mode | `frontend/src/lib/items/view.test.ts`; `items.spec.ts`, `overview.spec.ts`, `statistics.spec.ts` |
| T7 | No item in the page title | `fixtures.ts` `checkPage` (new: every page the browser tests check has the title "Kalibri") |
| T8 | HTTPS except loopback and a private address set on purpose | `config.rs::public_url_rules`, `::plain_http_only_at_an_ip_address_of_a_private_network`; `origin.rs::plain_http_only_on_loopback`; `plain_http.rs`; `e2e` plain-HTTP part |
| T8 | HSTS; cookies `Secure`, `HttpOnly`, `SameSite=Strict`; CSRF | `static_app.rs::hsts_only_for_https_origins`; `sign_in.rs::sign_in_sets_a_host_only_secure_strict_session_cookie`, `::cross_site_requests_with_the_cookie_are_refused`, `::the_origin_is_compared_parsed_not_as_text`; `csrf.rs` unit tests |
| T8 | Not reachable from outside by default | `e2e`: "the port is published on 127.0.0.1:8080 only" |
| T9 | Strict CSP, nothing inline, no other origin | `security.rs::no_other_origin_and_nothing_inline_is_allowed`, `::every_header_is_pinned`; `static_app.rs::security_headers_are_on_api_and_static_responses`; the guard of `fixtures.ts` (CSP violations, other origins) and `first-run.spec.ts` "the guards notice …" |
| T9 | Links only `http(s)`, opened with `noopener noreferrer` | Server: `lists.rs::bad_values_are_refused_field_by_field`, `ammo.rs::a_product_is_checked_and_changed_with_its_version`; page: `frontend/src/lib/links.test.ts` (new); `repo-check.sh` 13 (new: every `target="_blank"` has the `rel`) |
| T9 | Import limits; formulas neither evaluated nor exported live | `import.rs::a_file_beyond_a_limit_is_refused_with_its_code`, `::text_that_starts_like_a_formula_stays_text`; `import/read.rs::every_limit_refuses_the_file`, `::a_file_that_unpacks_too_large_is_refused_before_it_is_parsed`; `export.rs::text_that_starts_like_a_formula_is_inert` |
| T10 | Dependencies audited, licences checked | `./dev audit` (cargo deny with `backend/deny.toml`, npm audit, `scripts/npm-licences.mjs`), a step of `./dev ci` |
| T10 | Actions by SHA, `permissions: {}`, no `pull_request_target`; images by digest | `repo-check.sh` 6 (now `permissions: {}` exactly) and 12 (new: every image from elsewhere by digest); actionlint in `./dev check` |
| T10 | No script from a CDN | The third-party guard of `fixtures.ts`; the CSP tests |
| T11 | Nightly backups with retention; restore tested | `restore-check`: retention, health, restore into an empty database (same contents by hash), `--replace`, a big dump |
| T11 | Recovery kit | `recovery_kit.rs`; `restore-check`: "the recovery code of the kit opens the data key"; `frontend/src/lib/recovery-kit/kit-file.test.ts` |
| T11 | Updates that can be taken back; a real dump is checked before an update | `upgrade-check` (the previous release on the updated database); `migrate-check` (new; `restore-check` runs it on its dump) — on the owner's own dump: open, see below |
| T12 | No personal data, hosts or real inventory in the repository | `repo-check.sh` 1 to 5; `scripts/hooks/pre-push` |
| T13 | Drafts hold no class A and no password; deleted on save, discard, sign-out | `frontend/src/lib/draft.test.ts`, `draft.svelte.test.ts`; `items.spec.ts` step "a draft survives a reload, the serial number does not" |

Findings of the review (all closed in M4.3 unless marked open):

- Built: the audit log for users and admins and its 400-day deletion (9); the signed-in devices on Übersicht →
  Sicherheit (4.1); one test that walks every domain route with a second user (T5); the fixed list of step-up routes
  (T4); the page-title check (T7); the link check of the pages as a function with a test, and `rel` in the repository
  check (T9); `permissions: {}` and images by digest in the repository check (T10); `./dev migrate-check` (T11).
- Fixed: the message for a closed data key and several texts pointed to "Mehr → Sicherheit"; the page is reached from
  the start page (Übersicht → Sicherheit).
- The concept said more than the app does, corrected here (decision log, for the owner to confirm): no "show all
  serial numbers" (the export is that way), no route that deletes an inventory or account, no "about this instance"
  page (the wiki says it), the page title is always "Kalibri".
- Deleting an unused product (`DELETE /ammo/types/{id}`) or list entry needs no step-up, as decided for the lists
  (2026-12-28): only what nothing uses can go, so no inventory data is lost.
- `RUSTSEC-2023-0071` (rsa, Marvin attack) stays ignored until 2027-03-31: `rsa` is in the server only through
  `openidconnect`, which verifies signatures with the provider's public keys (no private-key operation, which is what
  leaks timing); private keys exist only in the test provider. `rsa` 0.10.0 fixes it, but `openidconnect` 4.1, the
  newest stable release (5.0 is an alpha), still needs `rsa` 0.9; the review date stays. `RUSTSEC-2026-0543` (chrono,
  unmaintained, through `openidconnect` too) likewise. Otherwise the audit is clean: no advisory, no licence outside
  the list, npm audit without findings (312 packages, licences ok).
- Open, for the owner's friend and not for an agent: `./dev migrate-check` on a copy of his real dump, on his machine,
  and a full restore of his backup on a second machine (wiki: Backups, "Try a restore once"; Updates, "Check an update on
  your own data").

## 3. Encryption at rest

### 3.1 Options weighed

| Option | Protects against | Cost | Decision |
|---|---|---|---|
| Disk or volume encryption on the server | T3, all classes | Outside the app; the installer must do it | **Asked for** in the install guide and the go-live checklist; not enough alone (does not cover T1, T2) |
| Whole-database encryption | T2, T3 | PostgreSQL has none built in; extensions or SQLite with SQLCipher would mean another stack | No |
| Field encryption in the application, key in a file outside the database | T1, T2 | Encrypted fields cannot be searched or sorted in SQL; key handling; a lost key loses those fields | **Yes, for class A** |
| The same with a key from a passphrase typed after each start (vault mode) | T3 for class A | The app is locked after every restart until the passphrase is typed; a simple install becomes less simple | Not planned (B-19). The key slots below allow adding it without touching the data |
| End-to-end encryption in the browser with a key from the user's password | All of the above | No server-side import, export, search or settlement on those fields; does not work with single sign-on; a forgotten password loses the data | No |
| Encrypting everything, class B too | A little more of T2 | No sums, no sorting, no statistics in the database | No |

### 3.2 Design

| Element | Decision |
|---|---|
| Algorithm | XChaCha20-Poly1305 (authenticated, 192-bit random nonce, no nonce counter to manage) |
| Data key | 32 random bytes, made at the first start, never stored in clear |
| Key slots | The data key is stored wrapped in `key_slots`: one slot per way to unwrap it. `file`: wrapped with `secrets/data_key`. `recovery`: wrapped with the recovery code of the kit |
| Sub-keys | Derived from the data key with HKDF-SHA256 and a label: `field-v1`, `index-v1` |
| Stored value | Version byte, nonce, ciphertext with tag |
| Binding | Associated data = table, column, row ID and inventory ID: a value copied to another row or column does not decrypt |
| Exact match | `serial_bidx` = HMAC-SHA256 with the `index-v1` key over the normalised serial number (upper case, no white space, no dashes: `-`, U+2010 to U+2015 and the minus sign U+2212). Shows only that two values are equal. Used for the duplicate hint, the import and "find by full serial number" |
| Search | Substring search over serial numbers is not offered on the server. One inventory has a few dozen to a few hundred items: the item page shows the value, the full number finds the item |
| Rotation | Changing the key file re-wraps the data key (instant, `kalibri admin rotate-key-file`, M1.1). Changing the data key re-encrypts every value (`kalibri admin rotate-data-key`, offline, M1.5; see 4.3) |
| In memory | Keys live in zeroising buffers; they are never logged; a crash dump is disabled in the container |
| `SECRET_KEY` | Keeps its Gefuel role (second factors, recovery codes of accounts), separate from the data key |

### 3.3 Recovery kit

The first-run wizard offers one file to download (and print): the recovery code for the data key and the private
key for the backups, with a one-page explanation. The wizard does not finish until the admin confirms it is stored
away from the server (password manager or paper). It can be made again later after a step-up sign-in, which
replaces the recovery slot.

### 3.4 What a restore needs

| Have | Result |
|---|---|
| Backup + backup key + `secrets/data_key` or the recovery code | Everything |
| Backup + backup key, no data key | Everything except class A (those fields show "nicht entschlüsselbar" and can be typed again) |
| Backup without the backup key | Nothing |

Decided in M1.1 (new; nothing like it in Gefuel):

- Crate `kalibri-crypto`, module `field`: `DataKey` (32 random bytes in a zeroising buffer), the sub-keys `field-v1`
  and `index-v1` (HKDF-SHA256 with the data key as input and the label as info), `FieldKeys::encrypt` and `decrypt`,
  and `serial_index`. A stored value is format byte `1`, 24-byte nonce, ciphertext, 16-byte tag. The associated data
  is length-framed: `kalibri field v1`, table, column, row ID (16 bytes), inventory ID (16 bytes), so neither a moved
  value nor a crafted name that runs into the next part opens. A value that does not open answers "none", never an
  error with details; the page shows "nicht entschlüsselbar" (M1.5). New dependency: `zeroize` only (RustCrypto);
  `chacha20poly1305`, `hkdf`, `hmac` and `sha2` were there since M0.11.
- Slots: the wrapping key of a slot is HKDF-SHA256 of its secret with the info `kalibri key slot v1: file` or
  `kalibri key slot v1: recovery`, which is also the associated data, so a slot never opens as the other kind. The
  secret of `file` is the 32 bytes of the key file; of `recovery` the 160-bit recovery code (20 random bytes, shown as
  8 groups of 4 Crockford base32 characters; typed in any case, with or without dashes and spaces, `O` read as `0`,
  `I` and `L` as `1`). A slot's `params` stay an empty JSON object; a slow hash is not needed for 160 random bits and
  would be the place for a passphrase slot (vault mode, B-19).
- The data key is made at the first start that finds `key_slots` empty (one statement, safe when two instances start
  together), wrapped in the `file` slot, audited `data_key_created`. Opening is lazy and only success is kept, so a
  `recover-data-key` takes effect without a restart. A key file that does not open the data key does not stop the
  app: sign-in, accounts and class B work, class A stays closed, and the log says what to run.
- The key file: `DATA_KEY` (base64 of 32 bytes), else `secrets/data_key`, generated at the first start like
  `secret_key` (mode 0600, owned by the app; the backup container cannot read it), else the public development key on
  loopback only. It must differ from `SECRET_KEY`: the two protect different things and are lost and rotated apart.
- The recovery kit: `POST /api/v1/admin/recovery-kit` (admin and step-up) makes a new recovery code, replaces the
  `recovery` slot, clears its confirmation and answers the kit once: the code, the backup private key while
  `secrets/backup_identity` holds one, the instance name and address. Audited `recovery_kit_created` with whether the
  backup key was in it and whether a kit was replaced, never a key. `POST .../confirm` (admin) records `confirmed_at`
  (audited `recovery_kit_confirmed`, once per kit); `GET` says whether the data key is open, when the kit was made and
  confirmed and whether the backup key file is still on the server. The page builds the file (download, or print
  of the sheet alone); the code is never stored in clear, kept in no draft and dropped from the page on confirmation.
  The wizard's `setup/complete` refuses with `409 recovery_kit_unconfirmed` until the kit is confirmed.
- Commands (`docker compose exec app /app/kalibri admin ...`): `key-status`; `recover-data-key` (the code, or the
  whole kit file, on standard input; with the key file that does not open the data key it re-wraps the `file` slot,
  audited, otherwise it only checks the code); `rotate-key-file` (a new `secrets/data_key`, written next to the old
  one with mode 0600 and renamed once the slot is committed; refused while the key file comes from `DATA_KEY`);
  `replace-lost-data-key --confirm` (only when no slot opens: a new data key, both slots removed, every class A value
  lost; audited). None of them prints a key.
- Classes: `key_slots.wrapped_key` is ciphertext of a key, class C handling (never in a response, a log or an
  export); the recovery code and the key file are secrets of the instance like `secret_key`, never stored in the
  database and never logged.

## 4. Access

### 4.1 Sign-in

| Topic | Decision | Why |
|---|---|---|
| Public pages | None. Without a session only the sign-in page and the invitation page answer | No visitor needs anything |
| Password | Argon2id; at least 12 characters; checked against a short list of common passwords shipped with the app (no online check) | |
| Second factor | TOTP with recovery codes. The instance setting "second factor required" is **on** by default: a password account must set it up at the first sign-in | The careful default; an instance that is reachable only inside the home can switch it off |
| Single sign-on | OIDC optional (off unless configured); accounts through it only with an invitation; the provider proves identity, the app decides access | Optional for whoever has a provider |
| Break-glass | With OIDC on, an admin can limit the password form to admins; they keep password + TOTP, everyone else signs in through the provider | The provider may be down |
| Sessions | Random token in a `__Host-` cookie, stored hashed; ends after 7 days without use and after 30 days in any case; list of sessions with sign-out; all sessions end on password or second-factor change | Shorter than Gefuel on purpose |
| Step-up | A fresh sign-in (password + second factor, or the provider with `max_age=0`) not older than 10 minutes for: export, import, recovery kit, new recovery codes, sign-in settings, deleting rows of the trash for good (M1.14), admin actions on users. The routes are a fixed list pinned by a test (M4.3). There is no route that reveals all serial numbers at once (the export with sensitive fields is that way) and none that deletes an inventory or account (an account is disabled; M4.3) | Limits what a stolen session can do (T4) |
| Throttling | Sign-in pauses per account and per address, rate limits per route group, enumeration-safe answers | As in Gefuel |
| CSRF | `SameSite=Strict`, an `Origin` check on every changing request, JSON bodies only | As in Gefuel |
| API tokens | None | Every token is one more secret to lose |
| Passkeys | Not planned (B-20) | |

Decided in M0.8 (password sign-in, ported from Gefuel):

- Passwords: Argon2id with Gefuel's parameters (64 MiB, 3 passes, 1 lane, 16-byte salt, 32-byte output); a
  stored hash with other parameters is redone at the next sign-in. At most 2 hashes run at once, 32 wait, a
  wait of more than 5 seconds answers `503 busy` with `Retry-After`. The API tests use the cheapest
  parameters through a function that exists only in debug builds; the tests of the hash itself and of the
  timing keep the real ones.
- Enumeration-safe: an unknown username, a wrong password, a disabled account and an account without a
  password get the same `401 invalid_credentials` (same body, same headers) after the same work (one Argon2id
  check, against a dummy hash when there is no real one). Unknown names are counted and paused like real
  ones.
- Session: 32 random bytes in `__Host-kalibri_session` (`Path=/`, `HttpOnly`, `Secure`, `SameSite=Strict`,
  `Max-Age` 30 days); the database keeps only the SHA-256. Development on the same machine (`PUBLIC_URL` with
  `http://` at a loopback address: `localhost`, `127.0.0.0/8`, `[::1]`) uses `kalibri_session` without `Secure`,
  because browsers refuse `__Host-` without it. Anything laxer than production depends on that loopback test in
  one place (`origin.rs`), never on "the URL starts with `http://`"; `PUBLIC_URL` refuses `http://` anywhere
  else but at a private address (M0.14b, "Without HTTPS" below), which hooks in at the same place. Every sign-in creates a new
  session and ends the one the browser sent (no planted session is adopted); two cookies with the name count
  as none; a cookie that leads to no live session is removed. Use extends the 7 days (written at most once a
  minute), never past the 30. The session list shows only the user's own sessions (device, sign-in, last
  use); "end" for one, "end all others" for the rest; a foreign session ID answers `404`.
- CSRF as in Gefuel: a changing request needs `Sec-Fetch-Site: same-origin`, or without that header an
  `Origin` that is the origin of `PUBLIC_URL`, compared parsed (scheme, host, port as a number, default port
  dropped), not as text; neither header with a session cookie is refused; a browser that says
  cross-site is refused even without a cookie (no sign-in CSRF); bodies only `application/json` (at most 64
  KiB); no CORS headers. On top of that `SameSite=Strict` (Gefuel: `Lax`).
- Throttling as in Gefuel: sign-in 10 per minute per client network (IPv4 address or IPv6 /64), 30 per IPv6
  /48, 60 for the instance; after 5 failures in a row per account and network a pause of 1 minute, doubling
  up to 15; 20 failures per account and hour pause the account for 15 minutes, except from networks it signed
  in from in the last 90 days (kept as hashes in `login_known_networks`), so strangers cannot lock the owner
  out. Every API request: 600 per minute per network before the session lookup, 300 per minute per session.
  Refusals are `429 too_many_requests` with `Retry-After`. The client address comes from `X-Forwarded-For`
  only when the peer is in `TRUSTED_PROXIES` (right-most address that is not a trusted proxy).

Decided in M0.10 (first run, ported from Gefuel):

- First start: when `users` is empty, the server creates `admin` (instance admin, must change the password) in one
  transaction under an advisory lock, so instances starting together create exactly one. The password is
  `INITIAL_ADMIN_PASSWORD` (checked with the rules below at start-up; never logged) or 20 random characters (57
  letters and digits without look-alikes, about 116 bits), written once to stdout as one line marked
  `KALIBRI FIRST RUN`, in the log format, past the log level, not through the log layer: the only secret the
  server ever prints. Only the Argon2id hash is stored. The first start also sets the instance language from
  `DEFAULT_LANGUAGE`.
- Unlike Gefuel, a later start never replaces an unused generated password: an existing account is never touched
  by a start. While an admin still has to change a first or reset password, each start logs (without a secret) that
  `kalibri admin reset-password <username>` gives a new one. *Why: one way to a new password, by whoever controls
  the host, instead of a password that changes with every restart.* The owner confirmed this (2026-12-27); for a
  forgotten username there is now `kalibri admin list-users`.
- New passwords (change, reset, `INITIAL_ADMIN_PASSWORD`): 12 to 128 characters, no composition rules, not on the
  shipped list of common passwords (compared case-insensitively), not the username, not one character repeated; a
  change also refuses the current password. The rules are checked before any password check, so a refused rule
  costs no Argon2id run and counts towards no pause.
- `POST /api/v1/me/password` needs the current password, counted and paused like a sign-in (per account ID); ten
  wrong ones in one session end it. A change ends **every** session of the account and starts a new one for the
  browser that made it. An admin may pick another username in the same step (first run: away from the guessable
  `admin`); others may not. `must_change_password` is cleared only by this route.
- The wizard is the normal app for a signed-in admin (no setup endpoint without a session): `GET`/`PUT
  /api/v1/admin/instance` (name, default language) and `POST /api/v1/admin/setup/complete`
  (`setup_completed_at`, idempotent). `GET /api/v1/me` says `setup_pending` to admins until then.
- `kalibri admin reset-password <user> [--password-stdin]` on the host: a generated (shown only on that terminal)
  or given password, `must_change_password`, all sessions of the user ended, the user's pauses lifted. It prints
  nothing about other users and needs only `DATABASE_URL`. `reset-totp` came with M0.11, Gefuel's
  `enable-password-login` with M0.12.
- `kalibri admin list-users` (2026-12-27): read-only; per account the username, display name, admin, disabled,
  sign-in methods (password, second factor, provider linked) and the last active day (UTC), the facts of the admin
  user list. No secret, hash, token, session ID, IP address or e-mail address.
- Audit: `first_run_admin_created` (detail: generated or from the environment, the language),
  `password_changed` (forced or not, how many other sessions ended), `password_change_failed`, `password_reset`
  (via the command), `username_changed` (from, to), `session_ended` (reason), `instance_settings_changed` (the new
  values), `setup_completed`. Never a password.
- Classes: no new column. The passwords of a change are class C on the way in (only their hash is stored; never
  logged, audited or kept in a draft); `setup_pending`, the instance name and language are class C (instance
  settings, no inventory data).

Decided in M0.11 (second factor and step-up; TOTP and recovery codes ported from Gefuel):

- TOTP after RFC 6238: SHA-1, 6 digits, 30-second steps, one step of clock skew either way, a 160-bit secret.
  Set-up shows the secret once (as text, as an `otpauth://` link and as a QR code drawn by the page itself from
  the matrix the server sends; nothing loaded from elsewhere) and takes effect only after a correct code. A code
  counts only for a later step than the last accepted one (no replay, also not in the skew window).
- Recovery codes: 10 codes of 12 Crockford base32 characters (`xxxx-xxxx-xxxx`, 60 bits each), shown once at
  confirmation and at renewal, stored only as HMAC-SHA256 under a key derived from `SECRET_KEY`; each works once.
  Renewing replaces all of them.
- The TOTP secret is sealed with XChaCha20-Poly1305 under a key derived (HKDF) from `SECRET_KEY` and bound to the
  user ID (a secret copied to another account does not open). `SECRET_KEY` comes from the environment, else from
  `secrets/secret_key` (made at the first start when the folder exists), else, only when `PUBLIC_URL` is a
  loopback address, from a public development key; otherwise the server does not start. A changed `SECRET_KEY`
  breaks every authenticator: `kalibri admin reset-totp <user>` is the way out.
- Sign-in with a second factor: the right password gives `202 second_factor_required` and a session that can
  only send the code (`POST /api/v1/auth/totp`) or sign out, for 5 minutes and 3 codes; then the password is asked
  again. A recovery code is taken in the same field. Wrong codes are counted and paused like passwords (per
  account, no exemption for known networks), and after 100 wrong codes in a row TOTP codes are refused until a
  recovery code or a reset; a recovery code always works.
- "Second factor required" is an instance setting, on by default. `REQUIRE_SECOND_FACTOR=off` overrides it for an
  instance reachable only at home (the start logs a warning); unset, the setting decides. While it is required and
  not set up, a password session reaches only its profile, the set-up, the password change, the step-up and
  sign-out; the first-run wizard therefore starts with the second factor. Switching the factor off is allowed and
  leads straight back to the set-up while it is required.
- Step-up: the session's `authenticated_at` (password and, where set up, second factor) not older than 10
  minutes. `POST /api/v1/me/step-up` renews it with the password and a code (password only for an account
  without a second factor). A route that needs it takes the `StepUp` extractor; without a fresh sign-in it answers
  `403 step_up_required`, which the page turns into a dialog that retries the action. Used for: setting up,
  confirming and switching off the second factor, new recovery codes, the "second factor required" switch. A
  password change keeps the session's step-up time only for an account with a second factor (the code was not
  asked again). Since M0.12 the provider can renew it too (`max_age=0`, see below).
- Setting up, switching off and renewing end every other session of the account.
- Audit: `login_totp_required`, `totp_failed`, `totp_locked`, `totp_enabled`, `totp_disabled`,
  `totp_recovery_codes_renewed`, `totp_reset` (via the command), `step_up`, `password_check_failed`,
  `instance_settings_changed` for the switch. Never a secret or a code.
- Classes (new columns): `totp_credentials.secret_enc` and `totp_recovery_codes.code_hash` are **A** (through the
  `crypto` crate, never logged, never in a response after set-up, never cached or in a draft; keyed from
  `SECRET_KEY`, not the data key, see 3.2). `totp_credentials.confirmed_at`, `last_used_step`, `failed_codes`,
  `totp_recovery_codes.used_at`, `sessions.code_failures` and `instance_settings.require_second_factor` are **C**.

Decided in M0.12 (single sign-on, ported from Gefuel 0.13.2):

- OpenID Connect, authorization code flow with PKCE (S256), `state` and `nonce`; the provider's discovery document
  and keys are fetched on first use and cached (an hour; a failure for 15 seconds; unknown key IDs fetch the keys
  again at most every 10 seconds). The ID token is checked for signature (asymmetric algorithms only, never
  `none` or HS256), issuer, audience (and `azp` when there are several), expiry and nonce; the `iss` parameter of
  the answer (RFC 9207) is checked when sent and required when the provider says it sends it. The server's only
  outbound client: no redirects, time-outs, answers capped at 1 MiB, https only when the issuer is https.
- Settings: `OIDC_ISSUER`, `OIDC_CLIENT_ID`, `OIDC_CLIENT_SECRET` (all three or none; off without them),
  `OIDC_NAME` for the button, `OIDC_SIGNUP` only `invited`. The issuer is https, or http on a loopback address
  or with a local-development `PUBLIC_URL`. The client secret comes from the environment only (Gefuel reads no
  file for it), is held in a type that never prints and is never logged.
- An identity is the pair (issuer, subject). It is never matched by e-mail, username or display name; those
  are shown next to the link and nothing else. An identity linked to nobody, or to a disabled account, gets
  `?oidc_error=not_linked`: the provider signs nobody up (`invited`); invitations (M0.13) are the only way to a
  new account.
- The flow: `POST /api/v1/auth/oidc/start` (same origin, counted like a sign-in) stores the hashed `state`, a
  hash of a random browser binding, the nonce and the PKCE verifier for 10 minutes and sets the flow cookie
  `__Host-kalibri_oidc` (`SameSite=Lax`, so it survives the provider's redirect back). The callback
  (`GET /api/v1/auth/oidc/callback`) takes the flow once, only with both the state and the cookie, and answers
  with a redirect to the app (`/`, or `?oidc_error=<code>`); the flow cookie is always removed. The session
  cookie stays `SameSite=Strict`: the redirect back does not carry it, so the flow remembers the session it was
  started from (for linking and step-up, and to end it on a new sign-in).
- An OIDC session is never sent to set up Kalibri's second factor: **the provider is responsible for the second
  factor of its sign-ins** (as in Gefuel). The "second factor required" setting applies to password accounts.
- Linking (`POST /api/v1/me/oidc/link`) needs the step-up and asks the provider for a new sign-in (`prompt=login`,
  `max_age=0`, `auth_time` at most 60 seconds old). An identity already linked to another account is refused
  (`already_linked`). Linking replaces the session ID (the session's step-up time is kept); other sessions stay.
  Unlinking (`DELETE /api/v1/me/oidc/{id}`) needs the step-up, refuses the last way in
  (`409 last_sign_in_method`) and ends the account's other sessions that were opened through the provider.
- Step-up through the provider (`POST /api/v1/me/oidc/step-up`): the same new sign-in, with the account's own
  identity (`other_identity` otherwise), renews the session's `authenticated_at`. A sign-in through the provider
  counts as a step-up only when its `auth_time` is fresh (a silent sign-in with an old provider session does not).
- Break-glass: the instance setting `password_login` (`all` or `break_glass`, `PUT
  /api/v1/admin/instance/password-login`, admins with step-up). `break_glass` limits the password form to
  admins; it is refused without single sign-on and without an admin who has a password, and asks before it
  locks out users who have no linked identity (`409 users_without_single_sign_on` with their number, then
  `confirm`). It has no effect while single sign-on is not configured. A refused password sign-in answers
  `403 password_login_disabled` only after the right password and is not counted as a failure.
  `kalibri admin enable-password-login` on the host opens the form to everyone again.
- A provider that is down gives `503 oidc_unavailable` at the start, or `?oidc_error=unavailable` after the
  redirect; the password form keeps working for admins.
- `GET /api/v1/auth/options` (public) tells the sign-in page whether there is a provider button and whether the
  password form is for admins only.
- Audit: `login_succeeded` (`method: oidc`), `oidc_login_failed` (the reason only; without a flow at most once a
  minute per network), `oidc_linked` (the issuer), `oidc_unlinked` (how many sessions ended), `step_up`
  (`via: oidc`), `password_login_changed` (to, via admin or cli), `password_login_refused` (at most once a minute
  per account). Never a code, token, verifier, nonce or secret; the technical log gives the reason of a refusal
  and the client address.
- Classes (new columns): `auth_identities` (`issuer`, `subject`, `display_label`, `last_login_at`) and
  `login_flows` (`state_hash`, `browser_hash`, `nonce`, `pkce_verifier`, `return_to`, `purpose`, `expires_at`)
  are **C**: the flow's secrets are single-use, live 10 minutes and are worthless without the browser's cookie
  and the client secret. `instance_settings.password_login` is **C**. The ID and access tokens are never stored.

Decided in M0.13 (invitations and users, ported from Gefuel 0.13.2, without anything about vehicles or sharing):

- Invitations are made by admins only (`POST /api/v1/admin/invitations`, with the step-up), listed
  (`GET /api/v1/admin/invitations`, every admin's) and revoked (`DELETE /api/v1/admin/invitations/{id}`, no
  step-up: revoking only takes access away). Gefuel's routes sit under `/invitations` for every user with the
  "who may invite" setting; Kalibri has only the admins-only value of that setting, so the routes moved under
  `/admin` and the setting has no switch.
- An invitation is a link `PUBLIC_URL/invite#<token>`: 32 random bytes, base64url, in the fragment (the browser
  never sends it to a server, and the page takes it out of the address bar and the history at once). Only its
  SHA-256 is stored; the link is shown once in the answer to the creation and never again, never logged, never in
  the audit log. Single use, valid 7 days, at most 20 open per admin (`409 too_many_open_invitations`). An
  invitation counts only while its admin is enabled and still an admin; disabling an admin, taking the role away
  and resetting their password or second factor revoke their open invitations for good.
- The invitation page uses three public routes, each strictly rate-limited like a sign-in (10 a minute per
  network): `POST /api/v1/invitations/check` (who invited, until when), `POST /invitations/accept` (username,
  optional display name, password) and `POST /invitations/accept/oidc` (username, optional display name; the
  provider's new sign-in follows, `prompt=login`, `max_age=0`). A wrong, used, revoked, expired or made-up token
  gets one answer, `404 invitation_invalid`. The invitation is locked while the account is created, so two
  accepts at once make one account. Usernames follow the sign-in rules, a few official-sounding ones (`admin`,
  `support`, `kalibri` …) are reserved. The new account is no admin and gets a new session; a session the browser
  had ends. A new password account sets up its second factor next when the instance requires it.
- Sign-up through the provider fills the M0.12 seam: `OIDC_SIGNUP=invited` now means "with an invitation". The
  flow keeps the invitation, the username and the display name; the callback checks the invitation and the
  username again, refuses an identity that has an account already (`already_linked`, the invitation stays open),
  creates the account without a password, links the identity and counts the new sign-in as the step-up. While
  only admins may use passwords (break-glass), `accept` answers `403 password_login_disabled` and the page offers
  only the provider. Without an invitation the provider still signs nobody up.
- Admin user list (`GET /api/v1/admin/users`, 100 per page): username, display name, admin, disabled, must
  change the password, sign-in methods (password, second factor, linked identities) and the last activity (a day,
  `users.last_active_at`, kept up to date when a session is used). Never anything of an inventory.
- Admin actions, each with the step-up (Gefuel asks for the password again for each): disable or enable
  (`PUT /admin/users/{id}/disabled`; disabling ends every session at once and blocks the password and the
  provider), give or take the admin role (`PUT /admin/users/{id}/admin`), reset the password
  (`POST /admin/users/{id}/password-reset`: a one-time password of 20 characters, shown once, to be changed at the
  next sign-in; ends every session, lifts the sign-in pauses) and reset the second factor
  (`DELETE /admin/users/{id}/totp`, ends every session). Not on one's own account (`409 own_account`; one's own
  admin role may be given up while another admin remains), not on another enabled admin's password or second
  factor (`409 target_is_admin`: take the role first), not the password of an account without one
  (`409 single_sign_on_only`).
- Always one admin: disabling or demoting the last enabled admin is refused (`409 last_admin`), and so is
  leaving no enabled admin with a password during break-glass (`409 no_break_glass_admin`). The checks lock the
  admins, so two admins disabling each other at once leave one.
- Audit: `invitation_created` (expiry, never the token), `invitation_revoked`, `invitation_accepted` (`via`
  password or oidc, who invited), `invitation_refused` (no details; at most once a minute per network),
  `oidc_login_failed` with `invitation_invalid` or `username_taken`, `user_disabled`, `user_enabled`,
  `admin_granted`, `admin_revoked` (with the number of revoked invitations), `password_reset` and `totp_reset`
  (`via: admin`), `login_succeeded` (`via: invitation`) for the new account's first session.
- Classes (new columns): `invitations` (`token_hash`, `note`, `created_by`, `expires_at`, `accepted_at`,
  `accepted_by`, `revoked_at`, `created_at`) is **C**: the token exists only as its hash, and the note is the
  admin's own reminder for whom a link is (shown to admins only, never on the invitation page). `login_flows`
  (`invitation_id`, `signup_username`, `signup_display_name`) and `users.last_active_at` are **C**. The one-time
  password is never stored in clear (only its Argon2id hash, like every password).

#### Without HTTPS (M0.14b, ported from Gefuel 0.13.2)

To try Kalibri at home, `PUBLIC_URL` may be `http://` with an IP address of a private network, together with
`KALIBRI_BIND` on that address. Accepted only when set on purpose (the default stays `http://localhost:8080`), only
for RFC 1918 IPv4 (`10/8`, `172.16/12`, `192.168/16`) and `fc00::/7` IPv6 in brackets; never for a
name (where it leads is decided elsewhere), a public, shared (`100.64/10`) or link-local address, nor for
another spelling of an address (leading zeros, hex, a missing bracket, a zone). The origin is written anew from the
parsed address, scheme and port, as browsers write it, because over plain HTTP they send no `Sec-Fetch-Site` and the
`Origin` alone decides; another spelling would refuse every sign-in.

What it gives up, said in the install guide before the setting, in the log at every start, on the administration
and in the setup wizard:

- Passwords, codes and everything else cross the network unencrypted; whoever listens can take over a session.
- The session cookie is `kalibri_session` without `Secure` and `__Host-` (browsers drop such cookies over HTTP).
  Browsers do not tell ports apart for cookies: other apps on the same IP address, on any port, get it and can
  replace it.
- No HSTS. No secure context: no installed app, no service worker, no clipboard, no share sheet; the page offers
  only what the browser has (`src/lib/secure-context.ts`).
- `X-Forwarded-For` is never believed (`TRUSTED_PROXIES` has no effect): browsers talk to the app directly, and
  Docker may show them all with an address of its `web` network, which `TRUSTED_PROXIES` covers by default.
- Single sign-on is refused at the start: its codes and the session would cross the network unencrypted.

Unchanged: the cross-site check (against the rebuilt origin), `SameSite=Strict`, the sign-in limits and pauses, the
second factor and the step-up. Everything laxer for development stays on loopback: the public `SECRET_KEY` and an
identity provider over `http://` are refused at a private address. A request at another address, port or scheme
gets `403 cross_site`, which the page shows as "Kalibri is not set up for this address" with the setting to change.

### 4.2 Authorisation

- Deny by default: a route without a guard fails a test. Every route is in one of three routers: public (a short,
  explicit list: health, sign-in and, since M0.13, the invitation page's three routes), signed in, or admin (under `/api/v1/admin/`). One layer on the whole API
  refuses anything not public without a session (`401`), admin routes to non-admins (`403`), everything but
  sign-out and the password change to a session that must change its password, everything but the second-factor
  set-up (with its step-up), the password change and sign-out to an account that must still set up its second
  factor (`403 second_factor_required`), and everything but the code step and sign-out to a password step waiting
  for its code (`401`); the handlers repeat the check through their extractor (`CurrentUser`, `AdminUser`,
  `StepUp`). The three lists are fixed in `access.rs` and pinned by a test.
- Every domain query takes the inventory from the session, never from the request.
- An ID of another inventory answers `404`, exactly like an unknown ID.
- Nothing is shared between accounts; there is no feature that shows one user's data to another.
- The instance admin manages accounts and instance settings and sees no inventory but their own.
- There is always at least one enabled admin.

Decided in M1.2 (new; Gefuel has no inventory):

- The session lookup (one query per request) also finds the account's inventory. A domain handler takes the
  extractor `CurrentInventory`, which has the checks of `CurrentUser` and gives an `InventoryId`. Only the session
  lookup makes an `InventoryId`; there is no conversion from a bare UUID, so a domain query, which takes an
  `InventoryId` as its scope, cannot be scoped by an ID from the request. The same `InventoryId` is what field
  encryption binds a value to (`Place::inventory`, 3.2).
- A lookup by ID filters by both: `WHERE id = $1 AND inventory_id = $scope`; no row is `404 not_found`, the same
  answer for an unknown ID and another inventory's. `GET /api/v1/inventory` (the own one) and
  `GET /api/v1/inventories/{id}` (only the own one; the sample of the rule) are the first such routes.
- An account without an inventory (the invariant broken) gets `500` from every domain route, never data.
- Tests: `common::two_users` gives two signed-in users with an inventory each; every domain route's access test
  uses it to show that the second user gets `404` for the first one's IDs.
- Classes (new columns): `inventories.id`, `owner_id`, `created_at`, `updated_at` are **C**; `name` (at first the
  display name of the account) and `settings` are **B**.
- Classes of the lists (M1.3): in `categories`, `subcategories`, `manufacturers`, `vendors`, `calibres`,
  `calibre_aliases` and `calibre_accepts`, the names, name keys, aliases, `kind`, `reusable`, `url`, `note`,
  `low_stock_rounds` and the links between calibres are **B** (they say what is owned or where it was bought; a
  vendor of kind "person" names a person); IDs, `inventory_id`, `sort`, `hidden`, `version`, the timestamps and
  `inventories.lists_seeded_at` are **C**. No class A.
- Classes of the places (M2.1): in `places` and `facilities`, the names, name keys, `note`, `rate_rappen` and the
  link of a facility to its place are **B** (they say where someone shoots); IDs, `inventory_id`, `hidden`,
  `version` and the timestamps are **C**. No class A.
- Classes of the sessions (M2.2): in `range_sessions`, `date`, `place_id`, `facility_id` and `note`; in
  `session_lines`, `item_id`, `foreign_weapon` (may name a friend's gun), `ammo_type_id`, `foreign_ammo`,
  `foreign_calibre_id`, `shots`, `consumed`, `approximate`, `books_stock`, `unallocated` and `note`; in
  `session_line_boxes`, the box and its rounds; and `ammo_movements.session_line_id` are **B** (they say when, where
  and with what someone shot). IDs, `inventory_id`, `client_id` (a random ID made by the form), `sort`,
  `deleted_at`, `version` and the timestamps are **C**. No class A: a session names a weapon by its item, never by
  its serial number. Saving, editing and deleting sessions are ordinary edits and are not audited.
- Classes of defective rounds (after M2.6): `session_lines.defective` and `session_lines.defect_cause` are **B**
  (like the line's counts and remark; a cause is free text about the ammunition, not a secret). The product's list
  of defects (`GET /ammo/types/{id}/defects`) is bound to the inventory like every product route. No class A.
- Classes of events (M3.2): `events.name`, `date`, `place_id`, `facility_id`, `note`, `status`,
  `prep_include_self`, `finalised_at` and `snapshot` (the frozen settlement: names of products, amounts and shares
  per participant); `event_participants.name` and `name_key` (personal data of third persons: a first name is
  enough, kept per event, never logged or audited, not searchable beyond the inventory's own completion list),
  `is_self` and `paid_on`; `event_prep_rates.item_id` and `rate_rappen`; in `cost_lines` the section, description,
  quantity, prices, total and split; in `cost_shares` the tick and amount; `event_box_prices.box_id` and
  `price_rappen`; `range_sessions.event_id`, `session_lines.participant_id` and `foreign_price_rappen` are **B**
  (who shot what and owes how much). IDs, `inventory_id`, `event_id` of the child tables, `client_id`, `sort`,
  `deleted_at`, `version`, `created_at` and `updated_at` are **C**. No class A: a participant is a name typed for
  the event, never linked to an account, and the app gives them no access (F-29, F-32). Every event route takes
  `CurrentInventory` and looks up events, participants, cost lines, items and boxes of the body by `inventory_id`;
  another inventory's IDs answer `404`. Writing events and ticking "bezahlt" are ordinary edits and are not
  audited; deleting an event for good from the trash is (`trash_emptied`, with the count of events). The JSON export
  (M3.4) holds all of them and the sessions table names event and participant, with and without the sensitive
  fields like other class B; the export needs step-up and is audited as before, never with a name.
- Statistics (M4.1): no new column and no new class A field. `GET /statistics` takes `CurrentInventory` and binds
  every query (sessions, lines, movements, boxes, purchases, products) to its ID, so another inventory's sessions
  and boxes never count and its IDs never appear (tested with `common::two_users`). The answer is class B (dates,
  counts, amounts, IDs of sessions, places, calibres, products and purchases), has no name and no class A value, is
  `no-store` and never cached; discreet mode hides the page. Reading it is not audited, like the overview.

### 4.3 Class A on the way to the screen

- List and detail responses never contain class A. They say only whether a value exists.
- `GET /api/v1/items/{id}/sensitive` returns the values of one item: `no-store`, rate-limited (30 per minute and
  user), never cached by the service worker, never part of a draft.
- Every export is a bulk action: step-up and an audit entry. There is no "show all serial numbers" on a page (M4.3): the export with sensitive fields is the one way to all of them at once.
- The browser keeps revealed values in memory only and drops them after 30 seconds or on leaving the page.

Decided in M1.5 (new; Gefuel has no encrypted fields):

- The items API is the first to seal class A. `sensitive.rs` names the sealed columns (`DATA_KEY_COLUMNS`:
  `items.serial_number_enc`, `notes_enc`, `lender_enc`, `disposal_buyer_enc`, `disposal_note_enc`); a test compares
  the list with every `…_enc` column of the schema, so a new one cannot be forgotten by the rotation. The row ID is
  made in the app (UUIDv7) before the value is sealed, so the binding (3.2) holds from the first write.
- Lists and details carry `has_serial_number`, `has_notes`, `has_lender` and the disposal's `has_buyer` and
  `has_note`, never a value. A write takes a class A field as absent (kept), `null` or blank (cleared) or text
  (sealed); a validation error names the field and a code, never the value. The handler's request types print
  `[redacted]` in debug output, so a value cannot reach the log through a `{:?}`.
- `GET /api/v1/items/{id}/sensitive` answers each value as `{"state":"readable","value":…}` or
  `{"state":"unreadable"}` ("nicht entschlüsselbar": the data key is closed or the value does not open), `null`
  when there is none. 30 per minute and user (all sessions together; refill one every 2 seconds), the refusal
  audited at most once a minute (`sensitive_rate_limited`). A single reveal is not audited. `no-store` as every API
  answer.
- Closed data key: details, lists, totals and edits without a class A value work; a write that would set a class A
  value is refused with `409 data_key_unavailable`, never stored without it; a value not sent is kept as it is.
- The duplicate hint: a detail names the other live items of the inventory with the same `serial_bidx`
  (`serial_duplicates`). Finding by the full serial number is `POST /api/v1/items/serial-search` (the number in the
  body, not in a URL that a log or history keeps), exact match only. The text search `q` looks at manufacturer, model,
  description and label, never at class A.
- `kalibri admin rotate-data-key` (offline, 3.2): refused while any other client is connected to the database; locks
  the slots and the sealed tables, opens the old data key with the key file, seals every value again under a new one
  in the same place, makes the serial hashes again, wraps the new key in the `file` slot and removes the `recovery`
  slot (it holds the old key: a new kit is due, the command says so), all in one transaction, audited
  `data_key_rotated` with counts only. A value that did not open before stays as it is, without a hash. The items'
  `updated_at` does not change.
- Classes (new columns): `items.serial_number_enc`, `notes_enc`, `lender_enc`, `disposal_buyer_enc`,
  `disposal_note_enc` are **A**. `serial_bidx` is a keyed hash: it says only that two items share a number, handled
  like class C (never in a response; the API says which items are equal, not the hash). `category_id`,
  `subcategory_id`, `manufacturer_id`, `vendor_id`, `model`, `description`, `label`, `quantity`, `ownership`, the
  prices, `purchase_date`, `purchase_url`, `article_no`, `condition`, `round_count_start`, `history_unknown`,
  `prep_rate_rappen`, `status`, `disposal_kind`, `disposal_date`, `disposal_price_rappen` and `item_calibres` are
  **B**; IDs, `inventory_id`, `deleted_at`, `version`, `created_at` and `updated_at` are **C**.

Derived in M2.5: an item's `round_count`, `rounds_approximate` and `last_used` and the answer of
`GET /api/v1/items/{id}/usage` are **B** like the session lines they come from. Nothing new is stored.

Decided in M1.6 (the items pages):

- Each class A value is revealed on its own ("Seriennummer anzeigen"): the tap fetches `…/sensitive`, the page keeps
  only that field's value, in the component that shows it (`src/lib/items/reveal.ts`), and drops it after 30
  seconds, on "Verbergen", when the page is left, and also when the app goes into the background or the page is
  hidden (a locked phone shows nothing when it is unlocked). A value that does not open shows "nicht
  entschlüsselbar"; a `429` shows "Zu viele Abrufe in kurzer Zeit. Bitte in N Sekunden noch einmal." with the
  seconds of `Retry-After`.
- Editing, a stored class A value is not put into its field. The field stays empty with "Ein Wert ist gespeichert.
  Leer lassen, um ihn zu behalten"; the request leaves the field out, so it stays. "Zum Ändern anzeigen" loads the
  value into the field to change or clear it; it is held there, in memory, until the form is saved or left (not
  dropped after 30 seconds, which would take away what is being typed). Only a loaded field that is emptied clears
  the value.
- A full serial number is searched in a field of its own on the list ("Nach Seriennummer suchen"), sent in the body
  of `POST /items/serial-search`, and emptied after the search; the general search (`q` in the URL) never looks at
  class A. The form points out a serial number that exists already when the field is left.
- The draft store is one shared component (`FormDraft` in `src/lib/draft.svelte.ts` over `src/lib/draft.ts`). The
  names of the class A fields (`serial_number`, `notes`, `lender`, `buyer`, `remark`, `disposal_buyer`,
  `disposal_note`) are never written to the device, whatever a form hands over; the item and disposal forms also
  keep them outside the values that the draft sees.

Decided in M1.7 (accessories on weapons):

- Classes (new table `mounts`): `accessory_item_id`, `host_item_id`, `mounted_on`, `removed_on` and `note` (free
  text like an item's description) are **B**; `id`, `inventory_id`, `ended_by_disposal_of` and `created_at` are
  **C**. No class A field. Accessories that leave with a weapon get their own sealed copy of the buyer and remark
  (class A, bound to their row). Assigning and removing are ordinary edits and are not audited; each item disposed
  of is.

Decided in M1.8 (ammunition API):

- Classes (new tables `ammo_types`, `ammo_box_numbers`, `purchases`, `ammo_boxes`, `ammo_movements`, and
  `items.purchase_id`): the product's category, calibre, brand, `name`, `name_key`, bullet weight and kind, the
  default rounds, price and vendor, `article_no`, `url`, `reusable`; the purchase's `date`, `vendor_id`,
  `shipping_rappen` and `note`; the box's number, purchase, rounds, price, `lot_no`, `article_no`, `url`, `note`,
  `opened_on`, `emptied_on`; the movement's `rounds`, `reason`, `date` and `note`; the given numbers and
  `items.purchase_id` are **B** (they say what is owned, how much and where it was bought). IDs, `inventory_id`,
  `next_box_no`, `hidden`, `deleted_at`, `version` and the timestamps are **C**. No class A: none of these
  identifies a weapon, and a lot number is printed on many boxes alike.
- Bookings, purchases and merges are ordinary edits and are not audited (as items and lists).

Decided in M1.10 (export):

- Every export route (`POST /api/v1/export/items`, `/ammo-boxes`, `/movements`, `/all`) takes `CurrentInventory`
  (every query filters by the session's inventory) and `StepUp`, answers `no-store` (set by the route and by the
  layer for all of `/api`) with `Content-Disposition: attachment` and a file name without personal data
  (`kalibri-<what>-<day>.<ext>`, `-mit-sensiblen-feldern` when it holds class A). The page fetches the file and
  hands it to the browser's download; the service worker never answers or keeps `/api`.
- Class A is read from the database only when the request asks for it (`sensitive: true`, items and JSON); it is
  opened with the data key for that answer alone, never logged (the cells and the opened values print
  `[redacted]` in debug output), never part of an error. A closed data key refuses such an export with `409
  data_key_unavailable`; a value that does not open is "nicht entschlüsselbar" in the file (in the JSON `null`,
  named in `unreadable`).
- Audit `data_exported` with `what` (`items`, `ammo_boxes`, `movements`, `all`; from M2.7 `range_sessions`), `format` (`csv`, `xlsx`,
  `json`) and `sensitive`; the target is the inventory. Written after the file was made; a refused request writes
  none.
- No new column: the export stores nothing. The JSON leaves out the inventory's name (at first the account's
  display name) and every `inventory_id`.

Decided in M1.11 (import engine):

- Every import route (`POST /api/v1/import/uploads`, `DELETE /import/uploads/{id}`, `POST
  /import/uploads/{id}/preview`, `/commit`, `GET /import/batches`, `POST /import/batches/{id}/undo`) takes
  `CurrentInventory`; uploading, preview, commit and undo also take `StepUp` (discarding an upload and the list of
  batches do not: they reveal or change nothing). Every answer is `no-store`.
- The file is kept in the server's memory only, never written to disk, the database or the log: an upload belongs
  to one session and its inventory (another session, even of the same user, gets `404`), one per session (a new
  one replaces it), at most 4 on the instance (`503 busy` beyond), and goes 30 minutes after its last use, on
  commit, on discard, on sign-out and when replaced. The cells are wiped (`zeroize`) when it goes. Only one file
  is read at a time (`503 busy` while another is read). The preview names class A fields only as "has a value",
  never their content.
- Limits (8; refused with `422` and the field `file`): the file 10 MiB (`too_large`; the request body of the
  upload route 14 MiB, as the file comes base64 in JSON, all other routes keep 64 KiB), an XLSX at most 64 MiB
  unpacked and 1000 zip entries (`unpacked_too_large`), 20 sheets, 20 000 rows over all sheets, 100 columns,
  200 000 cells, 5000 characters a cell and 8 MiB of text (`too_many_sheets`, `too_many_rows`,
  `too_many_columns`, `too_many_cells`, `cell_too_long`, `too_much_text`). The type is told by the content (zip
  with `xl/workbook.xml`: XLSX; old Excel and other binary files: `unsupported_type`; else CSV). A formula cell
  gives its saved value; nothing is evaluated, and text that starts with `=`, `+`, `-` or `@` stays text.
- Classes of the new tables and columns: `import_batches.file_name` (as the browser named the file, without its
  path) and `summary` (sheet names and counts) are **B**; `import_rows.fingerprint` is a keyed hash (HMAC with
  the `index-v1` key over the row's sheet kind, header names and values; shows only that a row was imported
  before) and is handled as **C** like `serial_bidx`; `import_rows.sheet_kind`, `occurrence`, `batch_id`,
  `import_batch_id` on `items`, `categories`, `subcategories`, `manufacturers`, `vendors` and `calibres`, IDs,
  `inventory_id`, `created_at` and `undone_at` are **C**. Serial numbers are sealed for their row as typed ones.
- A closed data key refuses the upload with `409 data_key_unavailable` (the fingerprints and the serial numbers
  need it). After `rotate-data-key` rows imported before are no longer recognised (the index key changed).
- Audit `import_uploaded` (file type, number of sheets), `data_imported` (file type, kinds of sheets, counts of
  rows and of new entries per list) and `import_undone` (the counts); never the file name, a cell or a value.

Decided in M2.7 (import and export of sessions):

- No new class A field. New columns: `range_sessions.history` (a session of the past, from an import: its lines
  book no stock, also after an edit) is **B** like the session's other fields; `import_batch_id` on
  `range_sessions`, `places` and `facilities`, `items.to_complete` ("zu ergänzen": made by an import from a usage
  row, cleared by the first save) and the value `sessions` of `import_rows.sheet_kind` are **C**.
- A usage row names its weapon by maker, model, own label or serial number. The serial number is compared by its
  keyed hash (`serial_bidx`) only; a weapon kept as foreign gets the text "Hersteller Modell (Kürzel)" and never
  the serial number; a weapon created from the row gets it sealed like a typed one. The preview says only whether
  a weapon has one (`has_serial`).
- The choices of the plan for weapons (`item_id`, `category_id`) and ammunition (`ammo_type_id`) are looked up in
  the session's inventory; an ID of another inventory answers `404`.
- The export of the sessions (`POST /api/v1/export/range-sessions`) is a route like the other exports (M1.10):
  `CurrentInventory`, `StepUp`, `no-store`, a file name without personal data (`kalibri-schiessdaten-<day>`), audit
  `data_exported` with `what` `range_sessions`. The weapon's serial number (class A) is in the file only with
  `sensitive: true`; sessions in the trash are left out.

Decided in M1.13 (import pages):

- The pages keep the file's choices in memory. On the device (the draft store, per user) only the column mapping is
  stored: kind, header row and field per column, under a short hash of the sheet names and headers; never a cell, a
  list value, a description or the file name. Leaving the page discards the upload on the server.

Decided in M1.12 (import of items and ammunition):

- No new route and no new class A field. New columns, all **C**: `import_batch_id` on `calibre_aliases`,
  `ammo_types`, `purchases`, `ammo_boxes` and `ammo_movements`; the value `ammo` of `import_rows.sheet_kind`. The
  summary of a batch (**B**) also counts the aliases, products, purchases, boxes and movements it created. Imported
  boxes, products and aliases take the classes of their columns as typed ones (data-model.md 4; a Bemerkung goes
  into the box's note).
- The preview names a serial number twice in the file (`serial_twice`) or as an item of the inventory has it
  (`serial_exists`) by comparing the keyed hashes (`serial_bidx`); it never shows the number or which item has it.
- The new choices of the plan (`boxes[]` with `renumber` and `description`, `take_proposal`, `alias`) are checked
  like the others; a `description` like a product name (100 characters, no hidden characters). The audit entry
  `data_imported` lists `ammo` among the kinds and the new counts; no value.

### 4.4 Instance settings

The account system comes from Gefuel and stays as it is (one user is the normal case; more accounts are not
blocked). Only switches with the careful default:

| Setting | Default | Note |
|---|---|---|
| Second factor required | on | |
| Who may invite | admins only | Invitations are single-use links, valid 7 days; no open sign-up, ever |
| OIDC sign-up | with invitation only | |

## 5. Backups

| Topic | Decision |
|---|---|
| What | `pg_dump` of the whole database, nightly, by the `backup` service of the compose file (on by default in this app) |
| Encryption | Each dump is piped through `age` to the recipients in `KALIBRI_BACKUP_RECIPIENTS` (public keys). Unset: the first start makes a key pair, keeps the public key and puts the private key into the recovery kit and into `secrets/backup_identity`; the wizard asks to remove that file from the server once the kit is stored. An unencrypted dump is never written to the backup folder |
| Why asymmetric | The server only needs the public key. A thief with the server's backup folder cannot read the dumps (T1), and backups can be copied to a place that is not trusted |
| Retention | 30 daily and 12 monthly, as in Gefuel |
| Where | `backup/` next to `compose.yaml` (bind mount, mode 0700). The guide says: copy it to another machine, and keep the recovery kit somewhere else again |
| Restore | Into an emptied database, never over a filled one; `kalibri-backup check` and `restore` in the backup image and a wiki page; `./dev restore-check` proves the whole path in CI with made-up data, including "without data key" (since M1.1: another key file, the app starts, class B and the accounts work, the data key stays closed until the recovery code of the kit opens it) |
| Updates | The previous release must start on the updated database (`./dev upgrade-check`), as in Gefuel |
| Export in the app | A personal copy, not a backup: it holds one inventory, no accounts and no settings |

Decided in M0.15 (new; Gefuel's backup service ported as the base and encrypted):

- Image: the install's PostgreSQL image (same tag and digest as `db`, so `pg_dump` matches the server) plus `age`
  (the release archive of a pinned version, checked against its SHA-256 in the Dockerfile, for amd64 and arm64) and
  the script `kalibri-backup` (`deploy/docker/backup.sh`). Built by `./dev image` as `kalibri-backup:dev`, published
  with the app image (M0.19). `init` uses it too, for `age-keygen`.
- Never in clear on a disk: `pg_dump --format=custom` is piped straight into `age`, whose output goes to a hidden
  `.<name>.partial` in the target folder and is renamed only when the pipe succeeded and the file starts with the age
  header; a failed or interrupted one is removed (at the latest at the next start). The container's root file
  system is read-only and `/tmp` is in memory, so there is no other place a clear dump could land. A copy (the
  monthly one) is made from the encrypted file.
- Key pair: made once by `init` when `KALIBRI_BACKUP_RECIPIENTS` is empty and `secrets/backup_recipient` does not
  exist: `secrets/backup_identity` (private, mode 0400, owner the app) and `secrets/backup_recipient` (public, 0444).
  Never replaced; deleting the private key once it is stored is safe. The backup container mounts `secrets/`
  read-only and runs as uid 70: it can read `db_password` (owner 70) and the public key, not `secret_key`, the private
  key or (M1.1) the data key. The app can read the private key, for the recovery kit of M1.1. *Why `init` and not the
  backup: only `init` may write to `secrets/`, and the backup should never hold the private key.*
- Threat model: a stolen backup folder, or a copy of it on an untrusted machine, opens nothing (T1). A stolen server
  still holds the private key until the admin removes it; its live database holds the same data anyway, but the
  key would also open every older copy elsewhere, so the wiki (and from M1.1 the wizard) asks to store it away and
  delete the file.
- The pair is post-quantum (ML-KEM-768 + X25519, `age-keygen`'s default in the pinned age 1.4.0): the dumps are meant to be
  copied to other places and kept for a year. Own recipients may be classic keys; age refuses a mix of both.
  `KALIBRI_BACKUP_RECIPIENTS` takes comma-separated public keys; a private key given there is refused without being
  shown.
- Schedule and retention: a dump at the start when none from the last 24 hours exists, then daily at `BACKUP_HOUR`
  (UTC, default 3); `BACKUP_KEEP_DAILY` 30 and `BACKUP_KEEP_MONTHLY` 12 (the first dump of a month; 0 keeps none). The
  health check is unhealthy when the last dump failed or the newest is older than 26 hours.
- Files and folder: the dumps are mode 0600, the folder 0700, both owned by uid 70 (PostgreSQL's user in the image).
  No backup group: the files are copied with `sudo`, and a group would only widen who can delete them.
- Restore: `kalibri-backup restore [--replace] <file>` with the private key on standard input (kept in memory, never
  in a file or log). It checks first, changing nothing: the key opens the whole archive, and no other connection
  uses the database (the app is stopped). Without `--replace` only into a database without tables; with it, the
  current state is first dumped, encrypted, to `before-restore/`, then the database is dropped and created again.
  `pg_restore --single-transaction --exit-on-error --no-owner --no-privileges`: all or nothing, and the dump fits
  any role name. `kalibri-backup check <file>` only decrypts and lists the archive. These replace the
  `kalibri admin restore-check` named earlier: the app image has no PostgreSQL tools, the backup image has them.
- Classes: no new column. The backup private key is a secret of the instance like `secret_key` (never logged,
  never in the repository; `repo-check.sh` also finds post-quantum `AGE-SECRET-KEY-PQ-1` keys); the public key is
  not secret. A dump holds everything, class A only in its encrypted form (M1.1).
- Not in M0.15: the recovery kit in the wizard (M1.1, 3.3), which will carry this private key together with the data
  key's recovery code and ask to delete `secrets/backup_identity`. Until then the wiki shows `sudo cat` on the host.

## 6. On the screen and on the device

| Topic | Decision |
|---|---|
| Masking | Class A is masked until tapped (section 4.3) |
| Discreet mode | A switch that hides counts, values and totals and shortens weapon names to their label or model; remembered per device. Built in M1.6: the switch is in the header of every page that shows values (the items pages for now; the top bar takes it when the navigation comes), stored in the browser's storage as a setting of the device (not of the account, so signing out leaves it). It hides prices, the totals, the counts of the groups and the round counts, and names every item by its label or model. Forms are not masked (what is typed stays visible), and a class A value can still be revealed with a tap |
| Page titles | The browser tab and the task switcher show "Kalibri" on every page, never a section or an item (checked on every page the browser tests visit, M4.3) |
| Service worker | Caches the app's own files only (`index.html`, the build's files, icons, manifest; fetched when a version is installed); never a response of `/api`, none marked `no-store` or `private`, and it answers no request to `/api`. There is no offline copy of any data. Without a connection a page that is loaded again keeps the account in memory only, never stored |
| Drafts | An unsaved form is kept in the browser's storage of that device: the fields as typed, without class A (a serial number or note typed into a new item is held in memory only and must be typed again after a reload). Deleted on save, discard, sign-out, an ended session and another account signing in |
| Clipboard | The settlement text is copied only on a tap and contains a first name, shots and amounts; no weapon, no serial number |
| Files | Exports name what they contain before they are made; "without sensitive fields" is offered first |

## 7. No third parties

| Rule | Detail |
|---|---|
| Browser | Every request goes to the app's own origin: fonts, icons and scripts are part of the image. The CSP allows `'self'` only; a browser test fails on any other request |
| Server | Calls nobody, with one exception: the OIDC provider, when configured. No update check, no telemetry, no error reporting, no exchange rates, no map |
| Links | A "Link zum Kaufort" is text until the user taps it; no preview, no favicon fetch, no price lookup. Opened with `noreferrer`, so the shop does not learn where the click came from |
| Logs | Technical events only: no field contents, no query strings with data, addresses shortened after 30 days; logs stay in the container's output |
| Cookies | The session cookie only |

## 8. Application and containers

- Input is validated at the API boundary with length limits; SQL only through `sqlx` with bound parameters.
- Error messages to the client never contain row contents; server errors carry an ID to find them in the log.
- The only upload is the import file: size limit, type checked by content, parsed in memory with limits on rows,
  cells and decompressed size, never written to disk. The app stores no files. (The limits: 4.3, "Decided in
  M1.11".)
- Security headers on every response as in Gefuel (strict CSP with the hash of the one start script, HSTS,
  `nosniff`, `Referrer-Policy: same-origin`, `frame-ancestors 'none'`, `Permissions-Policy` with everything off).
  Decided in M0.6:
  - The CSP of the app allows `'self'` only, also for pictures (no `data:` or `blob:`), and no inline script
    except the SvelteKit start script. Its `sha256` hash is computed when the server starts, from the
    `index.html` it serves, so a new frontend build needs no change in the code (the server is restarted after
    a rebuild, as an update does anyway). API answers get `default-src 'none'; frame-ancestors 'none'`.
  - Also sent: `X-Frame-Options: DENY`, `Cross-Origin-Opener-Policy` and `Cross-Origin-Resource-Policy`
    `same-origin`; HSTS only when `PUBLIC_URL` is `https://`. The invitation page sends no referrer at all.
  - Caching: every `/api` answer, errors included, is `no-store`; the hashed files under `/_app/immutable/`
    are `immutable` for a year; everything else, `index.html` too, is `no-cache` (always revalidated, as in
    Gefuel: it holds no data, and the service worker of M0.17 needs it fresh, not absent).
  - Unknown app paths get `index.html` (client-side routing); unknown `/api` paths, missing files and path
    traversal get a `404`. Precompressed `.br` and `.gz` files of the build are sent to browsers that take them.
- Containers: read-only root file system, all capabilities dropped, `no-new-privileges`, non-root, memory and PID
  limits, no core dumps, the database on an internal network without a route out. Decided in M0.14: the app's own
  network (`web`) cannot be internal, because Docker publishes a port only from a network with a route out; instead
  the app makes no outgoing request except to the OIDC provider when one is configured (no other code path opens a
  connection), and the browser test guard of M0.16 checks the browser side.
- The port is published on `127.0.0.1` only by default. Reaching the app from a phone is the installer's decision:
  the home network, a VPN, or a reverse proxy with HTTPS. The guide describes the three and what each exposes, and
  how to try it at a private IP address without HTTPS (4.1 "Without HTTPS").

## 9. Audit log

| Logged | Not logged |
|---|---|
| Sign-ins and failed sign-ins, sign-outs, session ends, step-ups | Passwords, codes, tokens |
| Changes of sign-in methods, admin actions on accounts, instance settings | |
| Exports, imports and their undo, "show all serial numbers", recovery kit made and confirmed, data key made, recovered or replaced, key file rotated (M1.1: `data_key_created`, `recovery_kit_created`, `recovery_kit_confirmed`, `data_key_recovered`, `key_file_rotated`, `data_key_replaced`; M1.10: `data_exported` with what, format and whether with sensitive fields; M1.11: `import_uploaded`, `data_imported`, `import_undone` with counts only) | File contents, field values, keys and codes |
| Disposal of an item and its undo, emptying the trash, deleting an inventory (M1.5: `item_disposed` with the kind and whether it changed a disposal, `item_disposal_undone`; M1.14: `trash_emptied` for one row or the whole trash deleted for good, with the counts of items and boxes and whether it was all) | Ordinary edits (the stock ledger is the history of the stock), the buyer and remark of a disposal |
| Data key rotated (M1.5: `data_key_rotated`, with counts), `/sensitive` refused for its rate limit (`sensitive_rate_limited`, at most once a minute and user) | Single reveals of one item |

Each user sees their own entries (Übersicht → Sicherheit), an admin the account and instance entries of everyone, never
inventory actions of others. Entries are kept 400 days.

Decided in M4.3 (the threat-model review found the list and the deletion missing):

- `GET /api/v1/me/audit`: the user's own entries, newest first, 50 a page (`before` cursor): what they did, the failed
  sign-ins on their account and what an admin or the host did to it (the target is the account). `GET
  /api/v1/admin/audit` (admins): every entry except the inventory actions of other users (`item_disposed`,
  `item_disposal_undone`, `sensitive_rate_limited`, `data_exported`, `data_imported`, `import_uploaded`,
  `import_undone`, `trash_emptied`), with the acting username. An entry shows when, what and the address as stored
  (full for 30 days, then its network); never its details or target. Reading the log is not audited. Both lists are on
  Übersicht → Sicherheit, with the signed-in devices ("Abmelden", "Alle anderen abmelden") of 4.1.
- Entries older than 400 days are deleted with every new entry (like the shortening of the address) and at each start,
  so an instance that was idle for a long time is cleaned up too. No new column; nothing new is stored.

Client address (decided in M0.8): an entry made for a request keeps the **full** client address for 30 days,
then only its network (IPv4 /24, IPv6 /48). *Why: failed sign-ins from outside are exactly what the owner wants
to see, and to block, while they are recent; after a month the network still says "from outside" or "from
home", but the log is no longer a 400-day record of where the owner was.* The shortening runs with every new
entry until the job runner exists (a partial index keeps it cheap). The typed username of a failed sign-in is
never stored (it may be a password typed into the wrong field); the entry names the account only when it
exists. The technical log names the client address of a failed sign-in, for tools like fail2ban.

## 10. Legal context (product context, not advice)

The app stores what the user decides to store and checks nothing against any law. It keeps no documents and no
permit records (decided); whatever papers the law expects stay where they are today. The remaining points are
listed in [open-questions.md](open-questions.md), "Legal context".

The names of participants and of buyers and lenders are personal data of third persons: they are kept minimal (a
first name is enough for an event; buyer and lender are encrypted and optional). The app has no legal pages because
it has no public pages.
