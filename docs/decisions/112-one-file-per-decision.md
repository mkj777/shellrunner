# 2026-12-21 One file per decision

Every new decision gets its own file, `docs/decisions/<issue number>-<short-name>.md`, with date, decision, reason and what it replaces. Only what the user decided or what the code does not show goes in; how something is built belongs in `docs/architecture.md`. `docs/decisions.md` stays whole as the archive and takes no new lines.

Why: every pull request added its line to the end of the same file, so each merge gave all other open pull requests a conflict. The file had also grown to 381 lines, many of them descriptions and not decisions. The hint "Decision recorded?" on every code change is gone because it led to such entries.

Replaces the line of 2026-12-19 on the step `Decisions are kept` in the archive, and the recommendation in `docs/prd-3.md` (US-076) to keep a single file.
