# 2026-12-23 A model overview recommends, and lives in this repository

shellrunner shows in the settings, in a tab Models with one row per task, which model suits which task on the user's accounts, and gives agents that start others the same as a short suggestion. What the user or their CLAUDE.md names always wins; account order, reserves and "takes over" stay as they are.

The overview is data in `models/`, fetched by every shellrunner from `main`, so that a new model needs no update of the app. It can cause nothing but a recommendation. Users change entries only for themselves; these changes come first, are marked and can be undone.

Every statement has a source and a date and says whether it is an independent test, said by the vendor or experience. Models are put side by side only within one size.

Why: agents picked models by habit, and nobody can keep up with three providers. A view of its own with the models side by side by size was the other choice; the rows by task answer the question one has.

Replaces #155 for the number of tabs: there are seven.
