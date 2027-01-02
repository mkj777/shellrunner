# 2026-12-29 `Looks good` releases a pull request, for the commit the user saw

- `Looks good` marks the pull request ready for review and sets `auto-merge`. CI, review, fixer and merge then go on without the user.
- It counts for the commit the user saw. If another one came in the meantime, shellrunner says so and releases nothing. Either both steps happen or none.
- In a repository without the label `auto-merge` the pull request only becomes ready, and the user is told that they merge it.
- A change or an answer goes to the agent that worked on it, or to a fresh one.
- By itself shellrunner still marks nothing ready, sets no `auto-merge` and merges nothing.

Why: until now this took a visit to GitHub with two steps, and for a change the user had to find the right agent.

Replaces from the decision of 2026-12-28 on red checks (#251) that shellrunner marks nothing ready, and from that of 2026-12-29 on tasks with issues (#275) that it writes nothing to GitHub, both only for what the user clicks.
