# 2026-12-23 Setting a label does not start the CI

The user marks a finished draft as ready for review and sets `auto-merge`. After that the CI and the review run once each: "ready for review" starts both, the label only asks for the merge. The CI runs again only for a new commit, such as the one of the fixer.

Why: every label started the whole CI again for the same commit and cancelled the run before it. With `auto-merge` that stopped the very merge it asked for, because the merge waits for these checks (#202).

Changes in the entry of 2026-12-19 in the archive about the two tiers of tests: the label `full-ci` does not start the full run at once any more, it counts from the next push or "ready for review" on. By hand it starts at any time.
