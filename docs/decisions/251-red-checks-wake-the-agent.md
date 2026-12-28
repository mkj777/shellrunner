# 2026-12-28 shellrunner watches the checks and wakes the agent only if something is red

- No agent waits for checks, review or merge. It is done once its draft is finished, and after a fix once it pushed.
- The user puts the pull request on "ready for review" themselves, often with `auto-merge`. From then on shellrunner watches it.
- Only if a check fails or the pull request conflicts with its target branch, shellrunner writes to the agent that works on it. If all is green, the agent hears nothing.
- Review findings still go to the fixer. shellrunner merges nothing, restarts no check and marks nothing ready.

Why: agents polled for checks over many minutes, which cost limit and mostly found everything green, while a red check reached nobody until the user wrote the agent by hand.

Replaces the part of the entry of 2026-12-21 "shellrunner no longer watches or merges pull requests" that shellrunner wakes no agent on red checks or blockers. That the user merges and shellrunner does not stays.
