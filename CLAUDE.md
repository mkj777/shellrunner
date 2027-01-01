## Way of working

- Docs live only in /docs.
- Record a decision as its own short file `docs/decisions/<issue number>-<short-name>.md` that starts with `# YYYY-MM-DD <title>` and says what was decided, why and what it replaces. Only what the user decided or what the code does not show goes in; how something is built belongs in `docs/architecture.md`. A decision is never deleted or reworded: put `[superseded YYYY-MM-DD]` after "# ", or after "- " in the archive `docs/decisions.md`, which takes no new lines.
- No code comments, except short explanations of complex functions; no justifications or decisions in code comments.
- Commit messages in Conventional Commits format (feat:, fix:, refactor:, style:, chore:, docs:, ...).
- New features reach main only through a pull request, never by a direct push, and are released only by a version tag.

## The README contains only:

1. Name and one sentence on what it is. What it solves, not how it works internally.
2. Screenshot or GIF. For an app with a UI this is the strongest part of the whole README.
3. Features: three to six bullet points, only what is actually in, nothing planned.
4. Installation for users: link to the DMG or the releases, system requirements.
5. Development: prerequisites (Rust, Node, pnpm with versions), then the commands to copy.
6. Build: how to build a release.
7. Optional: acknowledgements etc.

Before every release, bring the README up to date as well: features, screenshots, requirements, versions and commands match what is going out. The update is on the default branch before the version tag is set.

## Notes

- `scripts/check.sh` is the command that checks the work (on Windows in Git Bash); run it before a PR is ready, the CI runs the same and splits it over its jobs. Which jobs a change needs is decided by path in `scripts/plan.mjs`; code that reads files of another folder needs its rule there. Beyond it, write tests for what was built and run only those locally; CI covers the rest. E2E tests run only in CI, never locally: they open shellrunner windows on the user's desktop.
- `pnpm shots` takes the pictures of the whole window for a pull request, before and after, with made-up data and without opening a window (`docs/screenshots.md`).
- A dev build restarts the session: edit `src-tauri` in a worktree if running inside `tauri dev`.
