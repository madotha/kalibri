#!/bin/sh
# Repo checks, run by `./dev check` (and so by `./dev ci`), and by the pre-push hook for a commit
# that has no `./dev ci` yet. Plain POSIX tools, git and unzip, no containers. Checks of parts that do not exist yet
# (workflows, migrations, compose files, versions) start to apply with those files.
#
#  1. No secrets (private keys, well-known token formats, `age` secret keys, passwords with
#     real-looking values).
#  2. No machine-specific strings: generic patterns below (home paths, private IPv4 addresses)
#     plus your own list in the git-ignored file `.repo-check.local` (one extended regular
#     expression per line, `#` starts a comment; case-insensitive). Put real host names, domains,
#     personal names, shops, ranges and serial numbers there, never in a committed file.
#  3. No real-world data: no spreadsheet anywhere in the checkout, and no dump or PDF that could be
#     committed, except in testdata/.
#  4. Serial numbers in testdata/ (spreadsheets are unpacked) are invented:
#     a) a field or CSV column named like a serial number is empty or starts with `DEMO-`;
#     b) no value looks like a serial number: 1 to 4 capitals followed by 4 or more digits.
#  5. The last commits carry the identity of the local git config, if one is set.
#  6. Workflows: actions pinned by commit SHA, top-level `permissions: {}` (rights per job), no
#     `pull_request_target`.
#  7. Released migrations unchanged (compared with the newest `v*` tag, if any).
#  8. Every Docker network has an explicit subnet: an automatic one can take the range of the
#     machine's own network and cut all its containers off.
#  9. No dead links in README.md and docs/wiki/ (scripts/wiki.sh check: relative links, anchors,
#     addresses into this repository and its wiki, every page in the sidebar).
# 10. Versions in backend/Cargo.toml, frontend/package.json and CHANGELOG.md agree.
# 11. Every operation of backend/openapi.json has a name of its own (`operationId`): the generated
#     TypeScript types are keyed by it.
# 12. Images from elsewhere are pinned by digest (T10): every `FROM` and base-image `ARG` of the
#     Dockerfiles, every `image:` of the compose files but this app's own (by version) and the
#     tool images built here, and the tool images of ./dev.
# 13. Every link of the frontend that opens a new tab has `rel="noopener noreferrer"` (T9).
#
# A line that must stay despite matching a pattern can carry the marker `repo-check: allow`.
set -eu

cd "$(dirname "$0")/.."
failed=0
fail() { echo "repo-check: $*" >&2; failed=1; }
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# Files that are tracked or not ignored (so uncommitted work is checked too).
all="$(git -c core.quotepath=off ls-files --cached --others --exclude-standard)"
# Text files to scan; this script holds the patterns, so it is not scanned for them.
files="$(printf '%s\n' "$all" | grep -v -e '^scripts/repo-check\.sh$' -e '\.\(png\|jpg\|jpeg\|gif\|ico\|woff2\?\)$' || true)"

printf '%s\n' "$files" | while IFS= read -r f; do [ ! -f "$f" ] || printf '%s\0' "$f"; done > "$tmp/files"

# scan <label> <pattern> [<ignore-pattern>]: prints matching lines, fails if there are any.
scan() {
  label="$1"; pattern="$2"; ignore="${3:-^\$}"
  hits="$(xargs -0 grep -H -I -n -i -E -e "$pattern" -- < "$tmp/files" 2>/dev/null | grep -v -i -E -e 'repo-check: allow' | grep -v -i -E -e "$ignore" || true)"
  if [ -n "$hits" ]; then
    fail "$label:"
    printf '%s\n' "$hits" | sed 's/^/    /' >&2
  fi
}

# Spreadsheets in testdata/ are zip files: unpack their text for checks 2 and 4.
printf '%s\n' "$all" | grep -i -E '^testdata/.*\.(xlsx|xlsm|ods)$' > "$tmp/sheets" || true
while IFS= read -r f; do
  [ -f "$f" ] || continue
  out="$tmp/$(printf '%s' "$f" | tr '/' '_').txt"
  unzip -p "$f" '*.xml' 2>/dev/null | sed 's/<[^>]*>/ /g' > "$out" || fail "$f: cannot unpack, so it cannot be checked"
done < "$tmp/sheets"

# 1. Secrets
scan "private key" '-----BEGIN [A-Z ]*PRIVATE KEY-----'
scan "age secret key" 'AGE-SECRET-KEY-(PQ-)?1[0-9A-Z]{20,}'
scan "token in a well-known format" \
  '(ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{20,}|AKIA[0-9A-Z]{16}|xox[abprs]-[A-Za-z0-9-]{10,}|AIza[0-9A-Za-z_-]{35}|sk-[A-Za-z0-9]{32,}'
# name = value with a long value; the documented placeholders (change-me, example, ...) and
# references (${VAR}, <name>, $VAR) are fine. So is code: an unquoted value that is an
# expression (`x.field`, `call(`) or a snake_case name (`must_change_password: other_field`).
# Quoted values and other bare values (`TOKEN=abc123...`) are always reported.
scan "password or token with a real-looking value" \
  '(password|passwd|secret|token|api[_-]?key)[A-Za-z0-9_]*["'"'"']?[[:space:]]*[=:][[:space:]]*["'"'"']?[A-Za-z0-9+/_.=-]{12,}' \
  'change-?me|example|placeholder|dummy|your-|xxx|redacted|test|\$\{|\$[A-Z_]+|<[a-z_ -]+>|secret_?(key|file)|token_?(hash|file)|[^0-9][=:][[:space:]]*&?(mut )?[a-z_][a-z0-9_]*(::[a-z_][a-z0-9_]*)*[.(]|[^0-9][=:][[:space:]]*[a-z]+(_[a-z]+)+([^A-Za-z0-9_"'"'"'.(]|$)'

# 2. Machine-specific strings
scan "home directory path" '/(Users|home)/[A-Za-z0-9._-]+/' '/home/(user|runner|node|nonroot|app)/|/Users/<'
# 192.168.10.20 (and .21, "another one") is the made-up address of the install guide and the tests (plain HTTP at
# a private address): it stands in copyable examples, where a marker cannot.
scan "private IPv4 address" '(^|[^0-9.])(10\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}|192\.168\.[0-9]{1,3}\.[0-9]{1,3}|172\.(1[6-9]|2[0-9]|3[01])\.[0-9]{1,3}\.[0-9]{1,3})([^0-9]|$)' \
  '192\.168\.10\.2[01]([^0-9]|$)'
if [ -f .repo-check.local ]; then
  grep -v -e '^[[:space:]]*#' -e '^[[:space:]]*$' .repo-check.local > "$tmp/patterns" || true
  while IFS= read -r p; do
    rc=0; echo | grep -q -E -e "$p" 2>/dev/null || rc=$?
    [ "$rc" -le 1 ] || { fail "invalid regular expression in .repo-check.local: $p"; continue; }
    scan "string from .repo-check.local ($p)" "$p"
    if printf '%s\n' "$all" | grep -q -i -E -e "$p"; then
      fail "a file name matches .repo-check.local ($p)"
    fi
    for t in "$tmp"/*.txt; do
      [ -f "$t" ] || continue
      ! grep -q -i -E -e "$p" "$t" || fail "a spreadsheet in testdata/ matches .repo-check.local ($p): $(basename "$t" .txt)"
    done
  done < "$tmp/patterns"
else
  echo "repo-check: note: no .repo-check.local (your own list of forbidden strings); see the header of this script." >&2
fi

# 3. Real-world data. Spreadsheets are looked for on disk, ignored ones too: real files do not
# belong into the checkout at all.
sheets="$( {
  find . \( -name .git -o -name node_modules -o -name target -o -path ./testdata -o -path ./.claude/worktrees -o -path ./.e2e \) -prune -o \
    -type f \( -iname '*.xlsx' -o -iname '*.xlsm' -o -iname '*.xls' -o -iname '*.ods' -o -iname '*.csv' -o -iname '*.tsv' \) -print | sed 's|^\./||'
  printf '%s\n' "$all" | grep -i -E '\.(xlsx|xlsm|xls|ods|csv|tsv)$' | grep -v '^testdata/' || true
} | sort -u)"
[ -z "$sheets" ] || fail "spreadsheet outside testdata/:
$sheets"
dumps="$(printf '%s\n' "$all" | grep -i -E '\.(pdf|dump|dump\.age|sql|db|sqlite3?)$' | grep -v -E '^(testdata|backend/migrations)/' || true)"
[ -z "$dumps" ] || fail "dump, database or PDF outside testdata/:
$dumps"

# 4. Serial numbers in testdata/
serials="$( {
  printf '%s\n' "$all" | grep '^testdata/' | grep -v -i -E '\.(xlsx|xlsm|ods|xls|png|jpg)$' || true
  for t in "$tmp"/*.txt; do [ ! -f "$t" ] || printf '%s\n' "$t"; done
} | while IFS= read -r f; do
  [ -f "$f" ] || continue
  # Bytes, not characters: a CSV may be in Windows-1252 (as spreadsheet programs write it).
  # shellcheck disable=SC2094
  LC_ALL=C awk -v name="${f#"$tmp"/}" '
    function report(v) { printf "%s:%d: %s\n", name, FNR, v }
    function clean(v) { gsub(/^[ \t"\047]+|[ \t"\047\r]+$/, "", v); return v }
    function invented(v) { return v == "" || v == "null" || v ~ /^DEMO-/ }
    /repo-check: allow/ { next }
    name ~ /\.(csv|tsv)$/ {
      if (FNR == 1) {
        sep = index($0, "\t") ? "\t" : index($0, ";") ? ";" : ","
        split("", col)
        n = split($0, h, sep)
        for (i = 1; i <= n; i++) if (tolower(h[i]) ~ /serial|serien/) col[i] = 1
      } else {
        split($0, c, sep)
        for (i in col) if (!invented(clean(c[i]))) report(clean(c[i]))
      }
    }
    {
      # "serial_number": "...", serialNumber: "...", seriennummer = ...
      rest = $0
      while (match(rest, /([Ss]erial|[Ss]erien)[A-Za-z_-]*["\047]?[ \t]*[:=][ \t]*["\047]?[^"\047,;} \t]*/)) {
        v = substr(rest, RSTART, RLENGTH); sub(/^[^:=]*[:=][ \t]*["\047]?/, "", v)
        if (!invented(v)) report(v)
        rest = substr(rest, RSTART + RLENGTH)
      }
      n = split($0, w, /[^A-Za-z0-9-]+/)
      for (i = 1; i <= n; i++)
        if (w[i] !~ /^DEMO-/ && w[i] ~ /(^|-)[A-Z][A-Z]?[A-Z]?[A-Z]?-?[0-9][0-9][0-9][0-9]+($|-)/) report(w[i])
    }' "$f"
done)"
[ -z "$serials" ] || fail "real-looking serial number in testdata/ (invented ones start with DEMO-):
$serials"

# 5. Commit identity (only where a local identity is set, so not on CI)
me="$(git config --local user.email || true)"
if [ -n "$me" ] && git rev-parse -q --verify HEAD >/dev/null; then
  other="$(git log -20 --format='%h %ae %ce' | awk -v me="$me" '$2 != me || $3 != me { print $1 }')"
  [ -z "$other" ] || fail "commits with another identity than the local git config: $(echo $other)"
fi

# 6. Workflows
for w in .github/workflows/*.yml .github/workflows/*.yaml; do
  [ -f "$w" ] || continue
  grep -q '^permissions: {}[[:space:]]*$' "$w" || fail "$w: no top-level 'permissions: {}' (grant rights per job)"
  ! grep -q 'pull_request_target' "$w" || fail "$w: pull_request_target is not allowed"
  loose="$(grep -E '^[[:space:]]*-?[[:space:]]*uses:' "$w" \
    | grep -v -E 'uses:[[:space:]]*(\./|docker://[^ ]*@sha256:[0-9a-f]{64})' \
    | grep -v -E 'uses:[[:space:]]*[A-Za-z0-9_.-]+/[A-Za-z0-9_./-]+@[0-9a-f]{40}([[:space:]]|$)' || true)"
  [ -z "$loose" ] || fail "$w: action not pinned by commit SHA:
$loose"
done

# 7. Released migrations unchanged
tag="$(git tag --list 'v*' --sort=-v:refname | head -n 1)"
if [ -n "$tag" ]; then
  changed="$(git diff --name-status "$tag" -- backend/migrations | grep -v '^A' || true)"
  [ -z "$changed" ] || fail "migrations released in $tag were changed (add a new migration instead):
$changed"
fi

# 8. Explicit subnets. An overlay (compose.e2e.yaml) only changes services of compose.yaml.
for f in deploy/compose*.yaml; do
  [ -f "$f" ] && [ "$f" != deploy/compose.e2e.yaml ] || continue
  counts="$(awk '
    /^[^ #]/ { top = $1 }
    top == "networks:" && /^  [A-Za-z0-9_-]+:/ { nets++ }
    top == "networks:" && /^ +- subnet: / { subnets++ }
    END { print nets + 0, subnets + 0 }' "$f")"
  [ "${counts%% *}" -gt 0 ] || fail "$f: name the default network under networks: and give it a subnet"
  [ "${counts%% *}" = "${counts##* }" ] || fail "$f: every network needs an explicit subnet (networks, subnets: $counts)"
done
scan "docker network create without --subnet" 'docker network create' '--subnet'

# 9. Links of the README and the wiki pages
scripts/wiki.sh check || fail "dead links in README.md or docs/wiki/ (above)"

# 10. Versions agree
if [ -f backend/Cargo.toml ] && [ -f frontend/package.json ]; then
  cargo_v="$(sed -n '/^\[workspace\.package\]/,/^\[/{s/^version[[:space:]]*=[[:space:]]*"\(.*\)".*/\1/p;}' backend/Cargo.toml | head -n 1)"
  npm_v="$(sed -n 's/^[[:space:]]*"version":[[:space:]]*"\(.*\)".*/\1/p' frontend/package.json | head -n 1)"
  log_v="$(sed -n 's/^## \[\([^]]*\)\].*/\1/p' CHANGELOG.md | head -n 1)"
  if [ -z "$cargo_v" ] || [ -z "$npm_v" ] || [ -z "$log_v" ]; then
    fail "could not read all versions (Cargo.toml: '$cargo_v', package.json: '$npm_v', CHANGELOG.md: '$log_v')"
  elif [ "$cargo_v" != "$npm_v" ]; then
    fail "version mismatch: Cargo.toml $cargo_v, package.json $npm_v"
  else
    case "$cargo_v" in
      *-dev) [ "$log_v" = "Unreleased" ] || fail "version $cargo_v is a development version: the top CHANGELOG.md section must be [Unreleased], found [$log_v]" ;;
      *)     [ "$log_v" = "$cargo_v" ] || fail "version $cargo_v: the top CHANGELOG.md section must be [$cargo_v], found [$log_v]" ;;
    esac
  fi
fi

# 11. Names of the API operations
if [ -f backend/openapi.json ]; then
  twice="$(grep -o '"operationId": "[^"]*"' backend/openapi.json | sort | uniq -d || true)"
  [ -z "$twice" ] || fail "operations with the same name (set operation_id in #[utoipa::path]): $twice"
fi

# 12. Images by digest
unpinned="$( {
  grep -H -n -E '^(FROM|ARG [A-Z_]*BASE=)' deploy/docker/*Dockerfile | grep -v -E '^[^:]*:[0-9]+:FROM \$\{[A-Z_]+\}' || true
  grep -H -n -E '^[[:space:]]*image:' deploy/compose*.yaml \
    | grep -v -E 'image:[[:space:]]*(\*backup-image|&backup-image \$\{KALIBRI_BACKUP_IMAGE|\$\{KALIBRI_IMAGE|kalibri-dev-)' || true
  # The tool images of ./dev from a registry (the images of this app are built here or released by version).
  grep -H -n -E '^[A-Z_]+_IMAGE=[^ ]*/' dev | grep -v -E ':RELEASE_IMAGE=' || true
} | grep -v -E '@sha256:[0-9a-f]{64}' || true)"
[ -z "$unpinned" ] || fail "image not pinned by digest:
$unpinned"

# 13. New tabs without the referrer
blank="$(grep -rn --include='*.svelte' 'target="_blank"' frontend/src | grep -v 'rel="noopener noreferrer"' || true)"
[ -z "$blank" ] || fail "a link opens a new tab without rel=\"noopener noreferrer\":
$blank"

if [ "$failed" -ne 0 ]; then
  echo "repo-check: FAILED" >&2
  exit 1
fi
echo "repo-check: ok"
