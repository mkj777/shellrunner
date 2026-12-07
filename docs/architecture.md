# Architecture

winmux is a Tauri 2 app: one Rust process with a WebView2 window. The UI is TypeScript without
a framework; the terminals are xterm.js.

```
Window "main" (frameless, transparent, 12 px rounding via CSS)
├── WebView "main": the UI (src/)
└── WebViews "b…": one per embedded browser pane, as children of the window
```

## Rust (`src-tauri/src`)

| File | Purpose |
| --- | --- |
| `wsl.rs` | Checks whether WSL2 is usable (`wsl -l -v`), picks the default distro (skipping docker-desktop, podman-machine, rancher-desktop) and finds the Linux home folder with its UNC path. |
| `shells.rs` | Finds Git Bash (default install locations, otherwise next to `git.exe`), PowerShell 7 (`pwsh.exe`), Windows PowerShell 5 and cmd (`%ComSpec%`); `shell_env` tells the UI what is available. |
| `pty.rs` | Terminals via ConPTY (`portable-pty`). In WSL each pane runs in its own tmux session (`tmux -L winmux new-session -A`, invisible config: no prefix, no status bar, no alternate screen, title and passthrough on), so it outlives the app; on attach the session's history is printed first, so the scrollback is back too. `pty_kill` ends the session, quitting only detaches; `tmux_sessions` lists what still runs. The shell comes from the settings (until one is chosen: WSL2, otherwise Git Bash, otherwise PowerShell 7, otherwise 5) and is saved per pane; a pane with a tmux session always comes back as WSL. Rust resolves the program paths itself. cmd reports its folder via OSC 9;9 in `PROMPT` and never starts in a UNC folder. WSL: `wsl.exe -d <distro> --exec sh -c …` changes to the folder (Windows paths via `wslpath`) and starts `bash -l`; variables reach Linux through `WSLENV`. bash reports the folder via OSC 7 (`PROMPT_COMMAND`), which also sets `CLAUDE_CONFIG_DIR` back to the workspace's account in case `~/.bashrc` overwrote it and sets a white prompt, slightly darker typed input and colorless `ls`, PowerShell via OSC 9;9; its init script (run after the profile) sets the same look: white `PS path> ` prompt, all PSReadLine token colors #a0a0a6, PowerShell 7's colored folders and table headers off, errors keep their colors. Output goes as raw bytes over a Tauri channel, process exit as the `pty-exit` event. |
| `accounts.rs` | Finds Claude accounts (`.claude`, `.claude2`, `.claude-*`) in the WSL home and the Windows home, creates the folder for a new one (`.claude-<name>`), fetches limits and reads the statusline's `winmux-limits.json`. In WSL an account gets its `CLAUDE_CONFIG_DIR` as a Linux path; if it is only logged in on Windows, via `/mnt/<drive>/…`. |
| `browser.rs` | Creates, moves, shows and closes browser WebViews. Navigation and title go back as events. |

The cleanup commands (`browser_close_all`, `pty_kill_all`) run when the UI starts and only
accept calls from the `main` WebView.

## UI (`src`)

| File | Purpose |
| --- | --- |
| `main.ts` | State (workspaces → tabs → tree of panes), rendering, keyboard shortcuts, persistence |
| `terminal.ts` | `TermView`: xterm.js plus PTY, title, notifications (bell, OSC 9, OSC 777), copy and paste, files dropped from Explorer (Tauri's drag-drop event; paths pasted in the shell's spelling, e.g. `/mnt/c/…` in WSL, quoted); hides Ubuntu's sudo notice when a shell starts |
| `browser.ts` | `BrowserView`: address bar and the placeholder the native WebView is laid over |
| `menu.ts` | Context menu in the app's design, also used as the list of select fields |
| `tooltip.ts` | Tooltips in the app's design instead of native `title` tooltips |
| `usage.ts` | Usage limit cards and the weekly forecast above them |
| `settings.ts` | Settings (font size, start folder, notifications) in localStorage |
| `update.ts` | Auto-update: checks on start and every 6 hours, notice at the bottom of the sidebar, installs on click; the settings have a "Check for updates" button that becomes "Install x.y.z" |
| `icons.ts` | Lucide icons as SVG strings |
| `styles/` | Design system, see `design-system.md` |

### Data model

- **Workspace:** name, account, pinned, tabs. The name is the custom one, else the first tab's
  name (Claude's title or folder) until a second tab opens; from then on it stays fixed, so
  switching tabs never renames the workspace.
- **Tab:** tree of panes. A leaf is a `TermView` or `BrowserView`, a node is a split
  (`row`/`col`) with a ratio.
- **Before anything asynchronous** the UI applies the saved sidebar width and renders the
  last known accounts and limits, so nothing shifts while winmux starts.
- **Saved** in `localStorage`: name, account, pinned state, tabs and the tree of panes per
  workspace, with each terminal's folder and tmux session and each browser's URL. On start
  terminals attach to their tmux session again (a new one if it ended). Dev builds run on
  another origin and tmux socket, so they never touch the installed app's state or sessions.

### Waiting terminals

Every `TermView` has an `attention` flag. It is set when Claude finishes (the braille spinner
in the window title disappears) or signals via bell, OSC 9 or OSC 777, unless the user is
looking at exactly that terminal. It is cleared on focus or input. The sidebar shows the
number of flagged terminals per workspace. If winmux is not in front, a Windows notification
is shown as well.

### Browsers above the HTML

A native WebView always sits above the HTML. `BrowserView.sync()` keeps it aligned with its
placeholder, hides it when the pane is invisible, a dialog is open or a menu covers it, and
leaves 4 px free at the window edges (rounded corners, resize handles).

### Usage limits

`fetch_usage` reads the access token from `.credentials.json` and queries
`api.anthropic.com/api/oauth/usage`, the same endpoint `/usage` in Claude Code uses.
winmux never refreshes the token itself, so it never rotates Claude Code's refresh token away.
Claude Code also passes the limits to the statusline. A statusline that writes them to
`<config dir>/winmux-limits.json` (`{"at": <unix seconds>, "rate_limits": {…}}`) feeds winmux
without any request: winmux reads that file on start, every 15 seconds and after each Claude
turn and when the window gets focus. Every 5 minutes each account is brought up to date: from
its file if fresh, otherwise from the API. The API is also asked on start and on click when the
file is missing or older than a minute, and after a turn when there is no fresh file, at most
once a minute per account; after a 429 there are no requests for ten minutes. A failed request
keeps the last values and only shows in the card's tooltip.

The account cards sit in one frame whose first line says whether the 7-day limit of all
accounts together lasts ("You will have room to spare until your reset" or "You will hit your
limit at …"):
each account burns at the pace of its current window so far (counted as at least 6 hours), the
remaining shares are pooled, and if that lasts past the first account's reset it says so.

### Accounts

Accounts come from the config folders. "Add account" creates `~/.claude-<name>` (in WSL),
opens a workspace for it and starts `claude` there with `CLAUDE_CONFIG_DIR` set; if Claude
Code is missing, the shell asks to install it first. winmux looks for the new credentials every
3 seconds until the login is done. Names and hidden accounts are winmux settings; folders are
never deleted.

## Updates and releases

A tag `v<version>` starts `.github/workflows/release.yml`: check that the tag is on `main` and
matches the version, build the NSIS installer with `tauri-action` while CI still runs, sign it
with the private key from the `release` environment (their signatures go into `latest.json`),
upload as a draft, smoke test (the app must run for 20 s), wait until CI passed for exactly this
commit (lint, typecheck and tests are not run a second time; if CI fails, the draft stays), publish, then check that
`releases/latest/download/latest.json` serves the new version. The app fetches `releases/latest/download/latest.json` and verifies
the signature against the public key in `tauri.conf.json`. Rollback: delete the release or
turn it back into a draft; the previous one then counts as `latest`.

## Permissions

`src-tauri/capabilities/default.json` applies only to the `main` WebView. Pages in browser
panes have no access to Tauri commands.
