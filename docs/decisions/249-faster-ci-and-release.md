# 2026-12-27 Fixer runs fast checks before the push, CI shards Windows Rust tests, and releases archive iOS in parallel

- Before the fixer pushes, its changes are still built and tested on Windows without secrets, using `scripts/check.sh` (typecheck, `cargo fmt`, `cargo clippy --all-targets`, unit tests `--lib --bins`, script tests, workflow linters and decisions). The full Rust integration suite (`cargo nextest run`) is not repeated before the push, because `ci.yml` runs it right after the push.
- `ci.yml` builds the Windows Rust tests once (`cargo nextest archive`) and runs them across 3 parallel Windows shards; Windows jobs exclude build/temp folders from Defender and link with `rust-lld`.
- `release.yml` runs `testflight-plan` and `testflight-archive` alongside the desktop builds while keeping the `testflight` upload gated behind `publish` so the phone still never receives a version before the desktop.

Why: running the full 630-test Windows suite three times per pull request (CI, fixer pre-push test, CI after fixer push) made reviews take 33–35 minutes, and serial Fat-LTO plus post-publish iOS archiving pushed releases over 22 minutes.

Replaces in `docs/decisions/129-review-again-and-tested-fixes.md` only the scope of the fixer's pre-push run (fast Windows checks via `scripts/check.sh` instead of repeating the full integration suite).
