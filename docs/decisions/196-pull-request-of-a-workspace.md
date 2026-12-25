# 2026-12-25 A workspace that works on a pull request itself shows it

A workspace whose agent works on a pull request itself shows its sign and number in the second line, left of the repository. It counts as working on it when the branch checked out there has one, or when its agent pushed to it or opened it. Mentioning, reading, commenting on or merging one does not count. If a subagent takes care of a pull request, only the subagent shows it. With several, the last one is shown.

Merged or closed, it stays for one day, or until the next pull request takes its place. The workspace stays open.

Why: who works without a subagent had to look for the pull request on GitHub. A session that only hands out tasks talks about many and must not show changing numbers. After a merge the user should still see that it is in when they next look, and a day later the sign says nothing new; the row steps back after a day without work as well.

It limits the decision of 2026-12-23 (#180) that the rows of the workspaces do not change. Its pale sign for "none yet" still belongs to subagents only.
