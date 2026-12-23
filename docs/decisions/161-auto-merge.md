# 2026-12-23 The user decides once: the label `auto-merge`

- A pull request with the label `auto-merge` that is ready for review is merged by the shared flow of mkj777/claude-review after review and fixer, when every check of its last commit is green. Only the user sets the label. Ready alone merges nothing.
- It is not merged if a finding stays open, the fixer changed more than the findings asked for, the review did not run through, a check is red, there is a conflict, or someone pushed in between. The label then goes and a comment says why. Setting it again is a new decision for the pull request as it is.
- It is a label and not GitHub's own auto-merge: that one waits only for required checks, which are green on a finished draft, so it would merge before the review starts.

Why: the user looks at the finished draft and seldom at the code after the review, but had to come back only to merge.

Extends "the user merges" in the entries of 2026-12-21: the user still decides every merge, now also ahead of the review.
