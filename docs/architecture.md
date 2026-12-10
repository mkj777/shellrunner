# Architecture

shellrunner is a Tauri 2 app: one Rust process with a WebView2 window. The UI is TypeScript without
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
| `pty.rs` | Terminals via ConPTY (`portable-pty`). In WSL each pane runs in its own tmux session (`tmux -L shellrunner new-session -A`, invisible config: no prefix, no status bar, no alternate screen, title and passthrough on), so it outlives the app; on attach the session's history is printed first, so the scrollback is back too. `pty_kill` ends the session, quitting only detaches; `tmux_sessions` lists what still runs. The shell comes from the settings (until one is chosen: PowerShell 7, otherwise Git Bash, otherwise PowerShell 5; WSL2 only when chosen) and is saved per pane; a pane with a tmux session always comes back as WSL. Rust resolves the program paths itself. cmd reports its folder via OSC 9;9 in `PROMPT` and never starts in a UNC folder. WSL: `wsl.exe -d <distro> --exec sh -c …` changes to the folder (Windows paths via `wslpath`) and starts `bash -l`; variables reach Linux through `WSLENV`. bash reports the folder via OSC 7 (`PROMPT_COMMAND`), which also sets `CLAUDE_CONFIG_DIR` back to the workspace's account in case `~/.bashrc` overwrote it and sets a white prompt, slightly darker typed input and colorless `ls`, PowerShell via OSC 9;9. Output goes as raw bytes over a Tauri channel, process exit as the `pty-exit` event. |
| `accounts.rs` | Finds Claude accounts (`.claude`, `.claude2`, `.claude-*`) in the Windows home and then those only in the WSL home, plus the Codex accounts; creates the folder for a new one (`.claude-<name>`, `.codex-<name>`, always in the Windows home), fetches limits and reads the statusline's `shellrunner-limits.json`. In WSL a Windows account gets its `CLAUDE_CONFIG_DIR` via `/mnt/<drive>/…`, a Linux-home account as a Linux path. Every account says which home it lives in, because sessions are only shared within a home. |
| `codex.rs` | Codex accounts (`~/.codex`, `~/.codex-*` with `auth.json`), their limits (`chatgpt.com/backend-api/wham/usage` with the access token from `auth.json`, never refreshed by shellrunner) and the jobs behind `codex_start`/`codex_result`. |
| `browser.rs` | Creates, moves, shows and closes browser WebViews. Navigation and title go back as events. |
| `bus.rs` | The agent bus: files that shellrunner and its helper share. See "Agents and handover". |
| `agent_cli.rs` | Helper mode of the same exe (`shellrunner-agent.exe agent hook|mcp|install`): Claude Code hook and stdio MCP server `shellrunner`. `main.rs` branches into it before Tauri starts. |
| `install.rs` | On every start: copies the exe to the helper path, adds hook and MCP server to every Claude account and the MCP server to every Codex home, shares the `projects` folders. `shellrunner-agent.exe agent install` does the same by hand. |
| `agents.rs` | Watches the bus: passes limit, handover, message and delivered events to the UI as `agent-event` and carries out takeovers (`agents_takeover`) by typing into the pane. Removes bus files of panes that are gone on start. |

The cleanup commands (`browser_close_all`, `pty_kill_all`) run when the UI starts and only
accept calls from the `main` WebView.

## UI (`src`)

| File | Purpose |
| --- | --- |
| `main.ts` | State (workspaces → tree of panes → tabs), rendering, keyboard shortcuts, persistence |
| `terminal.ts` | `TermView`: xterm.js plus PTY, title, notifications (bell, OSC 9, OSC 777), copy and paste, files dropped from Explorer (Tauri's drag-drop event; paths pasted in the shell's spelling, e.g. `/mnt/c/…` in WSL, quoted); hides Ubuntu's sudo notice when a shell starts |
| `browser.ts` | `BrowserView`: address bar and the placeholder the native WebView is laid over |
| `menu.ts` | Context menu in the app's design, also used as the list of select fields |
| `tooltip.ts` | Tooltips in the app's design instead of native `title` tooltips |
| `agents.ts` | Handover: on a limit or handover event, picks the account that takes over (named by the agent, or the one with the most room among those allowed to take over automatically) and calls `agents_takeover` |
| `usage.ts` | Usage limit cards and the weekly forecast above them |
| `settings.ts` | Settings (font size, start folder, notifications) in localStorage |
| `update.ts` | Auto-update: checks on start and every 6 hours, notice at the bottom of the sidebar, installs on click; the settings have a "Check for updates" button that becomes "Install x.y.z" |
| `icons.ts` | Lucide icons as SVG strings |
| `styles/` | Design system, see `design-system.md` |

### Data model

- **Workspace:** name, account, pinned and a tree of panes. The name is the custom one, else the
  first pane's (Claude's title or folder) until a second tab opens or the first one closes; from
  then on it stays fixed.
- **Pane:** a leaf of the tree, a node is a split (`row`/`col`) with a ratio. Each pane has its
  own tab bar with buttons for a new terminal tab, a new browser tab and the two splits. A tab is
  a `TermView` or `BrowserView`. A pane closes with its last tab.
- **Before anything asynchronous** the UI applies the saved sidebar width and renders the
  last known accounts and limits, so nothing shifts while shellrunner starts.
- **Saved** in `localStorage`: name, account, pinned state and the tree of panes with their tabs per
  workspace, with each terminal's folder and tmux session and each browser's URL. On start
  terminals attach to their tmux session again (a new one if it ended). Dev builds run on
  another origin and tmux socket, so they never touch the installed app's state or sessions.
  State saved with workspace tabs is converted on load: the active tab keeps its splits, the
  terminals of the other tabs become tabs of the first pane.

### Waiting terminals

Every `TermView` has an `attention` flag. It is set when Claude finishes (the braille spinner
in the window title disappears) or signals via bell, OSC 9 or OSC 777, unless the user is
looking at exactly that terminal. It is cleared on focus or input. The sidebar shows the
number of flagged terminals per workspace. If shellrunner is not in front, a Windows notification
is shown as well.

### Browsers above the HTML

A native WebView always sits above the HTML. `BrowserView.sync()` keeps it aligned with its
placeholder, hides it when the pane is invisible, a dialog is open or a menu covers it, and
leaves 4 px free at the window edges (rounded corners, resize handles).

### Usage limits

`fetch_usage` reads the access token from `.credentials.json` and queries
`api.anthropic.com/api/oauth/usage`, the same endpoint `/usage` in Claude Code uses.
shellrunner never refreshes the token itself, so it never rotates Claude Code's refresh token away.
Claude Code also passes the limits to the statusline. A statusline that writes them to
`<config dir>/shellrunner-limits.json` (`{"at": <unix seconds>, "rate_limits": {…}}`) feeds shellrunner
without any request: shellrunner reads that file on start, every 15 seconds and after each Claude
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

Accounts come from the config folders. "Add account" asks for Claude Code or Codex and a name.
Claude: shellrunner creates `~/.claude-<name>` in the Windows home, opens a workspace for it and starts
`claude` there with `CLAUDE_CONFIG_DIR` set; if Claude Code is missing, a bash shell asks to install
it first. Codex: shellrunner creates `~/.codex-<name>` and runs `codex login` with `CODEX_HOME` set, in a
Windows shell. shellrunner looks for the new login every 3 seconds until it is done. Names, hidden
accounts and whether an account takes over automatically are shellrunner settings; folders are never
deleted. Codex accounts show limits and take tasks, they never run a workspace's terminals.

### Agents and handover

Every terminal gets `SHELLRUNNER_PANE` (its id; a WSL pane's tmux session name, so it stays across
restarts) and `SHELLRUNNER_BUS` (the bus folder). WSL passes both on through `WSLENV`, together with
`WSL_DISTRO_NAME` and `CLAUDE_CONFIG_DIR`, so agents in WSL take part through the same Windows
program. Only one takeover runs per pane at a time; what is typed into a pane never contains
control characters.

- **Helper**: shellrunner's own exe, copied to `%LOCALAPPDATA%\shellrunner-agents\agent\shellrunner-agent.exe` (a copy
  that is running is renamed to `*.old` and removed on a later start). Dev builds only install when
  there is no helper yet.
- **Install** (`install.rs`, on every start), for every Claude account in the Windows home and the
  WSL home: adds the hook to `settings.json` for SessionStart, UserPromptSubmit, Stop, StopFailure
  and SessionEnd (one entry per event, replaced when the path changes; other hooks stay; a file it
  cannot parse is left alone). The hook command is for bash, because Claude Code runs hooks in Git
  Bash on Windows: it uses the `/mnt/c/…` path where that exists (WSL) and the Windows path
  otherwise. Registers the MCP server `shellrunner` in the account's `.claude.json` (for the default
  account also `~/.claude.json`), only if the file exists. JSON files are written through a
  symlink, and read again if Claude Code wrote them in the meantime. Makes every account's
  `projects` folder a junction (WSL: symlink) to the default account's: the folder is first
  renamed to `projects.shellrunner-backup` (a folder in use fails here and is tried again on the next
  start), then its sessions are merged into the shared one (missing files, and newer ones that
  are not shorter). Claude sessions that already ran get the MCP server after a restart.
- **Bus** (`%LOCALAPPDATA%\shellrunner-agents\bus`, dev builds `bus-dev`): `panes/<pane>.json` (session id,
  folder, transcript, account, distro, status working/idle/limit/ended, last prompt, note),
  `inbox/<pane>/` (one file per message), `events/` (for shellrunner; older than two minutes at start
  are dropped), `live.json` (the panes shellrunner has open, written on every spawn and exit),
  `names.json` (workspace and tab of every pane, sent by the UI whenever they change),
  `pids.json` (process id of every pane's shell). A helper whose environment lost the pane
  variables (Codex starts MCP servers with a few variables only) finds its pane by walking up its
  parent processes to a shell in `pids.json`, in the app's and the dev build's bus; below
  another helper (a Codex job started by `codex_start`) it belongs to no pane. On start
  shellrunner removes pane files and inboxes untouched for three days whose pane is not open (Windows
  panes get a new id on every start).
- **Hook**: keeps the pane file current. Unread messages go into the turn as context
  (SessionStart, UserPromptSubmit) or keep the agent going (Stop blocks once with the messages).
  StopFailure with `rate_limit` writes a `limit` event; SessionEnd marks the pane `ended`. Hooks
  of a Claude started by the pane's Claude (`claude -p` from its Bash tool: two Claude processes
  between hook and pane shell) are ignored; in WSL this cannot be told.
- **WSL panes in tmux**: a session that already ran gets `SHELLRUNNER_PANE`/`SHELLRUNNER_BUS` with
  `tmux set-environment` on attach, and the shell's prompt reads them back. Shells started before
  this existed need the pane reopened.
- **Codex agents**: Codex has no hooks and starts its MCP servers only when it needs them. shellrunner
  registers its MCP server in every Codex home's `config.toml` (`[mcp_servers.shellrunner]`; the
  `env_vars` for `SHELLRUNNER_PANE` and `SHELLRUNNER_BUS` are not passed on in practice, the parent
  processes find the pane anyway). The watcher looks every 2 seconds for `codex.exe` below each
  pane's shell (`pids.json`): such a pane becomes a Codex agent (kind `codex`) unless its Claude
  is alive, and is marked `ended` once Codex is gone. The MCP server also registers the pane when
  Codex starts it. Codex jobs started with `codex_start` run without the pane variables.
- **Messages**: every message writes a `message` event (with the receiver's kind and status); the
  UI shows it at the top right of the receiving pane (sender by its workspace name) and flags the
  pane like a waiting terminal, with a Windows notification when shellrunner is not in front.
  - Claude: the message goes into the inbox and its hooks hand it over: a working agent at the
    end of its turn (Stop blocks once), an idle one at its next prompt. An idle Claude is woken
    right away: the UI types "[shellrunner] New message from …" and Enter, but only if the hooks report
    it as idle (not at its limit), no takeover runs in the pane, the input holds no draft (typed
    text without Enter or Ctrl+C after it) and the user typed nothing there since it became idle,
    and never within 15 seconds of the user's last keystroke. Right before typing, the UI checks
    the pane's state again and drops the line if the user typed in the meantime. Otherwise the
    message waits for the next prompt. Keys sent around xterm (image paste, Shift+Enter) count as
    typing; replies xterm sends by itself (focus, cursor position, device attributes) do not.
    When the hook takes the messages, a `delivered` event removes them from the pane.
  - Codex: no inbox; the UI types the whole message into its pane, with the sender's id to
    answer to, once the user has not typed there for 15 seconds and has no draft, and only if the
    bus still shows Codex running there (never into the shell after Codex quit).
- **MCP tools**: `list_agents` (open panes whose agent did not exit, in all workspaces: kind,
  workspace, tab, project = name of the git repository around the folder, folder, account,
  status, last prompt), `send_message` (to an id, a workspace name with one agent, or all),
  `read_messages`, `read_agent_transcript` (Linux paths are read through
  `\\wsl.localhost\<distro>`), `hand_over` (optional account name; writes a `handover` event; the
  takeover waits until the turn is over), `codex_start` and `codex_result`. Outside shellrunner's
  terminals only the Codex tools are listed.
- **Takeover**: the UI marks an exhausted account until its reset (30 minutes if unknown) and picks
  the account an agent named, or the visible account with the lowest 5-hour use that is not at
  100 % and allowed to take over ("Takes over" in the settings; on for Claude, off for Codex by
  default; Claude accounts come before Codex). Either way only an account in the same home as the
  agent's and not the agent's own. If the user has a draft in the pane, the takeover waits (up to
  30 minutes) until it is sent or cleared, since `/exit` would be sent along. Rust types `/exit` into the pane, waits
  for SessionEnd, then types one line in the pane's shell (bash, PowerShell or cmd syntax): change
  to the folder, set `CLAUDE_CONFIG_DIR` for the account (cleared for the default account) and run
  `claude --resume <session> '<prompt>'`. Codex instead gets `codex '<prompt>'` with `CODEX_HOME`
  and a pointer to the transcript; only in Windows shells.
- **Codex jobs**: `codex_start` runs `codex exec --skip-git-repo-check -s workspace-write -C <folder>
  -o out.md -` with the task over stdin, without a window, in `%LOCALAPPDATA%\shellrunner-agents\codex-jobs\<id>`
  (job.json with Codex's pid, out.md, log.txt). When it ends, the agent that started it gets a
  message. A job whose process is gone counts as finished even if the MCP server that started it
  had already ended. `codex_result` returns Codex's final message and the images that appeared in
  `<CODEX_HOME>/generated_images` since the start (as `/mnt/c/…` for agents in WSL).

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
