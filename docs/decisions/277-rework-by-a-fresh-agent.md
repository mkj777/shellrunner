# 2026-12-30 After an hour's pause a fresh agent does the rework

Rework is a red check, a conflict, a change the user wants or their answer to a question. Decided by the user:

- Up to an hour after its last turn the same agent goes on, afterwards a new one that reads the issue and the pull request.
- After two tries in vain shellrunner stops and the user hears of it. The tries count for the pull request, whoever made them.

Why: after an hour Claude no longer has the conversation in its cache and reads all of it anew. Over ten real cases that cost about twice as much as a fresh agent. Within the hour both cost the same, and the old one knows the work. And if the agent was gone, the work lay there until the user started somebody.

Decided by the agent:

- The hour holds for Codex and Antigravity too. An agent whose terminal is closed counts as gone, also within the hour.
- It stays the same task, branch, folder and terminal. The fresh agent gets the task text only if the task has no issue.
- Not replaced: an agent that works, asks, is at its limit, waits for a helper or has unsent text. If the user opened the conversation again or works in that folder, their session gets the message and no second agent starts.
- A change wanted on a pull request that is ready waits until no check, review or fixer runs on it, also for the same agent.
- A red check does not reach an agent whose question is still open: it would go on without the answer.
- A question outlives its agent. An answer goes to a new one, unless the user stopped the task.
- Agents of `start_agent` and sessions of the user have no task and stay as they were.

Replaces in `docs/decisions/114-close-after-merge.md` that the same agent solves conflicts and red checks best, which now holds for the first hour only, and in `docs/decisions/251-red-checks-wake-the-agent.md` that the message always goes to the agent that built the pull request.
