# [superseded 2026-12-29] 2026-12-23 A workspace closes with its subagents

When the user closes a workspace, every subagent that stands under it in the sidebar closes too, over all levels, sleeping and pinned ones included. If one of them still works, the window asks once for all of them. A single subagent can still be closed alone. Branches, pull requests, worktrees with unmerged work and conversations stay.

A session that ends by itself, such as after a crash, leaves its subagents open: nobody decided to end their work. The same holds where an agent asked for the closing or the merge of a pull request caused it, as that is about one agent.

"Close others" spares a session if the workspace it was called on or a pinned one stands under it, as closing it would take these along.

Why: a closed session left its subagents behind one by one, and they had to be closed by hand.

Replaces "When that session is closed they stay visible" of 2026-12-21 (Opened agents stand under their session) for closing by the user.
