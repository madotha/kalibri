#!/usr/bin/env bash
# Which browser tests run in which check, from the table frontend/tests/areas.txt. Used by ./dev; plain bash and git,
# no containers. A line of output is <test file>:<project>. Ported from Gefuel, without its GitHub jobs.
#
#   check                every test file is in the table and every name in it exists; the Playwright image of ./dev
#                        has the version of @playwright/test
#   short [<git ref>]    the short check: the core, and what the changes since the ref (default origin/main,
#                        uncommitted ones included) touch, on phone. Says why on stderr
#   full                 everything
#   left-out <list>      what is not in this list (the output of `short`), and where it runs
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

TABLE=frontend/tests/areas.txt
PROJECTS="phone desktop" # the projects of playwright.config.ts
SHORT=phone

names() { awk '$1 == "test" {print $2}' "$TABLE"; }
core() { awk '$1 == "test" && $3 == "core" {print $2}' "$TABLE"; }

cmd_check() {
  local bad=0 files listed n line pattern image locked
  files="$(cd frontend/tests && ls ./*.spec.ts | sed -e 's|^\./||' -e 's|\.spec\.ts$||' | sort)"
  listed="$(names | sort)"
  while read -r n; do
    [[ -z "$n" ]] || { echo "browser-tests: $n.spec.ts is not in $TABLE: say when the short check runs it" >&2; bad=1; }
  done <<<"$(comm -23 <(echo "$files") <(echo "$listed" | uniq))"
  while read -r n; do
    [[ -z "$n" ]] || { echo "browser-tests: $TABLE names $n, but there is no $n.spec.ts (or it is there twice)" >&2; bad=1; }
  done <<<"$(comm -13 <(echo "$files") <(echo "$listed"))"
  # Lines that nothing would read, and names that do not exist.
  awk '
    /^[[:space:]]*(#|$)/ { next }
    $1 == "test" { if (NF != 3 || ($3 != "core" && $3 != "-")) { print "a test line is: test <file> <core | ->: " $0; bad = 1 } known[$2] = 1; next }
    $1 == "when" {
      colon = 0
      for (i = 2; i <= NF; i++) if ($i == ":") colon = i
      if (colon < 3 || colon == NF) { print "a when line needs <files> : <tests>: " $0; bad = 1; next }
      for (i = colon + 1; i <= NF; i++) if ($i != "none") used[$i] = 1
      next
    }
    $1 == "else" { others++; for (i = 2; i <= NF; i++) used[$i] = 1; next }
    { print "a line starts with test, when, else or #: " $0; bad = 1 }
    END {
      for (n in used) if (!(n in known)) { print "a line names " n ", which is no test"; bad = 1 }
      if (others != 1) { print "there must be one line with else"; bad = 1 }
      exit bad
    }' "$TABLE" | sed 's/^/browser-tests: /' >&2 || bad=1
  # A path that is gone would let its tests go unselected without a word.
  set -f
  while read -r line; do
    for pattern in $line; do
      [[ -n "$(git ls-files --cached --others --exclude-standard -- "$pattern" | sed -n 1p)" ]] \
        || { echo "browser-tests: no file matches $pattern ($TABLE)" >&2; bad=1; }
    done
  done <<<"$(sed -n 's/^when \(.*\) : .*/\1/p' "$TABLE")"
  set +f
  image="$(sed -n 's/^PLAYWRIGHT_IMAGE=.*:v\([0-9.]*\)-.*/\1/p' dev)"
  locked="$(sed -n 's/.*"@playwright\/test": "\(.*\)".*/\1/p' frontend/package.json)"
  [[ -n "$image" && "$image" == "$locked" ]] || {
    echo "browser-tests: PLAYWRIGHT_IMAGE in ./dev (${image:-?}) and @playwright/test in package.json (${locked:-?}) differ" >&2
    bad=1
  }
  ((bad == 0)) || exit 1
  echo "browser-tests: ok ($(echo "$files" | grep -c .) files)"
}

# The tests that a changed file selects: names, none, or else (no line knows the file).
tests_for() { # <path>
  local line pattern
  if [[ "$1" == frontend/tests/*.spec.ts ]]; then
    if [[ -f "$1" ]]; then basename "$1" .spec.ts; else echo none; fi
    return
  fi
  while read -r line; do
    for pattern in ${line%% : *}; do
      # shellcheck disable=SC2254 # it is a pattern
      case "$1" in $pattern) echo "${line#* : }"; return ;; esac
    done
  done <<<"$WHEN"
  echo else
}

# Whether a file skips itself on a project as a whole, so it would only cost a fresh database.
# Read from the one line that does that; written any other way, the file runs (and skips) there.
no_tests_on() { # <name> <project>
  local mobile="isMobile"
  [[ "$2" == phone ]] || mobile="!isMobile"
  grep -q "^test\.skip(({ isMobile }) => $mobile," "frontend/tests/$1.spec.ts"
}

cmd_short() {
  local ref="${1:-origin/main}" files="" file tests n picked=" " unknown=""
  WHEN="$(sed -n 's/^when //p' "$TABLE")"
  set -f # the patterns are not for the files here
  if ! git rev-parse -q --verify "$ref^{commit}" >/dev/null; then
    unknown="there is no $ref to compare with"
  else
    # Both names of a moved file; tracked files as they are now, and new ones.
    files="$({ git diff --name-only --no-renames "$ref"; git ls-files --others --exclude-standard; } | sort -u)"
  fi
  while read -r file; do
    [[ -n "$file" ]] || continue
    tests="$(tests_for "$file")"
    case "$tests" in
      none) ;;
      else) unknown="${unknown:-$file is not in the table}" ;;
      *) for n in $tests; do
          [[ "$picked" == *" $n "* ]] || { picked+="$n "; echo "  $n: $file" >&2; }
        done ;;
    esac
  done <<<"$files"
  if [[ -n "$unknown" ]]; then
    tests="$(sed -n 's/^else //p' "$TABLE")"
    echo "  $tests: $unknown" >&2
    picked+="$tests "
  fi
  { for n in $picked; do echo "$n"; done; core; } | awk 'NF && !seen[$0]++' | while read -r n; do
    if no_tests_on "$n" "$SHORT"; then
      echo "  not on $SHORT, no tests there: $n" >&2
    else
      echo "$n:$SHORT"
    fi
  done
}

cmd_full() {
  local n p
  while read -r n; do
    for p in $PROJECTS; do no_tests_on "$n" "$p" || echo "$n:$p"; done
  done <<<"$(names)"
}

cmd_left_out() { # <list>
  local some
  some="$(comm -23 <(names | sort) <(sed 's/:.*$//' <<<"$1" | sort -u) | tr '\n' ' ')"
  [[ -z "$some" ]] || echo "  not at all: $some"
  echo "  on desktop: every file with tests there. ./dev ci --full runs them."
}

cmd="${1:-}"
[[ $# -eq 0 ]] || shift
case "$cmd" in
  check) cmd_check ;;
  short) cmd_short "$@" ;;
  full) cmd_full ;;
  left-out) cmd_left_out "$1" ;;
  *) sed -n '2,/^set /{/^set /d;s/^# \{0,1\}//p;}' "${BASH_SOURCE[0]}" >&2; exit 2 ;;
esac
