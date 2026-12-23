# 2026-12-23 Review and fixer come from mkj777/claude-review

- The workflow, its scripts, the models and the prompts are in a repository of their own, and every repository that wants a review calls them from there. This one keeps only when a review starts, how the fixer's changes are tested and what that needs.
- The calls name the branch `main`: a change there is live everywhere at once, and reverting it brings every repository back at once.
- What a review does stays as decided: one per pull request, one fixer, a further one only with the label `review-again`.

Why: every repository had its own copy, and they drifted apart. In shellrunner and everlast-notebook, twelve of 59 merged pull requests changed the review or its scripts, much of it twice, and a new model took eight pull requests. The user wants it available everywhere without setting it up each time, but running only where it is switched on, so it is not part of shellrunner.

The shared repository is public, as a public repository cannot call a workflow of a private one.

Replaces, in the entries of 2026-12-21 in the archive on `fixer.test.sh` and `scripts/check.sh` (issues #99 and #101), only where the scripts of the fixer lie and which job tests them.
