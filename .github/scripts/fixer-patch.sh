#!/usr/bin/env bash
# Runs in the job `fix` after the model: prints the fixer's changes as a base64 patch, or nothing.
# The model may have written .git/config and .gitattributes, so git gets a fresh config before any command that could run a filter.
set -euo pipefail

if [ "${OUTCOME:-}" != success ]; then
  echo "::warning::The fixer did not finish; no patch is handed over." >&2
  exit 0
fi

[ -d .git ] || { echo "::error::.git is not a directory." >&2; exit 1; }
printf '[core]\n\trepositoryformatversion = 0\n\tfilemode = true\n\tbare = false\n\tlogallrefupdates = true\n' > .git/config
rm -f .git/info/attributes
rm -rf .git/hooks

export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
g() { git -c core.hooksPath=/dev/null -c core.fsmonitor=false "$@"; }

g add -A -- . ':(exclude,icase).github' ':(exclude,icase).claude' ':(exclude,icase,glob)**/claude.md'
patch=$(g diff --cached --binary --no-ext-diff --no-textconv --no-renames HEAD | base64 -w0)
if [ "${#patch}" -gt 700000 ]; then
  echo "::warning::The fixer's patch is too large to hand over." >&2
  patch=""
fi
printf '%s' "$patch"
