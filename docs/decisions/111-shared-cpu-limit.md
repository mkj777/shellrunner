# 2026-12-21 One CPU limit for all terminals

Everything that runs in the terminals shares one part of the computer's threads, three quarters by default, and runs with a lower priority than normal programs. The user can change the number or switch the limit off. The window and the session host are never limited, and no process is ended, stopped or refused because of the limit.

Why: agents build in worktrees of their own, and limits such as cargo's `jobs` count per run and only for cargo, so two builds together still took every thread and the computer hung. shellrunner starts all terminals, so it is the place where one limit can hold for all of them. A memory limit and a queue for builds are not part of it.

Replaces nothing.
