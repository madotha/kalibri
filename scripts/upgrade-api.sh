#!/bin/sh
# The API side of `./dev upgrade-check`, run in a curl container next to the app:
#   upgrade-api.sh setup <base-url> <state-dir>      fills an empty instance with made-up data through its API
#   upgrade-api.sh verify <base-url> <state-dir>     checks that data, the sessions and new sign-ins work
#   upgrade-api.sh sessions <base-url> <state-dir>   only the sessions of the baseline (no release yet): the
#                                                    tokens in <state-dir>/<who>.token, made by ./dev itself
#   upgrade-api.sh data-key-closed|data-key-open <base-url> <state-dir>
#                                                    restore-check: the data key is closed (another key file)
#                                                    or open again; no kit can be made while it is closed
# `setup` talks to the previous release, `verify` to the previous and to the new one, so
# only use routes both have. The state directory (in the container's memory) holds the
# generated passwords, the invitation tokens and the session cookies between the calls.
# INITIAL_ADMIN_PASSWORD: the admin's first password (setup only). The app runs with
# REQUIRE_SECOND_FACTOR=off: the check is about the data, not the second factor.
set -eu
mode="${1:?usage: upgrade-api.sh setup|verify|sessions <base-url> <state-dir>}"
base="${2:?base-url missing}"
state="${3:?state-dir missing}"
failed=0
pass() { echo "  ok   $*"; }
fail() { echo "  FAIL $*" >&2; failed=1; }

# call <cookie jar> <method> <path> [json]: status code on stdout, answer in $state/body.
call() {
  jar="$state/$1.cookies"; method="$2"; path="$3"; data="${4:-}"
  touch "$jar"
  : > "$state/body"
  set -- -sS --max-time 30 -o "$state/body" -w '%{http_code}' -X "$method" -b "$jar" -c "$jar" -H "Origin: $base"
  [ -z "$data" ] || set -- "$@" -H 'Content-Type: application/json' --data "$data"
  curl "$@" "$base/api/v1$path" || true
}
# expect <label> <status> <call arguments...>
expect() {
  label="$1"; want="$2"; shift 2
  got="$(call "$@")"
  if [ "$got" = "$want" ]; then pass "$label"; else fail "$label: expected $want, got $got"; return 1; fi
}
# has <label> <text>: the last answer contains the text.
has() { if grep -qF -- "$2" "$state/body"; then pass "$1"; else fail "$1"; fi; }
random() { head -c 48 /dev/urandom | base64 | tr -dc 'A-Za-z0-9' | cut -c 1-24; }
get() { cat "$state/$1"; }
login() { printf '{"username":"%s","password":"%s"}' "$1" "$2"; }

# invite <file> <note>: creates an invitation as the admin and saves its token.
invite() {
  expect "invitation created ($2)" 201 admin POST /admin/invitations "{\"note\":\"$2\"}" || return 1
  sed -n 's/.*"link":"[^"#]*#\([^"]*\)".*/\1/p' "$state/body" > "$state/$1"
  [ -s "$state/$1" ] || { fail "no token in the invitation link"; return 1; }
}

case "$mode" in
  setup)
    random > "$state/admin.pw"
    random > "$state/user.pw"
    expect "admin signs in with the first password" 200 admin POST /auth/login "$(login admin "$INITIAL_ADMIN_PASSWORD")" || exit 1
    expect "admin sets a new password" 204 admin POST /me/password \
      "{\"current_password\":\"$INITIAL_ADMIN_PASSWORD\",\"new_password\":\"$(get admin.pw)\"}" || exit 1
    expect "instance settings saved" 200 admin PUT /admin/instance \
      '{"instance_name":"Upgrade check","default_language":"en"}' || exit 1
    # The recovery kit (a release before it has no such route: 404). Its code stays in the state
    # directory for restore-check's "without data key".
    kit="$(call admin POST /admin/recovery-kit)"
    case "$kit" in
      201)
        sed -n 's/.*"recovery_code":"\([0-9A-Z-]*\)".*/\1/p' "$state/body" > "$state/recovery.code"
        : > "$state/body"
        [ -s "$state/recovery.code" ] && pass "recovery kit made" || { fail "no recovery code in the kit"; exit 1; }
        expect "recovery kit confirmed" 200 admin POST /admin/recovery-kit/confirm || exit 1
        ;;
      404) pass "no recovery kit in this release" ;;
      *) fail "recovery kit: expected 201, got $kit"; exit 1 ;;
    esac
    expect "setup completed" 200 admin POST /admin/setup/complete || exit 1
    invite used.token "used invitation" || exit 1
    expect "second user accepts the invitation" 200 user POST /invitations/accept \
      "{\"token\":\"$(get used.token)\",\"username\":\"upgrade-user\",\"display_name\":\"Upgrade User\",\"password\":\"$(get user.pw)\"}" || exit 1
    invite open.token "open invitation" || exit 1
    ;;
  verify)
    expect "health answers" 200 none GET /health || true
    for who in admin user; do
      name="admin"; [ "$who" = admin ] || name=upgrade-user
      if expect "$name: the session from before is still valid" 200 "$who" GET /me; then
        has "$name: is the same user" "\"username\":\"$name\""
      fi
      : > "$state/$who-new.cookies"
      expect "$name: signs in with the password" 200 "$who-new" POST /auth/login "$(login "$name" "$(get "$who.pw")")" || true
    done
    if expect "admin reads the instance settings" 200 admin-new GET /admin/instance; then
      has "instance name kept" '"instance_name":"Upgrade check"'
      has "language kept" '"default_language":"en"'
    fi
    if expect "admin lists the users" 200 admin-new GET /admin/users; then
      has "second user kept" '"display_name":"Upgrade User"'
    fi
    if expect "admin lists the open invitations" 200 admin-new GET /admin/invitations; then
      has "open invitation kept" '"note":"open invitation"'
      if grep -qF '"note":"used invitation"' "$state/body"; then fail "the used invitation is open again"; else pass "used invitation is not open"; fi
    fi
    expect "open invitation still works" 200 none POST /invitations/check "{\"token\":\"$(get open.token)\"}" || true
    expect "used invitation is refused" 404 none POST /invitations/check "{\"token\":\"$(get used.token)\"}" || true
    ;;
  sessions)
    expect "health answers" 200 none GET /health || true
    for who in admin user; do
      name="admin"; [ "$who" = admin ] || name=upgrade-user
      printf '%s\tFALSE\t/\tFALSE\t0\tkalibri_session\t%s\n' localhost "$(get "$who.token")" > "$state/$who.cookies"
      if expect "$name: the session from before is still valid" 200 "$who" GET /me; then
        has "$name: is the same user" "\"username\":\"$name\""
        has "$name: keeps the display name" "\"display_name\":\"Upgrade $who\""
      fi
    done
    ;;
  data-key-closed)
    expect "admin signs in" 200 admin-keys POST /auth/login "$(login admin "$(get admin.pw)")" || exit 1
    if expect "admin reads the state of the recovery kit" 200 admin-keys GET /admin/recovery-kit; then
      has "the data key is closed" '"data_key_available":false'
    fi
    if expect "no kit while the data key is closed" 409 admin-keys POST /admin/recovery-kit; then
      has "... because of the data key" '"data_key_unavailable"'
    fi
    ;;
  data-key-open)
    if expect "admin reads the state of the recovery kit" 200 admin-keys GET /admin/recovery-kit; then
      has "the data key is open again" '"data_key_available":true'
      has "the kit is still the confirmed one" '"confirmed_at":"'
    fi
    ;;
esac
exit "$failed"
