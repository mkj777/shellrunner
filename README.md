# wmux

One window for many Claude Code sessions on Windows: workspaces in the sidebar, terminals and browsers side by side, and the limits of all your Claude accounts always in view.

![wmux](docs/screenshot.png)

## Features

- Workspaces in the sidebar, named after the Claude session, with folder, pinning and a right-click menu
- Tabs and split panes with terminals (bash in WSL2) and an embedded browser; links from the terminal open right next to it
- 5-hour and 7-day limits for several Claude accounts (`~/.claude`, `~/.claude2`, …); each workspace works with its own account
- Notices when Claude is done or needs an answer: a red number on the workspace and a Windows notification
- Workspaces survive restarts, and the app updates itself

## Installation

Download the installer from [Releases](../../releases) and run it.

Requirements:

- Windows 10 (build 19041 or later) or Windows 11 with WebView2 (included in Windows 11)
- Recommended: WSL2 with a Linux distro, e.g. Ubuntu (`wsl --install` in PowerShell as administrator). Without it, wmux shows what to do on start and uses Git Bash or PowerShell until then.
- [Claude Code](https://claude.com/claude-code) installed and logged in inside WSL; for the limits, per account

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

The installer ends up in `src-tauri\target\release\bundle\nsis\wmux_<version>_x64-setup.exe`, an MSI in `bundle\msi\`. For the update signature, `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` must be set.

Release: bump the version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`, commit, then

```powershell
git tag v0.2.0
git push origin v0.2.0
```

The pipeline checks, builds, signs and publishes the release. Installed apps then offer the update themselves.

## Thanks

Inspired by cmux for macOS. Icons by [Lucide](https://lucide.dev), terminal by [xterm.js](https://xtermjs.org), built with [Tauri](https://tauri.app).
