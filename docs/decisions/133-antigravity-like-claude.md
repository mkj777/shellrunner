# 2026-12-23 Antigravity shows its state and takes over like Claude Code

Antigravity (`agy`) counts as an agent like Claude Code and Codex: with its icon, its state, its limits, resumed after a restart and with a takeover in both directions. Only Antigravity, not the older Gemini CLI. It goes the way Codex went (#132) and shares its code.

A full Claude goes on with Antigravity only where the user turned that on, which is off at first, and only when no Claude account is free; Codex, where it is allowed, comes before it. When the limit of Antigravity is full, a free Claude account takes the task over. It is always a new conversation that gets the task.

The limits come from `agy usage`, not from Google's servers with the stored login. Google allows other programs to run the unmodified CLI, but not to use its login themselves, and earlier answers in its forum called frequent polling unsupported. So shellrunner never reads the login and asks seldom. The price: no plan, no limits shared between computers, and only the limits of the Gemini models.

shellrunner enters its MCP server into `~/.gemini/config/mcp_config.json`, which the Antigravity app reads too, so that an Antigravity agent can answer messages and hand over. Removing the setup takes it out again. No hooks are entered, as the state comes from the terminal.

The row of a workspace in the sidebar carries the mark of an agent that is not Claude. Claude has none, because most agents are.
