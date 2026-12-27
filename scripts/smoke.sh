#!/bin/sh
# Smoke test against a running Kalibri server: ./scripts/smoke.sh <base-url>
# Needs only curl and POSIX sh; ./dev e2e runs it in a curl container on the install's network.
# The details of every header are pinned by unit tests (backend security.rs); this checks
# that the built image serves the built app with them.
set -eu
base="${1:?usage: smoke.sh <base-url>}"
failed=0
pass() { echo "  ok   $*"; }
fail() { echo "  FAIL $*" >&2; failed=1; }
headers="$(mktemp)"
body="$(mktemp)"
trap 'rm -f "$headers" "$body"' EXIT

# get <path>: fetches into $headers/$body, prints the status code.
get() { curl -sS --max-time 10 -o "$body" -D "$headers" -w '%{http_code}' "$base$1"; }
header() { grep -i "^$1:" "$headers" | head -n 1 | tr -d '\r' || true; }

[ "$(get /api/v1/health)" = 200 ] && pass "health answers 200" || fail "health"
grep -q '"status":"ok"' "$body" && pass "health says ok" || fail "health body"
header cache-control | grep -qi no-store && pass "API answers are no-store" || fail "API cache-control: $(header cache-control)"
header content-security-policy | grep -q "default-src 'none'" && pass "API answers carry the API CSP" || fail "API CSP: $(header content-security-policy)"

[ "$(get /login)" = 200 ] && pass "sign-in page served (200)" || fail "sign-in page status"
grep -q '<html' "$body" && pass "the sign-in page is the app" || fail "sign-in page body"
header content-security-policy | grep -q "default-src 'self'" && pass "the page carries a CSP" || fail "CSP header missing"
header content-security-policy | grep -q "script-src 'self' 'sha256-" && pass "CSP allows only the hashed start script" || fail "CSP script-src"
header content-security-policy | grep -q "frame-ancestors 'none'" && pass "CSP forbids framing" || fail "CSP frame-ancestors"
header x-content-type-options | grep -qi nosniff && pass "nosniff set" || fail "nosniff missing"
header x-frame-options | grep -qi deny && pass "X-Frame-Options DENY" || fail "X-Frame-Options missing"
header referrer-policy | grep -qi same-origin && pass "Referrer-Policy same-origin" || fail "Referrer-Policy: $(header referrer-policy)"
[ -n "$(header permissions-policy)" ] && pass "Permissions-Policy set" || fail "Permissions-Policy missing"
header cross-origin-opener-policy | grep -qi same-origin && pass "Cross-Origin-Opener-Policy same-origin" || fail "COOP missing"
header cache-control | grep -qi no-cache && pass "the page is no-cache" || fail "page cache-control: $(header cache-control)"
# HSTS only for an https:// PUBLIC_URL; the install without settings is http://localhost.
[ -z "$(header strict-transport-security)" ] && pass "no HSTS on plain http" || fail "HSTS on plain http"

[ "$(get /api/v1/auth/options)" = 200 ] && pass "sign-in options answer 200" || fail "sign-in options status"
grep -q '"password_login"' "$body" && pass "sign-in options name the password sign-in" || fail "sign-in options body"

[ "$(get /api/v1/does-not-exist)" = 404 ] && pass "unknown API path is a 404" || fail "unknown API path"
grep -q '<html' "$body" && fail "unknown API path returned the page" || pass "unknown API path does not return the page"

[ "$(get /some/client/route)" = 200 ] && pass "unknown page path falls back to index.html" || fail "SPA fallback"

# A hashed asset named by the app's own index page.
get / >/dev/null
asset="$(grep -o '/_app/immutable/[A-Za-z0-9_./-]*\.js' "$body" | head -n 1 || true)"
if [ -z "$asset" ]; then
  fail "no hashed asset found in index.html"
else
  [ "$(get "$asset")" = 200 ] && pass "hashed asset served ($asset)" || fail "asset status"
  header cache-control | grep -qi immutable && pass "hashed asset is immutable" || fail "asset cache-control: $(header cache-control)"
fi

exit "$failed"
