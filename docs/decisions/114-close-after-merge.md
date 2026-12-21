# 2026-12-21 Agents close by themselves once their pull request is over

An agent with a worktree of its own, from `start_task` or `start_agent`, sleeps while its pull request is open and can be woken with a message. Once the pull request is merged, or closed without a merge, shellrunner closes its workspace and removes the worktree if nothing in it gets lost. A task without a pull request closes when it is handed in, as before. An agent from `start_agent` without a worktree stays open, because nothing tells that it is finished.

Why: finished agents stayed open and their worktrees stayed on disk, because the only try to remove them came before the merge. A rule for agents ("who starts, closes") does not hold, as the one who gave the work may be closed, asleep or at its limit when the merge comes hours later. After handing in there is often a conflict or a red check, which the same agent solves best, so it must not be closed before the merge.

shellrunner asks GitHub only whether a pull request is still open, and only for agents that wait for it. It still merges nothing, judges no review and wakes no agent because of checks or a review.

Never closed: an agent that works, asks something or has unsent input, and a workspace the user took. No branch is deleted.

Limits the entry of 2026-12-21 in the archive that shellrunner no longer watches pull requests: this one question is asked again, everything else in it holds.
