# 2026-12-30 Conflicts are solved in turn, only the first pull request's agent is woken

Decided by the user:

- Ready pull requests of a repository that change the same files stand in one line. shellrunner wakes only the agent of the first about its conflict, the next one's after that merge.
- One that is not merged by itself (no `auto-merge`, a draft) or does not get on holds nobody.
- A conflict that only a new `main` brought is not a try in vain.
- A red check still wakes the agent at once. shellrunner still merges nothing.

Why: every merge woke all agents whose pull request got a conflict from it, and the first of them to be merged undid the work of the others. On 2026-12-30 two merges led to five repairs, each with a run of an agent and a full CI. The merge queue of GitHub exists only for organizations and solves no conflicts.

Decided by the agent:

- One without a conflict that is about to be merged goes before those with one, as its merge would bring them the next conflict. Then the lower number goes first.
- "Does not get on" also means an hour at the front without a new commit. It then holds nobody until it moves.
- A conflict that is still there after a push, while `main` stood still, does count as a try in vain. Otherwise an agent that cannot solve it would be woken for ever.
- One with `auto-merge` and a conflict that no agent solves now stands with what needs the user. Until now nothing was said of it.

Changes in `docs/decisions/251-red-checks-wake-the-agent.md` that every conflict wakes its agent right away, and in `docs/decisions/277-rework-by-a-fresh-agent.md` that a conflict counts among the two tries.
