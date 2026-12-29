# 2026-12-29 A workspace can close without its subagents

When the user closes a workspace that has subagents or tasks under it, the window asks what happens to them, whether or not anything works. `Close workspace` closes only the workspace: what stands under it stays open and runs on, in rows of its own as in #231, or one level up if the closed one was itself a subagent. `Close all` closes everything under it too, over all levels, sleeping and pinned ones included. The first is the preselected answer because it ends no work of the subagents.

As before: a single subagent can be closed alone. Branches, pull requests, worktrees with unmerged work and conversations stay. A session that ends by itself, such as after a crash, leaves its subagents open, and so does one that an agent or the merge of a pull request closes. "Close others" spares a session if the workspace it was called on or a pinned one stands under it.

Why: sessions that hand out tasks stayed open for hours or days and piled up context, only so that their running tasks were not ended.

Replaces the decision of 2026-12-23 (#164), after which all subagents always closed with their workspace.
