# 2026-12-27 A repository stands once among the recent projects, never as a worktree

Opening a new workspace lists every repository once, with its main folder, and no worktrees; a repository cloned twice shows the clone used last. Work in a worktree counts as work in its repository.

Agents work in worktrees of their own, which filled the list until the other projects fell out of it, also for `start_task`, which looks names up there. Filtering only when the list is shown would not have kept them in it.
