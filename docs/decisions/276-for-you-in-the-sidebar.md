# [superseded 2026-12-31] 2026-12-30 The sidebar sorts by what needs the user

- What needs the user stands on top of the sidebar, over all computers and projects, with its number: finished drafts, questions, held calls, pull requests that are left to the user to merge, that their agent does not get green, or that were not merged after the review. It also holds the user's drafts that have no agent or task here.
- Below, each computer has the user's own workspaces, the tasks that will need a look later, and pale and foldable those on autopilot. A task on autopilot that gets stuck moves up to what needs the user. One that the user released with `auto-merge` counts as on autopilot.
- There is no page, dialog or list of its own for this. Three such designs were shown; the user wants only the sidebar to change.
- However many wait, nothing is slowed down.

Why: finished drafts waited longer for the user than for checks, review and merge together, and all tasks looked alike. The user wants to see at a glance which changes just happen and which to look into, above all once they are finished.

Replaces, of the decision of 2026-12-22 (#123) and of 2026-12-28 (#232), that tasks stand under the session that started them and that there are only the sections `Workspaces` and `Tasks`; of the decision of 2026-12-27 (#231), that the sidebar has no list of tasks; and the line for held calls at the bottom of the sidebar. Agents without a branch of their own still stand under their session, and every row is still one line.
