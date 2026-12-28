# [superseded 2026-12-27] 2026-12-22 The task list leaves the sidebar, its agents stand under who started them

The sidebar has no group "Tasks" any more, and no setting brings it back. The agent of a task is listed like every other one: under the session that started it, or, if the Claude desktop app did, under one entry named "Desktop Session".

Why: the list showed nothing new. Result and review are in the pull request, and since #104 the agents stand compactly under their session. Without the list the agents of tasks would have been nowhere, as they were no workspaces.

"Desktop Session" is made up: it has no terminal, and shellrunner cannot read the chat behind it or tell one chat from another, so there is one entry for all of them on each computer. It exists only while it has agents.

An agent that needs the user shows the red number in its row until the user has answered, and the user answers in its terminal. The tools for tasks (`start_task`, `tasks`, `answer_task` and so on) stay as they are.

"Make workspace" goes with the list: the agent is a workspace already, and pinning it keeps it from closing with its task. Closed agents, also those of `start_agent`, get no new view: `tasks` names them and why a worktree stayed, and the user tells Claude to open a conversation again (`open_task`), which then is a normal row in the sidebar.

Replaces the line of 2026-12-20 on the group for tasks in the archive, and in the one on the welcome screen only that a question is answered in the sidebar. It also replaces the part on "Make workspace" in the archive line of 2026-12-20 that defines it; that line's part on the skills a task names still holds.
