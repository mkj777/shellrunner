---
name: verify
description: Try a change to shellrunner for real, with made-up data and without a window, and take pictures of it. Use before a pull request is called done.
---

# Try shellrunner without touching the installed one

The installed app, its host and its data folder hold the user's running sessions. Never stop, change or
update them, and open no window: E2E tests (`e2e/`) run only in CI.

## The surface: `pnpm shots`

Pictures of the whole window with sample data, also of another commit (`--ref origin/main --prefix before-`).
Write your data into a file outside the repository, see `docs/screenshots.md`. What a terminal shows is one
text with `\r\n` between the lines.

## The host: a throwaway test

`src-tauri/tests/common/mod.rs` starts a debug host with its own data, home and work folder and no window.
Write `src-tauri/tests/zz_try.rs`, run it with `cargo test --test zz_try -- --nocapture`, and delete it again.
It begins with `mod common; use common::*;`. The tests that stay are modules of `src-tauri/tests/integration/main.rs`.

- `Host::dirs()`, then accounts (`claude_account`, `codex_account`, `antigravity_account`) and `fake_claude()`,
  then `run()` and `connect()`.
- `workspace`, `type_line`, `expect_text` and `state` work the terminal; `h.tool(&tab, "list_agents", …)` calls a tool as the
  agent in it; `h.reboot()` and `h.run()` are a restart. Afterwards `term.attach` wakes a sleeping agent.
- `fake_agents(&["codex", "antigravity"])` puts stand-ins for the terminals of Codex and Antigravity on the PATH; `agent_calls`
  shows how they were started. With `only_own_programs()` first, the real ones are never found.
- The fake Claude knows lines such as `limit`, `permission` and `work …`. A handover blocks the next one for about 6 seconds.
- Issues that start by themselves, on the real GitHub: only with `SHELLRUNNER_START_LABEL` set to a label of your own, as the
  user's issues carry `start`. Close your test issues and delete the label afterwards.
- Set `SHELLRUNNER_USAGE_URL` to `http://127.0.0.1:1/`, or the made-up login is sent to the real server.

## A real window: `run-hidden` (Windows)

For a native window that has to be drawn for real: `src-tauri/target/debug/shellrunner.exe run-hidden --timeout 60 -- <program> …`
(after `cargo build`; `shellrunner-agent run-hidden` once the installed version has it). The program and all it starts get a
desktop of their own, never the user's; the exit code is the program's, and nothing stays behind. Only a program on that desktop
sees its windows, so start one script that opens the app, takes the picture with `PrintWindow` and flag 2, and ends.
Not for programs that hand over to one that already runs, and not for shellrunner's own window: use `pnpm shots`.

## With a real `agy` or `codex`

Each prompt uses the user's quota: few and tiny ones, on the smallest model. Give the CLI its own home, never the user's.
For `agy` set `USERPROFILE` and `HOME` to `h.home()`; with the empty file `.gemini/antigravity-unified-session`, which
`antigravity_account` writes, it finds the login in the system's keyring. Never run `agy logout` there, it would sign the user
out. Without `antigravity-cli/cache/onboarding.json` it starts with its welcome screens.

For a whole turn of `codex` without quota: a home `.codex-<name>` with a made-up `auth.json`, and in its `config.toml` a
`model_provider` with `wire_api = "responses"` whose `base_url` is a small server of yours. Its tools are called through `exec`.
shellrunner's tools reach the test host only with `SHELLRUNNER_DATA` and `SHELLRUNNER_HOME` in `env_vars` of `mcp_servers.shellrunner`.

## With the real `claude` and a made-up server

No quota and no account of the user: a small server of yours answers `/v1/messages` and `/v1/messages/count_tokens`,
and the host gets `ANTHROPIC_BASE_URL`, a made-up `CLAUDE_CODE_OAUTH_TOKEN` and `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`.

Set `USERPROFILE` and `HOME` to `h.home()` too, and unset the `CLAUDE*` variables of your own session before `cargo test`.
Without that the default account of the test is the user's real `~/.claude`, and Claude writes into it. A `.claude.json`
with `hasCompletedOnboarding`, `theme` and `trusted_work(h)` as `projects` belongs into the home and into the account folder.

The summary of a resting session (`idleCompaction`) did not happen against such a server.

## What cannot be tried here

Say in the pull request that it was not tried, and what you did instead:

- iPhone: CI builds the app. Its core has `swift test` in `ios/Kit`, the app `ios/test.sh`; both need a Mac, so ask a helper on one
  (`start_helper`) if there is one.
- macOS and Linux: `pnpm shots` runs there in CI too; for the host, unit tests and the macOS job of the CI.
- Installing, updating, the tray and the start at login: E2E in CI (`e2e/released.spec.ts` for the update). Never on this computer.
- Real accounts, limits and logins: the stand-ins above.
- Workflows: `actionlint`, and `node --test` for their scripts. Never start a release to try one.

## At the end

`scripts/check.sh`, and the tests of the area with `cargo nextest run <file>::`, for example `cargo nextest run issue114_merge::`.
