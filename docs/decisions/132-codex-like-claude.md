# 2026-12-22 Codex shows its state and takes over like Claude Code

Codex counts as an agent like Claude Code in the sidebar and at a full limit. A full Claude goes on with Codex only where the user turned that on and no Claude account is free, as before. New is the other direction: when the limit of a Codex account is full, a free Claude account takes the task over. Between the two it is always a new conversation that gets the task, never the same session.

The state comes from what Codex writes into its own terminal (OSC 7501), not from hooks. Codex has hooks by now, but the user has to approve each one by hand, and since Codex runs its sessions in one background process per account, a hook or MCP helper sees the variables of the terminal that happened to start that process, so its state would land on the wrong terminal. OSC 7501 needs no setting, so shellrunner enters nothing new into the Codex config and there is nothing more to remove.

No state is guessed. If two Codex sessions in one folder cannot be told apart, neither is taken over, and a Codex older than the report shows no waiting state.

Replaces two lines of the archive: that of 2026-12-16, that what an agent waits for comes from Claude's Notification hook only, and that of 2026-12-07, that Codex shows up as an agent through the MCP server (its reasons against Claude Code's channels still hold). The line of 2026-12-18 in the archive, that Codex takes over only where the user turned it on, still holds.
