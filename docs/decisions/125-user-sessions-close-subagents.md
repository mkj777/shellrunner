# 2026-12-22 A session the user opened closes any resting subagent

A session the user opened may close every agent that another session or the Claude desktop app started, or put it to sleep, without a question in the window, whichever session started it and whether or not that one is still open. The consent is that the user tells the session to do it; the description of `control_agent` says so to the agents.

Why: when the user goes on with their main session somewhere else, for example after a change of the account, it no longer counts as the one that started its agents. Told to close the finished ones, it could only raise questions the user had just answered.

Unchanged: a workspace the user opened or took is never closed by a session without a question; a started agent closes at once only what it started itself; an agent that works, or has unsent input, a waiting message or a handover, is asked about, whoever calls; close requests of one caller within 10 seconds are one question; between computers the user is always asked; folder, branch and uncommitted files stay. The host finds out who calls and who started an agent, never from an argument. If anything it knows says that the calling session was started by an agent, the user is asked.

Replaces the line of 2026-12-20 in the archive on who closes another agent at once.
