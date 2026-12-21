#!/usr/bin/env bash
# Runs in the job `fix` after the model: prints the fixer's changes as a base64 patch, or nothing.
# The model may have written .git/config, .gitattributes and more, so git runs in a fresh repository.
set -euo pipefail

if [ "${OUTCOME:-}" != success ]; then
  echo "::warning::The fixer did not finish; no patch is handed over." >&2
  exit 0
fi

[ -d .git ] && [ -n "${HEAD_SHA:-}" ] || { echo "::error::No .git directory or no reviewed commit." >&2; exit 1; }
objects="$PWD/.git/objects"

# Nothing of the model's .git is used but its objects: a fresh repository gets the reviewed commit and reads the objects as an alternate.
for v in $(compgen -e); do case $v in GIT_*) unset "$v" ;; esac; done
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_ATTR_NOSYSTEM=1
work=$PWD
fresh=$(mktemp -d)
git init -q "$fresh/repo"
export GIT_DIR="$fresh/repo/.git" GIT_WORK_TREE="$work"
echo "$objects" > "$GIT_DIR/objects/info/alternates"
g() { git -c core.hooksPath=/dev/null -c core.fsmonitor=false -c core.attributesFile=/dev/null "$@"; }
g update-ref --no-deref HEAD "$HEAD_SHA"
g read-tree HEAD

g add -A -- . ':(exclude,icase).github' ':(exclude,icase).claude' ':(exclude,icase,glob)**/claude.md'
patch=$(g diff --cached --binary --no-ext-diff --no-textconv --no-renames HEAD | base64 -w0)
if [ "${#patch}" -gt 700000 ]; then
  echo "::warning::The fixer's patch is too large to hand over." >&2
  patch=""
fi
printf '%s' "$patch"
