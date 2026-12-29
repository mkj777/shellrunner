# 2026-12-29 The fixer runs no tests before its push, a fix keeps `auto-merge`, and an early failure wakes the agent at once

- Before the fixer pushes, `scripts/check.sh --fast` checks its changes: format, clippy, types, script tests, workflow linters and decisions. The unit tests of the host run only in the CI, which starts right after the push. Without the flag `scripts/check.sh` checks everything as before.
- `claude-review.yml` also listens to pushes. They start no review; a pull request whose `auto-merge` waits for a red check or a conflict is merged by itself once a push fixed only that.
- shellrunner wakes the agent while other checks still run if one failed within two minutes of its start. It still waits while a review or fixer may push. A commit is told of once, also if more of its checks fail later, and after two fixes in vain the user is asked, as before.

Why: the check of the fixer took 3 to 5 minutes and repeated what the CI does seconds later. In #261 an unused import failed after 80 seconds, twice, and each time the agent heard of it only when the e2e tests were done, 5 minutes later.

How long a check ran decides, and not its name: names differ in every repository, and `rust (macos-latest)` holds both the linter and the slow tests.

Replaces in `docs/decisions/249-faster-ci-and-release.md` that the unit tests run before the fixer's push, and extends `docs/decisions/251-red-checks-wake-the-agent.md`.
