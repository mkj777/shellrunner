#!/usr/bin/env bash
# Runs in fixer-test.yml, on a runner without any secret, as it builds and runs code of the pull request and of the fixer.
#   fixer-test.sh prepare  commits the patch from the file PATCH_FILE (base64) to the checkout and prints the outputs `code` and `rust`
#   fixer-test.sh run      runs the tests that belong to the change and prints the outputs `passed`, `ran` and `log`
# Env of `run`: CODE RUST, BASE (the commit of the base branch, so that a decision the pull request adds may still change).
set -uo pipefail
. "$(dirname "$0")/lib.sh"
tmp=$(mktemp -d)

prepare() {
  base64 -d < "$PATCH_FILE" > "$tmp/fix.patch" || { echo "::error::The patch is not readable." >&2; exit 1; }
  if unsafe < "$tmp/fix.patch"; then echo "::error::The patch may contain a token." >&2; exit 1; fi
  git apply --cached --binary "$tmp/fix.patch" >&2 \
    && git -c user.name=fixer -c user.email=noreply@anthropic.com -c core.hooksPath=/dev/null commit -q -m patch >&2 \
    && git reset -q --hard >&2 || { echo "::error::The patch does not apply." >&2; exit 1; }
  local name code=false rust=false
  while IFS= read -r -d '' name; do
    case "$name" in
      *.md | docs/*) ;;
      src-tauri/*) code=true rust=true ;;
      *) code=true ;;
    esac
  done < <(git diff --name-only -z --no-renames HEAD~1 HEAD)
  printf 'code=%s\nrust=%s\n' "$code" "$rust"
}

passed=true
# part TITLE PATTERN COMMAND...: runs it, notes the result and the last line of its output that matches PATTERN.
part() {
  local title=$1 pattern=$2 state=passed line
  shift 2
  if ! "$@" > "$tmp/raw" 2>&1; then state=FAILED passed=false; fi
  cat "$tmp/raw" >&2
  sed -e 's/\x1b\[[0-9;]*[A-Za-z]//g' -e 's/\r$//' "$tmp/raw" | cut -c1-300 > "$tmp/out"
  line=$(grep -E "$pattern" "$tmp/out" | tail -n 1 | sed -E 's/^ +//')
  echo "\`$title\`: $state${line:+ ($line)}" >> "$tmp/ran"
  [ "$state" = FAILED ] || return 0
  sed -n '/^ *Summary /,$p' "$tmp/out" | grep -E '^ +(TRY [0-9]+ )?(FAIL|TMT|TIMEOUT|ABORT|SIG[A-Z]+) \[' \
    | sed -E 's/^ +(TRY [0-9]+ )?([A-Z]+) \[[^]]*\] +(\([^)]*\) +)?/\2 /' | sort -u | head -n 10 >> "$tmp/ran"
  {
    echo "== $title"
    grep -n -m 1 -E '^error|: FAILED$|^ +(TRY [0-9]+ )?FAIL ' "$tmp/out" | cut -d: -f1 | { read -r n && tail -n "+$n" "$tmp/out" | head -n 80; }
    echo "== the end of its output"
    tail -n 80 "$tmp/out"
  } | head -c 20000 >> "$tmp/log"
}
in_tauri() { cd src-tauri && "$@"; }

run() {
  : > "$tmp/ran"
  : > "$tmp/log"
  if [ "${CODE:-}" = true ]; then
    part "scripts/check.sh" '^check\.sh:' bash scripts/check.sh "$BASE"
    if [ "${RUST:-}" = true ]; then
      part "cargo nextest run" '^ +Summary ' in_tauri cargo nextest run --no-fail-fast --retries 2 --color never
    fi
  else
    part "scripts/check.sh --decisions" '^check\.sh:' bash scripts/check.sh --decisions "$BASE"
  fi
  local end="END_$RANDOM$RANDOM$RANDOM"
  echo "passed=$passed"
  printf 'ran<<%s\n%s\n%s\n' "$end" "$(cat "$tmp/ran")" "$end"
  printf 'log<<%s\n%s\n%s\n' "$end" "$(cat "$tmp/log")" "$end"
}

case "${1:-}" in
  prepare | run) "$1" ;;
  *) echo "usage: fixer-test.sh prepare|run" >&2; exit 2 ;;
esac
