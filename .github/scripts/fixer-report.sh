#!/usr/bin/env bash
# Prints what the fixer reported, cleaned like every text of the model. Reads RESULT and OUTCOME.
set -uo pipefail
. "$(dirname "$0")/lib.sh"

if [ "${OUTCOME:-}" != success ] || [ -z "${RESULT:-}" ]; then
  echo "The fixer did not finish; treat every finding as open."
  exit 0
fi
if ! jq -e '(.changed | type == "array") and (.open | type == "array")' <<< "$RESULT" > /dev/null 2>&1; then
  echo "The fixer's result is not valid; treat every finding as open."
  exit 0
fi
if unsafe <<< "$RESULT"; then
  echo "The fixer's result is not shown, as it may contain a token; treat every finding as open."
  exit 0
fi
changed=$(jq -r '.changed[] | "- " + .' <<< "$RESULT" | clean)
open=$(jq -r '.open[] | "- " + .' <<< "$RESULT" | clean)
[ -z "$changed" ] || printf 'Changed:\n%s\n\n' "$changed"
printf 'Still open:\n%s\n' "${open:-- nothing}"
