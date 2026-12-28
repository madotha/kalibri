#!/usr/bin/env bash
# Money and counts are whole numbers: the calc crate names no floating-point type and writes no
# number with decimals, not even to convert. Clippy's float_arithmetic sees only arithmetic.
# Comments and strings are left out. (The browser's copy: frontend/eslint.config.js.)
# Usage: scripts/float-check.sh   (part of ./dev check)
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

dir=backend/crates/calc
files="$(find "$dir" -name '*.rs' | sort)"
[ -n "$files" ] || { echo "float-check: no sources in $dir" >&2; exit 1; }

# shellcheck disable=SC2086 # the paths of the crate have no spaces
awk '
  FNR == 1 { comment = 0 }
  {
    line = $0
    if (comment) {
      if (!sub(/^.*\*\//, "", line)) next
      comment = 0
    }
    gsub(/"([^"\\]|\\.)*"/, "\"\"", line)
    sub(/\/\/.*/, "", line)
    gsub(/\/\*([^*]|\*+[^*\/])*\*+\//, " ", line)
    if (sub(/\/\*.*/, "", line)) comment = 1
    # f32, f64 and friends, also as a suffix (1f64, 1_f64) or in a name (as_f64); 1.5, 1. and 1e-3.
    if (line ~ /(^|[^A-Za-z])f(16|32|64|128)([^0-9A-Za-z]|$)/ ||
        line ~ /(^|[^A-Za-z0-9_.])[0-9][0-9_]*(\.([0-9]|[^.A-Za-z_0-9]|$)|[eE][+-]?[0-9])/) {
      print FILENAME ":" FNR ": " $0
      found = 1
    }
  }
  END { exit found }
' $files >&2 || { echo "float-check: floating point in $dir (money and counts are whole numbers)" >&2; exit 1; }
