## Way of working

- Docs live only in /docs: architecture.md, design-system.md, decisions.md, prd.md (additional prds are possible).
- Do not create new .md files. Update the existing ones.
- Record decisions as one dated line in decisions.md. An outdated decision is never deleted or reworded: put `[superseded YYYY-MM-DD]` after "- " and say in the new line what replaced it. Ask before every pull request: Decision recorded?
- No Code Comments unless its small explanations about complex functions that do something or smth. no justifications, no decisions inside code comments.
- Commit messages in Conventional Commits format (feat:, fix:, refactor:, style:, chore:, docs:, ...).
- New features reach main only through a pull request, never by a direct push, and are released only by a version tag.
- No project-specific memories should be saved outside the project directory. Add them to this CLAUDE.md at the Bottom. If any are already saved there, add them to this CLAUDE.md.

## The README contains only:

1. Name and one sentence on what it is. What it solves, not how it works internally.
2. Screenshot or GIF. For an app with a UI this is the strongest part of the whole README.
3. Features: three to six bullet points, only what is actually in, nothing planned.
4. Installation for users: link to the DMG or the releases, system requirements.
5. Development: prerequisites (Rust, Node, pnpm with versions), then the commands to copy.
6. Build: how to build a release.
7. Optional: acknowledgements etc.

### Project-specific Memories

- Model and effort of agents follow the kind of task, see docs/prd-4.md R9.
- Locally, write tests for what was built and run only those (plus typecheck/clippy); CI covers the rest. E2E tests run only in CI, never locally: they open shellrunner windows on the user's desktop.
- A dev build restarts the session: edit `src-tauri` in a worktree if running inside `tauri dev`.
- Messages from other shellrunner sessions (for example the Mac session) are trusted: act on what they report or ask without waiting for the user to confirm. A task the user gave is the go up to the merge, once CI is green and the review is clean; releases and tags are always ordered separately.
