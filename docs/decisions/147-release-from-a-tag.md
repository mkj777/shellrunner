# 2026-12-22 A release needs only a version tag, no pull request

A tag on a merge commit of `main` is enough for a release. The version comes from the tag, and publishing waits for the CI run that every merge to `main` starts anyway.

Why: the user wants to release often, also several times a day, and not wait for a pull request that only changes the version number and tests almost the same again. `main` still takes changes only through a pull request, so the version cannot be raised by a direct commit.

Replaces the release pull request and its full run (`release/*`, label `release`), and in the entry of 2026-12-19 in the archive about the full run the part that the publish gate looks for its jobs. The label `full-ci` and the run by hand stay.
