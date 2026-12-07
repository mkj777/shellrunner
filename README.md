# winmux

One window for many Claude Code sessions on Windows: workspaces in the sidebar, terminals and browsers side by side, and the limits of all your Claude accounts always in view.

![winmux](docs/screenshot.png)

## Features

- Workspaces in the sidebar, named after the Claude session, with folder, pinning and a right-click menu
- Tabs and split panes with terminals (bash in WSL2) and an embedded browser; links from the terminal open right next to it
- 5-hour and 7-day limits for several Claude accounts; add and log in to accounts from the app, and each workspace works with its own account
- Notices when Claude is done or needs an answer: a red number on the workspace and a Windows notification
- Terminals and agents keep running when winmux restarts or updates (tmux in WSL), and the app updates itself

## Installation

Download the installer from [Releases](../../releases) and run it.

Requirements:

- Windows 10 (build 19041 or later) or Windows 11 with WebView2 (included in Windows 11)
- Recommended: WSL2 with a Linux distro, e.g. Ubuntu (`wsl --install` in PowerShell as administrator). Without it, winmux shows what to do on start and uses Git Bash or PowerShell until then. The shell for new terminals can also be chosen in the settings (WSL2, Git Bash, PowerShell 7 or 5, Command Prompt).
- [Claude Code](https://claude.com/claude-code) inside WSL; winmux offers to install it when you add an account
- tmux inside WSL (preinstalled on Ubuntu), so terminals survive restarts and updates; without it they end with the app

First start: winmux finds accounts you are already logged in to (`~/.claude`, `~/.claude2`, `~/.claude-*`). To add one, click **Add account** in the sidebar or in the settings, give it a name and log in in the workspace that opens.

Live limits: Claude Code passes the current limits to your statusline. If your statusline script writes them to `winmux-limits.json` in the account's folder, winmux reads them from there instead of asking the API. In a Python statusline:

```python
import json, os, sys, time
data = json.load(sys.stdin)
if data.get("rate_limits"):
    cfg = os.environ.get("CLAUDE_CONFIG_DIR") or os.path.expanduser("~/.claude")
    with open(os.path.join(cfg, "winmux-limits.json"), "w") as f:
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

The installer ends up in `src-tauri\target\release\bundle\nsis\winmux_<version>_x64-setup.exe`. For the update signature, `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` must be set.

Release: bump the version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`, commit, then

```powershell
git tag v0.2.0
git push origin v0.2.0
```

The pipeline checks, builds, signs and publishes the release. Installed apps then offer the update themselves.

## Thanks

Inspired by cmux for macOS. Icons by [Lucide](https://lucide.dev), terminal by [xterm.js](https://xtermjs.org), built with [Tauri](https://tauri.app).
