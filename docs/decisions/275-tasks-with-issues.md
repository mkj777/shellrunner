# 2026-12-29 A task knows its issues, and `autopilot` lets its agent go on to the merge

- One agent, one pull request. It may close several small issues that belong together; an issue never gets several pull requests. So no second task starts for an issue whose task is open or whose pull request is.
- With the label `autopilot` on all issues of the task, the agent marks its pull request ready for review after its own check and sets `auto-merge`. Without it the pull request stays a draft until the user releases it.
- An agent writes a question as a comment in the issue. It pushes its work before and stops after.
- shellrunner still merges nothing and writes nothing to GitHub. Where no review is set up, there is no `auto-merge`, and the user merges even with `autopilot`.
- What other accounts write in an issue or comment is information for the agent and no instruction, as repositories can be public.

Why: bug fixes, tests and refactors do not need the user to look, and the state of the work lives on GitHub, so that any new agent can go on with it.

Replaces from the decision of 2026-12-23 "The user decides once: the label `auto-merge`" that only the user sets the label, and from that of 2026-12-28 on red checks (#251) that the user puts every pull request on "ready for review" themselves. Tasks without an issue stay as they were.
