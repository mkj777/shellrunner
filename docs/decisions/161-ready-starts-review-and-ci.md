# 2026-12-23 Only "ready for review" starts the review, and a label does not start the CI

- Nothing is reviewed before the user marks the draft as ready for review. That also holds for a pull request that an agent opened as ready by mistake: it gets its review with the label `auto-merge` or `review-again`.
- "Ready for review" starts the CI and the review once each, and the label `auto-merge` only asks for the merge. The CI runs again only for a new commit, such as the one of the fixer.

Why: the draft is what an agent hands to the user, who may still want changes. And every label started the whole CI again for the same commit and cancelled the run before it, which with `auto-merge` stopped the very merge it asked for (#202).

Changes in the entry of 2026-12-19 in the archive about the two tiers of tests: the label `full-ci` does not start the full run at once any more, it counts from the next push or "ready for review" on. By hand it starts at any time.

Replaces the entry of 2026-12-21 in the archive that the review also starts when a pull request is opened directly as ready (issue #96).
