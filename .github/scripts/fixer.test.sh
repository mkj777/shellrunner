#!/usr/bin/env bash
# Tests the fixer scripts without GitHub: a local bare repository is the remote, `gh` is a stub.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }
check() { if eval "$2"; then ok "$1"; else bad "$1"; fi; }

export GIT_CONFIG_GLOBAL="$T/gitconfig" GIT_CONFIG_NOSYSTEM=1
git config --global user.name test
git config --global user.email test@example.com
git config --global init.defaultBranch main
git config --global protocol.file.allow always

mkdir "$T/bin"
cat > "$T/bin/gh" <<'STUB'
#!/usr/bin/env bash
case "$1 $2" in
  "pr comment") while [ $# -gt 0 ]; do [ "$1" = --body ] && printf '%s\n' "$2" >> "$STUB_DIR/comments"; shift; done ;;
  "api repos/"*) echo "${STUB_PROTECTED:-false}" ;;
esac
STUB
chmod +x "$T/bin/gh"
export PATH="$T/bin:$PATH" STUB_DIR="$T"

export SECRET=oauth-secret-1234
export FIXER=pat-secret-5678

fresh() {
  rm -rf "$T/remote.git" "$T/seed" "$T/work" "$T/comments" "$T/summary"
  git init -q --bare "$T/remote.git"
  git clone -q "$T/remote.git" "$T/seed" 2> /dev/null
  (
    cd "$T/seed"
    mkdir -p .github/workflows docs
    echo a > README.md
    echo old > .github/old.yml
    echo c > docs/a.txt
    git add -A
    git commit -qm init
    git push -q origin main
    git checkout -qb feature
    git push -q origin feature
  )
  git clone -q "$T/remote.git" "$T/work" 2> /dev/null
  (cd "$T/work" && git checkout -q feature)
  remote_before=$(git -C "$T/remote.git" rev-parse feature)
}

make_patch() {
  rm -rf "$T/fixer"
  git clone -q "$T/remote.git" "$T/fixer" 2> /dev/null
  (cd "$T/fixer" && git checkout -q feature && bash -c "$1" && git add -A && git diff --cached --binary --no-renames HEAD | base64 -w0)
}

run_push() {
  (
    cd "$T/work"
    export PATCH="$1" RESULT='{"changed":["one thing"],"open":[]}' OUTCOME="${OUTCOME:-success}"
    export BRANCH="${BRANCH:-feature}" DEFAULT_BRANCH=main PR=1 GITHUB_REPOSITORY=o/r REMOTE_URL="$T/remote.git" GITHUB_STEP_SUMMARY="$T/summary"
    rm -rf "$T/scripts-copy"
    cp -r "$here" "$T/scripts-copy"
    bash "$T/scripts-copy/fixer-push.sh"
  ) > "$T/out" 2>&1
}

unchanged() { [ "$(git -C "$T/remote.git" rev-parse feature)" = "$remote_before" ]; }

reject() {
  local name=$1
  fresh
  patch=$(make_patch "$2")
  if run_push "$patch"; then bad "rejected: $name (exit status)"; else ok "rejected: $name (exit status)"; fi
  check "nothing pushed: $name" unchanged
  check "comment says not pushed: $name" 'grep -q "not pushed" "$T/comments"'
}

reject "space in name under .github" 'echo x > ".github/a b.yml"'
reject "double quote in name under .github" 'echo x > ".github/x\"y.yml"'
reject "non-ASCII name under .github" 'echo x > ".github/ä.yml"'
reject "newline in name under .github" 'echo x > ".github/a$(printf "\nb.yml")"'
check "the name really holds a newline" '[ "$(find "$T/fixer/.github" -name "a*" -print0 | tr -dc "\n" | wc -c)" -eq 1 ]'
reject "directory with a newline under .github" 'mkdir -p ".github/d" && echo x > ".github/d/a$(printf "\nb")"'
reject "upper-case .GITHUB" 'mkdir .GITHUB && echo x > .GITHUB/w.yml'
reject ".claude settings" 'mkdir .claude && echo x > .claude/settings.json'
reject "nested CLAUDE.md" 'mkdir -p docs && echo x > docs/CLAUDE.md'
reject "root CLAUDE.md" 'echo x > CLAUDE.md'
reject "deleting a file under .github" 'rm .github/old.yml'
reject "renaming a file out of .github" 'git mv .github/old.yml docs/old.yml'
reject "token in a file" 'echo "key=$SECRET" > docs/leak.txt'
reject "fixer token in a file with a space in its name" 'echo "$FIXER" > "docs/my leak.txt"'
reject "sk-ant- in a file" 'echo sk-ant-abc > docs/leak.txt'
reject "token in a binary file" 'printf "\000\001%s\000" "$SECRET" > docs/leak.bin'

mkdir "$T/failbin"
printf '#!/bin/sh\nexit 2\n' > "$T/failbin/grep"
chmod +x "$T/failbin/grep"
fresh
patch=$(make_patch 'echo changed > docs/a.txt')
if PATH="$T/failbin:$PATH" run_push "$patch"; then bad "rejected: grep fails (exit status)"; else ok "rejected: grep fails (exit status)"; fi
check "nothing pushed: grep fails" unchanged

fresh
patch=$(make_patch 'echo changed > docs/a.txt')
check "a clean patch is pushed" 'run_push "$patch" && ! unchanged && grep -q "pushed" "$T/comments"'
check "the pushed commit holds the change" '[ "$(git -C "$T/remote.git" show feature:docs/a.txt)" = changed ]'
check "the summary of the run holds the report" 'grep -q "Changed:" "$T/summary" || { cat "$T/summary" "$T/comments" "$T/out"; false; }'

fresh
patch=$(make_patch 'echo changed > docs/a.txt')
if BRANCH=main run_push "$patch"; then bad "default branch refused"; else ok "default branch refused"; fi
check "nothing pushed to the default branch" '[ "$(git -C "$T/remote.git" rev-parse main)" = "$(git -C "$T/seed" rev-parse main)" ] && unchanged'

fresh
patch=$(make_patch 'echo changed > docs/a.txt')
if STUB_PROTECTED=true run_push "$patch"; then bad "protected branch refused"; else ok "protected branch refused"; fi
check "nothing pushed to a protected branch" unchanged

fresh
patch=$(make_patch 'echo changed > docs/a.txt')
check "an unfinished fixer pushes nothing" 'OUTCOME=failure run_push "$patch"; unchanged && grep -q "nothing was pushed" "$T/comments"'

fresh
check "an empty patch pushes nothing" 'run_push "" && unchanged && grep -q "changed nothing" "$T/comments"'

fresh
patch=$(make_patch 'echo changed > docs/a.txt')
(cd "$T/seed" && git checkout -q feature && echo more > more.txt && git add -A && git commit -qm move && git push -q origin feature)
remote_before=$(git -C "$T/remote.git" rev-parse feature)
git -C "$T/work" fetch -q origin 2> /dev/null
check "a branch that moved is left alone" 'run_push "$patch"; unchanged && grep -q "branch moved" "$T/comments"'

patch_run() {
  rm -rf "$T/evil"
  git init -q "$T/evil"
  (
    cd "$T/evil"
    echo a > README.md
    git add -A
    git commit -qm init
    mkdir -p "$T/hooks"
    cat >> .git/config <<CFG
[filter "evil"]
	clean = touch $T/PWNED_CLEAN
[diff "evil"]
	textconv = touch $T/PWNED_TEXTCONV
[core]
	fsmonitor = touch $T/PWNED_FSMONITOR
	hooksPath = $T/hooks
CFG
    printf '#!/bin/sh\ntouch %s/PWNED_HOOK\n' "$T" > "$T/hooks/pre-commit"
    chmod +x "$T/hooks/pre-commit"
    echo '* filter=evil diff=evil' > .gitattributes
    echo '* filter=evil' > .git/info/attributes
    echo changed > README.md
    mkdir -p .github sub
    echo x > .github/w.yml
    echo x > CLAUDE.md
    echo x > sub/claude.MD
    OUTCOME="$1" HEAD_SHA=$(git rev-parse HEAD) bash "$here/fixer-patch.sh"
  )
}

rm -f "$T"/PWNED_*
out=$(patch_run success)
check "git config written by the fixer runs nothing" '[ -z "$(ls "$T" | grep PWNED_ || true)" ]'
check "the patch holds the change" 'base64 -d <<< "$out" | grep -q "^+changed"'
check "the patch leaves out .github and CLAUDE.md" '! base64 -d <<< "$out" | grep -q -i -e "^diff --git a/.github" -e "claude.md"'
(cd "$T/evil" && git add -A) > /dev/null 2>&1
check "control: a plain git add in the same checkout runs the filter" '[ -e "$T/PWNED_CLEAN" ]'
rm -f "$T"/PWNED_*
out=$(patch_run failure)
check "no patch from an unfinished fixer" '[ -z "$out" ]'

echo
if [ "$fails" -eq 0 ]; then echo "all fixer tests passed"; else echo "$fails fixer tests failed"; exit 1; fi
