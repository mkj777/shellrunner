# 2026-12-30 Issues with the label `start` start by themselves

- The label `start` means: may begin. shellrunner looks for it in all repositories of the user and starts one agent for each issue, the oldest first. It is off until the user says in the settings how many tasks may run at once.
- Only what comes from the user's own GitHub account starts: they wrote the issue, nobody else changed its text, and they set the label.
- An issue blocked by an open one waits. Many open drafts hold nothing up.
- If several small issues belong together, `start` is on one of them, which names the others. One agent solves them in one pull request.
- `model:…` and `effort:…` choose who works on it, also Codex and Antigravity. Without them it is what the model overview recommends for building, with the user's own changes. A model that does not exist starts nothing.
- An issue starts once. After its task was stopped or its pull request closed, only setting the label again starts it once more.

These parts were decided by the agent:

- A task that waits for an answer keeps its place, only one that waits for the merge gives it up. Otherwise a fault that stops every agent at once would start all issues one after the other.
- shellrunner still writes nothing to GitHub, so a computer that is switched off cannot tell what it started. The computers in reach ask each other before every start, and the agent opens its draft before it builds, which all others see.
- The waiting issues stand under the setting until the list of what needs the user (#276) takes them.

Why: a chat had to stay open only to hand out the next task, and with every message it got more expensive. Whoever can write in a public repository would otherwise have an agent work with the user's rights.

Replaces the part of the decision of 2026-12-29 on issues (#275) that a task starts only when somebody hands it out. Tasks from `start_task` stay as they were.
