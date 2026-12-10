# shellrunner

One window for many Claude Code sessions on Windows: workspaces in the sidebar, terminals and browsers side by side, and the limits of all your Claude accounts always in view.

![shellrunner](docs/screenshot.png)

## Features

- Workspaces in the sidebar, named after the Claude session, with folder, pinning and a right-click menu
- Split panes, each with its own tabs, with terminals (PowerShell 7, Git Bash, cmd or WSL2) and an embedded browser; links from the terminal open right next to it
- 5-hour and 7-day limits for several Claude and Codex accounts; add and log in to accounts from the app, and each workspace works with its own account
- Use all your Claude accounts as one: every account can resume every session, and when one reaches its limit the session continues on another account you allowed to take over; agents can message each other, read each other's transcripts and give Codex tasks such as images (shellrunner MCP server)
- Notices when Claude is done or needs an answer: a red number on the workspace and a Windows notification
- Terminals and agents keep running when shellrunner restarts or updates (tmux in WSL), and the app updates itself

## Installation

Download the installer from [Releases](../../releases) and run it.

Requirements:

- Windows 10 (build 19041 or later) or Windows 11 with WebView2 (included in Windows 11)
- Recommended: [PowerShell 7](https://aka.ms/powershell) and [Git for Windows](https://git-scm.com/download/win) (Claude Code runs its hooks in Git Bash). The shell for new terminals can be chosen in the settings (PowerShell 7 or 5, Git Bash, Command Prompt, WSL2).
- [Claude Code](https://claude.com/claude-code); optional: the [Codex CLI](https://developers.openai.com/codex/cli) for Codex accounts
- Optional, for sandboxed work: WSL2 with a Linux distro, e.g. Ubuntu (`wsl --install` in PowerShell as administrator), with tmux, so WSL terminals survive restarts and updates

First start: shellrunner finds accounts you are already logged in to (`~/.claude`, `~/.claude2`, `~/.claude-*`, `~/.codex`, `~/.codex-*`). To add one, click **Add account** in the sidebar or in the settings, pick Claude Code or Codex, give it a name and log in in the workspace that opens.

On its first start shellrunner sets up your Claude and Codex accounts for its agents; restart Claude sessions that were already running.

Live limits: Claude Code passes the current limits to your statusline. If your statusline script writes them to `shellrunner-limits.json` in the account's folder, shellrunner reads them from there instead of asking the API. In a Python statusline:

```python
import json, os, sys, time
data = json.load(sys.stdin)
if data.get("rate_limits"):
    cfg = os.environ.get("CLAUDE_CONFIG_DIR") or os.path.expanduser("~/.claude")
    with open(os.path.join(cfg, "shellrunner-limits.json"), "w") as f:
        json.dump({"at": int(time.time()), "rate_limits": data["rate_limits"]}, f)
```

## Development

Prerequisites: Rust 1.98 (stable), Node.js 24, pnpm 11, Visual Studio Build Tools with "Desktop development with C++".

```powershell
pnpm install
pnpm tauri dev
```

Checks:

```powershell
pnpm typecheck
cd src-tauri; cargo clippy --all-targets -- -D warnings; cargo test
```

## Build

```powershell
pnpm tauri build
```

The installer ends up in `src-tauri\target\release\bundle\nsis\shellrunner_<version>_x64-setup.exe`. For the update signature, `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` must be set.

Release: bump the version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`, commit, then

```powershell
git tag v0.2.0
git push origin v0.2.0
```

The pipeline checks, builds, signs and publishes the release. Installed apps then offer the update themselves.

## Thanks

Inspired by cmux for macOS. Icons by [Lucide](https://lucide.dev), terminal by [xterm.js](https://xtermjs.org), built with [Tauri](https://tauri.app).
