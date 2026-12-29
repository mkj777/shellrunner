# 2026-12-29 A draft with a failed check is gray, and its agent is told at once

- A draft whose checks fail stays gray in the sidebar. Pointing at the row still names the failed check. Yellow while something runs stays, and one that is ready for review still turns red.
- A failed check on a draft wakes its agent right away and does not wait for "ready for review". The rules stay: once per commit, and after two fixes in vain the user is asked. A merge conflict still counts only from "ready for review" on.
- A check that was cancelled and never ran again has not failed. A ready pull request with one is gray, not red or green, and pointing at it names the check. This part was decided by the agent.

Why: the color shows what needs the user, and with a draft that is still its agent. Pull requests stayed red until the next push, although every check had passed (#122 for 65 minutes, also #139 and #148), because a cancelled run had left its checks behind.

Changes in `docs/decisions/229-checks-color-the-pull-request.md` that a draft with a failed check is red, and in `docs/decisions/251-red-checks-wake-the-agent.md` that shellrunner watches only from "ready for review" on. CI still does not run on the drafts of this repository (`docs/decisions/241-no-ci-on-drafts.md`).
