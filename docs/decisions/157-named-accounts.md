# 2026-12-23 Agents choose the account by name

Whoever hands out a task may name the account its agent runs on, and an agent may move itself or another agent to a named account at any time, not only at a limit. Without a name shellrunner picks the account as before.

A named account counts as one the user chose: the reserve of the main account and the switch "takes over" do not hold it back. If it is full or unknown, the caller is told so; no other account is taken instead, and a running agent stays where it is.

A working agent is never cut off, the move waits for the end of its turn. A session the user opened is moved by another agent only after the user said yes in the window.

Why: the user often wants to change earlier than at the limit, for example to keep an account free for something else, and wants to say so to an agent in one sentence.
