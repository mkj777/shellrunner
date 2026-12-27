# 2026-12-27 A draft pull request runs no CI

- On a draft, all jobs of `ci.yml` and `ios.yml` are skipped. They run from "ready for review" on and on each later push. Pushes to `main` and runs by hand stay as they were.

Why: a draft is still being worked on, so the CI does not run for each of its pushes but once it is ready for review.

Changes in the entry of 2026-12-23 "Only "ready for review" starts the review, and a label does not start the CI" that the CI runs again for every new commit, now only for one on a pull request that is no draft, and that the label `full-ci` counts from the next push, now not from a push to a draft.

Changes in the entry of 2026-12-23 "The user decides once: the label `auto-merge`" the reason that the required checks are green on a finished draft: a draft has no real check results any more. The label stays.
