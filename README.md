# shellrunner

From anywhere, you talk to Claude and hand out tasks: shellrunner starts one agent per task on your computer, the agent brings it to a reviewed pull request that you merge, and when you ask later, Claude knows what is done, what is running and where you are needed.

```mermaid
flowchart LR
    U([You]) -->|"voice or text"| C[Claude app]
    C -->|"hands out a task"| T[Tasks in shellrunner]
    T -->|"one agent per task"| A[Agents on your computer]
    A -->|"pull request and review, you merge"| M([Merged result])
    M -.->|"ask later: what is done, what runs, where you are needed"| C
```

![shellrunner](docs/screenshot.png)

## Features

- Workspaces in the sidebar with split panes, tabs and an embedded browser; links from a terminal open right next to it. If you prefer to talk, a chat view (Settings > General) shows the same sessions as chats with a companion for each project, next to its tasks, pull requests and issues
- Terminals run in a background process: they keep running when the window closes or updates, and after a restart every agent session is resumed in its place
- The limits of all your Claude Code and Codex accounts and of Antigravity with their subscription (5-hour and 7-day, or monthly on a free plan) and a forecast for the week, and [which model suits which task](docs/models.md) on them, for you and for the agents that start others
- Every Claude Code conversation can be resumed on every account; at a usage limit a session continues on another account you allowed to take over, also between Claude Code, Codex and Antigravity
- Agents message each other across workspaces, read each other's transcripts, start Claude, Codex or Antigravity agents of their own and give Codex tasks such as images; a red number and a notification show when one needs you, and a call Claude Code holds is approved or denied from the window or the iPhone app. You hand out tasks from the Claude app or a session of your own, with the model and effort each needs; each task gets one agent in auto mode that works up to its pull request, and you merge
- Your computers use each other's terminals and compare their Claude Code and Codex setups; you choose whose version both get, delete on both, or keep them alike automatically

## Installation

Windows: download the installer from [Releases](../../releases) and run it. The installer is not
signed, so Windows SmartScreen says "Windows protected your PC"; choose **More info**, then
**Run anyway**.

macOS: download the DMG from [Releases](../../releases) and drag the app to Applications.

Requirements:

- Windows 10 (build 19041 or later) or Windows 11 with WebView2, [PowerShell 7](https://aka.ms/powershell) recommended, [Git for Windows](https://git-scm.com/download/win)
- macOS on Apple silicon or Intel, with Git from the Xcode command line tools
- [Claude Code](https://code.claude.com/docs/en/setup) in the terminal; optional: the [Codex CLI](https://developers.openai.com/codex/cli) and the [Antigravity CLI](https://antigravity.google/docs/cli/using/)

On first start shellrunner names what is missing and asks before it changes your account folders.

shellrunner reads your stored login token to show limits and switches accounts by itself at a
limit. Both may conflict with the terms of Anthropic and OpenAI; you use them at your own risk.

## Development

Prerequisites: Rust 1.98 (stable), Node.js 24, pnpm 11; on Windows also PowerShell 7 and the Visual
Studio Build Tools with "Desktop development with C++", on macOS the Xcode command line tools.

```powershell
pnpm install
pnpm tauri dev
```

A development build runs next to an installed shellrunner: it has its own data, session host, port and window data, and leaves your accounts' hooks to the installed app. You can develop inside the installed app.

Checks, the same command as in CI (on Windows in Git Bash):

```bash
scripts/check.sh
```

The Rust integration tests: `cargo test --manifest-path src-tauri/Cargo.toml`.

The e2e tests (`pnpm e2e`) open shellrunner windows and run in CI; `SHELLRUNNER_E2E=1` runs them locally.

## Build

```powershell
pnpm tauri build
```

The installer ends up in `src-tauri\target\release\bundle\nsis\shellrunner_<version>_x64-setup.exe`,
on macOS the DMG in `src-tauri/target/release/bundle/dmg`. For the update signature, `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` must be set.

Release: first bring the README on `main` up to date (features, screenshots, requirements, versions, commands), then tag the state of `main` that should go out. The version comes from the tag.

```powershell
git fetch origin
git tag v0.7.1 origin/main
git push origin v0.7.1
```

The pipeline builds and signs, waits until CI is green for that commit, uploads the iPhone app to TestFlight if it changed, and then publishes. Installed apps then offer the update themselves.

## Thanks

Inspired by cmux for macOS. Icons by [Lucide](https://lucide.dev) and [LobeHub](https://github.com/lobehub/lobe-icons), components by [Base UI](https://base-ui.com), terminal by [xterm.js](https://xtermjs.org), built with [Tauri](https://tauri.app).
