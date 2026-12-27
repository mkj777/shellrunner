# 2026-12-27 The color of the pull request says whether checks and review are through

The sign of an open pull request has no second icon for its checks; its color says it: red once one failed, yellow while checks or the review run, green when it is ready to merge, gray for a draft with nothing running or failed. A pull request without checks is green once it is ready. Pointing at the row says it in words. Merged and closed ones are gray and keep their own icons. A workspace with a pull request of its own has the same sign. shellrunner only shows it: it starts no check and merges nothing.

Why: after "ready for review" checks, review, fixer and checks again take a while, and when one can merge was only to be seen on GitHub. The user wants one sign, not two.

Replaces that the sidebar says nothing about checks or review, that a ready pull request is always green, and the yellow of merged and closed ones.
