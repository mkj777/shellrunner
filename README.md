# shellrunner

One window for many Claude Code and Codex sessions: workspaces in the sidebar, terminals and browsers side by side, and the limits of all your accounts always in view.

![shellrunner](docs/screenshot.png)

## Features

- Workspaces in the sidebar with split panes, tabs and an embedded browser; links from a terminal open right next to it
- Terminals run in a background process: they keep running when the window closes or updates, and after a restart every agent session is resumed in its place
- The limits of all your Claude Code and Codex accounts with their subscription (5-hour and 7-day, or monthly on a free plan) and a forecast for the week
- Every Claude Code conversation can be resumed on every account; at a usage limit a session continues on another account you allowed to take over
- Agents message each other across workspaces, read each other's transcripts and give Codex tasks such as images; a red number and a notification show when one needs you. In chef mode one session per computer steers the others there, the chefs hand work to each other, and nothing their agents publish leaves a computer without your yes
- Your computers use each other's terminals and compare their Claude Code and Codex setups; you choose whose version both get, delete on both, or keep them alike automatically

How to work with shellrunner: you talk, the chef session steers, and only a pull request or a release waits for your yes.

```mermaid
flowchart TD
    U([You]) -->|"voice or text"| C[Claude app]
    C -->|"shellrunner MCP"| H["CHEF SESSION in shellrunner"]
    H -->|"starts with model and effort"| A1["Agent 1: own workspace and worktree, PC"]
    H -->|"starts with model and effort"| A2["Agent 2: own workspace and worktree, Mac"]
    A1 <-->|"messages"| A2
    A1 -->|"done, questions"| H
    A2 -->|"done, questions"| H
    A1 -.->|"usage limit: same session, other account"| A1
    H -->|"asks for a yes: pull request, release"| L[(Approval list)]
    H -->|"explains"| C
    C -->|"your yes"| L
    U -->|"or the button in the window or on the phone"| L
    L -->|"one-time pass for exactly that command"| A1
```

## Installation

Windows: download the installer from [Releases](../../releases) and run it. The installer is not
signed, so Windows SmartScreen says "Windows protected your PC"; choose **More info**, then
**Run anyway**.

macOS: download the DMG from [Releases](../../releases) and drag the app to Applications.

Requirements:

- Windows 10 (build 19041 or later) or Windows 11 with WebView2, [PowerShell 7](https://aka.ms/powershell) recommended, [Git for Windows](https://git-scm.com/download/win)
- macOS on Apple silicon or Intel, with Git from the Xcode command line tools
- [Claude Code](https://code.claude.com/docs/en/setup) in the terminal; optional: the [Codex CLI](https://developers.openai.com/codex/cli)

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

Checks:

```powershell
pnpm typecheck
cargo fmt --check --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
pnpm e2e
```

## Build

```powershell
pnpm tauri build
```

The installer ends up in `src-tauri\target\release\bundle\nsis\shellrunner_<version>_x64-setup.exe`,
on macOS the DMG in `src-tauri/target/release/bundle/dmg`. For the update signature, `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` must be set.

Release: bump the version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`, commit, then

```powershell
git tag v0.2.0
git push origin v0.2.0
```

The pipeline checks, builds, signs and publishes the release. Installed apps then offer the update themselves.

## Thanks

Inspired by cmux for macOS. Icons by [Lucide](https://lucide.dev) and [LobeHub](https://github.com/lobehub/lobe-icons), components by [Base UI](https://base-ui.com), terminal by [xterm.js](https://xtermjs.org), built with [Tauri](https://tauri.app).
