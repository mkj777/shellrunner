#!/usr/bin/env bash
# Checks everything that can run without opening a window: scripts/check.sh [--decisions | --no-rust | --fast] [base]
#   base         commit whose decisions (docs/decisions.md, docs/decisions/) must be kept (default: origin/main)
#   --decisions  only that check; needs nothing but git and node
#   --no-rust    everything but format, clippy and the unit tests of the host, for a change that leaves it alone
#   --fast       everything but the unit tests of the host, which the CI runs in jobs of their own
# The parts run side by side; the exit status is 1 when one of them fails and 2 when a tool is missing.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 2

ACTIONLINT=1.7.12
SHELLCHECK=0.11.0

die() { echo "check.sh: $1" >&2; exit 2; }
need() { command -v "$1" > /dev/null 2>&1 || die "$1 is missing: $2"; }

only_decisions=false rust=true tests=true
case "${1:-}" in
  --decisions) only_decisions=true; shift ;;
  --no-rust) rust=false tests=false; shift ;;
  --fast) tests=false; shift ;;
esac
case "${1:-}" in -*) die "unknown option $1" ;; esac
[ $# -le 1 ] || die "usage: scripts/check.sh [--decisions | --no-rust | --fast] [base]"
base=${1:-origin/main}

need git "https://git-scm.com"
need node "install Node.js 24"
git rev-parse -q --verify "$base^{commit}" > /dev/null || die "the base commit $base is unknown here: git fetch origin, or name another one"
fork=$(git merge-base "$base" HEAD) || die "$base and HEAD have no common commit"

if $only_decisions; then exec node scripts/decisions.mjs "$fork"; fi

need pnpm "install pnpm 11"
if $rust; then
  need cargo "install Rust from https://rustup.rs"
  cargo fmt --version > /dev/null 2>&1 || die "rustfmt is missing: rustup component add rustfmt"
  cargo clippy --version > /dev/null 2>&1 || die "clippy is missing: rustup component add clippy"
fi
[ -x node_modules/.bin/tsc ] || die "the packages are missing: pnpm install"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)
    lint=linux_amd64.tar.gz lint_sum=8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8
    shell=linux.x86_64.tar.gz shell_sum=b7af85e41cc99489dcc21d66c6d5f3685138f06d34651e6d34b42ec6d54fe6f6 ;;
  Linux-aarch64)
    lint=linux_arm64.tar.gz lint_sum=325e971b6ba9bfa504672e29be93c24981eeb1c07576d730e9f7c8805afff0c6
    shell=linux.aarch64.tar.gz shell_sum=68a8133197a50beb8803f8d42f9908d1af1c5540d4bb05fdfca8c1fa47decefc ;;
  Darwin-x86_64)
    lint=darwin_amd64.tar.gz lint_sum=5b44c3bc2255115c9b69e30efc0fecdf498fdb63c5d58e17084fd5f16324c644
    shell=darwin.x86_64.tar.gz shell_sum=c2c15e08df0e8fbc374c335b230a7ee958c313fa5714817a59aa59f1aa594f51 ;;
  Darwin-arm64)
    lint=darwin_arm64.tar.gz lint_sum=aba9ced2dee8d27fecca3dc7feb1a7f9a52caefa1eb46f3271ea66b6e0e6953f
    shell=darwin.aarch64.tar.gz shell_sum=339b930feb1ea764467013cc1f72d09cd6b869ebf1013296ba9055ab2ffbd26f ;;
  MINGW*-x86_64 | MSYS*-x86_64)
    lint=windows_amd64.zip lint_sum=6e7241b51e6817ea6a047693d8e6fed13b31819c9a0dd6c5a726e1592d22f6e9
    shell=zip shell_sum=8a4e35ab0b331c85d73567b12f2a444df187f483e5079ceffa6bda1faa2e740e ;;
  *) die "no pinned actionlint for $(uname -s) $(uname -m)" ;;
esac

tmp=$(mktemp -d) || die "no temporary directory"
trap 'rm -rf "$tmp"' EXIT
trap 'kill $(jobs -p) 2> /dev/null; exit 130' INT TERM

sha256() { if command -v sha256sum > /dev/null 2>&1; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }

# fetch <tool> <version> <url> <sha256>: puts the pinned binary into the cache, once per version, and sets `tool`.
cache=${XDG_CACHE_HOME:-$HOME/.cache}/shellrunner-check
fetch() {
  local dir="$cache/$1-$2" new="$tmp/$1" exe=$1
  case "$3" in *.zip) exe=$1.exe ;; esac
  tool="$dir/$exe"
  [ -x "$tool" ] && return
  need curl "it downloads $1 $2"
  mkdir -p "$new" "$dir" || die "cannot write to $cache"
  curl -fsSL --retry 3 -o "$new/archive" "$3" || die "could not download $1 $2 from $3"
  [ "$(sha256 "$new/archive")" = "$4" ] || die "the checksum of $3 is wrong"
  case "$3" in
    *.zip) "$(cygpath -u "$SYSTEMROOT")/System32/tar.exe" -xf "$new/archive" -C "$new" ;;
    *) need tar "it unpacks $1"; tar -xzf "$new/archive" -C "$new" ;;
  esac || die "could not unpack $1 $2"
  mv -f "$(find "$new" -type f -name "$exe" | head -n 1)" "$tool" || die "$1 $2 is not in its archive"
  chmod +x "$tool"
}
fetch actionlint "$ACTIONLINT" "https://github.com/rhysd/actionlint/releases/download/v$ACTIONLINT/actionlint_${ACTIONLINT}_$lint" "$lint_sum"
actionlint=$tool
fetch shellcheck "$SHELLCHECK" "https://github.com/koalaman/shellcheck/releases/download/v$SHELLCHECK/shellcheck-v$SHELLCHECK.$shell" "$shell_sum"
shellcheck=$tool

in_tauri() { cd src-tauri && "$@"; }

names=() pids=()
part() {
  local name=$1
  shift
  "$@" > "$tmp/${#names[@]}.log" 2>&1 &
  names+=("$name")
  pids+=($!)
}

part "decisions are kept" node scripts/decisions.mjs "$fork"
part "typecheck" pnpm typecheck
part "script tests" node --test scripts/*.test.mjs
part "actionlint" "$actionlint" -no-color -shellcheck="$shellcheck" .github/workflows/*.yml
if $rust; then
  part "cargo fmt" in_tauri cargo fmt --check
  part "cargo clippy" in_tauri cargo clippy --all-targets -- -D warnings
fi
if $tests; then part "cargo test" in_tauri cargo test --lib --bins; fi

failed=()
for i in "${!names[@]}"; do
  if wait "${pids[$i]}"; then result=ok; else result=FAILED; failed+=("${names[$i]}"); fi
  echo "== ${names[$i]}: $result"
  cat "$tmp/$i.log"
done

echo
if [ ${#failed[@]} -eq 0 ]; then echo "check.sh: all ${#names[@]} checks passed"; exit 0; fi
printf 'check.sh: failed: %s\n' "${failed[@]}"
exit 1
