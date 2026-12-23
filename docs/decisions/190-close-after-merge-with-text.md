# 2026-12-23 Unsent text does not keep an agent after its merge

Once its pull request is merged, an agent closes even if text stands in its input, within a minute. This holds for agents of `start_task` and for other subagents with a worktree of their own. While the pull request is open, or if it was closed without a merge, unsent text still keeps the agent from closing and from being put to sleep.

Why: after the merge the work is done, and a line half typed to that agent is worth nothing. The user had to clean up by hand, also when shellrunner only took a suggestion of Claude Code for text.

A pull request closed without a merge is left out because the user may be about to say what should happen instead.

Replaces "or has unsent input" in what is never closed in the decision of 2026-12-21 (#114), for merged pull requests only, and with it the sentence in #165 that when an agent closes stays as decided there. An agent that works, asks something or is pinned, and a workspace the user took, still stay.
