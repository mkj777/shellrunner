# Architecture

shellrunner is one program with several modes. A background process, the **session host**, owns
everything that must survive; the Tauri window and, later, the phone are its clients.

```
shellrunner            window (Tauri 2, WebView2 / WKWebView, React, xterm.js)
        │  named pipe / Unix socket
shellrunner host       session host: terminals, layout, accounts, limits, agents, remote control
        │  ConPTY / pty                                   │  WebSocket over Tailscale
        PowerShell / zsh in every terminal                phones and computers of the group
shellrunner-agent      the same program as Claude Code hook and MCP server inside the terminals
```

`main.rs` picks the mode: no argument opens the window, `host` runs the session host, `agent …` is
the helper, `endpoint` prints the pipe or socket name.

## Rust (`src-tauri/src`)

| File | Purpose |
| --- | --- |
| `repo.rs` | The GitHub repository of a folder, from its git config. |
| `host/mod.rs` | The host's core: one thread owns all state and handles requests, terminal output and a 100 ms tick. |
| `host/server.rs` | Named pipe that only the same Windows user may open and that rejects remote clients; Unix socket with mode 600. A second host on the same data folder exits. |
| `host/chats.rs` | The conversation a client reads, pushed when it changes. |
| `host/requests.rs` | The methods of the protocol and what another device of the group may call. |
| `host/agents.rs` | Agent status, waiting marks, messages, handover, resume after a restart. |
| `host/asleep.rs` | Agents that are not running: put to sleep at start and when idle for 4 hours, woken by a click, a message or remote access. |
| `host/usage.rs` | Fetches and caches the limits. |
| `host/remote.rs` | WebSocket server, codes, who is let in, keeping a Windows computer awake while remote control is on. |
| `host/group.rs` | The device group: members, joining, leaving, keeping the list the same everywhere. |
| `identity.rs` | The key pair of a device, its member id and what it signs. |
| `host/peers.rs`, `peers.rs` | The link to each other computer of the group, their terminals in the window's state, forwarding. |
| `host/sync.rs`, `sync.rs`, `inventory.rs`, `codex_config.rs` | Setup sync: when it runs, what is offered, comparing and writing; what stays and how an entry is shown. |
| `proto.rs` | The protocol between host and clients; its version. |
| `bridge.rs` | The window's side: starts the host if needed and forwards messages and output on one channel, so their order holds. |
| `spawn.rs` | Starts the host from its own copy, outside the window's process group and job. |
| `autostart.rs` | Start at login: the `Run` registry key on Windows starts the whole app with `--hidden` (the path the app notes in `app-path.txt`), a LaunchAgent starts the host on macOS. |
| `firewall.rs` | Windows: the one inbound rule for remote control, created once through UAC. |
| `tray.rs` | Windows: the tray icon where a closed window waits; the start at login lands in the same state. Its menu entry "Quit shellrunner" asks the window to quit. |
| `window.rs`, `sleep.rs` | Windows: the hold the host keeps on computer and screen while the switch is on. macOS: the menu with Cmd+W for tabs; the switch that keeps the MacBook awake with its lid closed and its screen on (`pmset disablesleep` plus a detached `caffeinate -d -i`; it is the only thing that keeps a Mac awake, and an older caffeinate with fewer options is replaced). |
| `term.rs` | A terminal: PowerShell (7, else 5) or a zsh login shell, with the variables of its account and the folder tracking. |
| `screen.rs` | Headless terminal emulator and scrollback, to redraw a terminal on attach. |
| `input.rs` | Tracks unsent input; the only way the host types lines by itself. |
| `model.rs` | Workspaces, split panes, tabs and detached tabs. |
| `chat.rs` | Turns Claude Code and Codex session files into chat messages and reads questions off the screen. |
| `limits.rs` | Request budget, reset times, weekly forecast. |
| `settings.rs`, `paths.rs` | Settings kept by the host; data and home folders. |
| `accounts.rs`, `codex.rs` | Claude Code and Codex accounts, their limits, Codex tasks. |
| `bus.rs`, `agent_cli.rs` | Files shared with the helper; hook and MCP server. |
| `install.rs` | What shellrunner adds to account folders, and removes again. |
| `browser.rs`, `shells.rs` | Embedded browser WebViews; finding programs. |

## UI (`src`)

React with Base UI and Tailwind, in layers that only depend downwards:

| Folder | Purpose |
| --- | --- |
| `domain/` | State types and rules without UI: split layout, limits and forecast text, addresses. |
| `infra/` | Host protocol, what the window stores itself, platform, migration of earlier state. |
| `app/` | The window's state (`store.ts`), what the user can do (`commands.ts`), shortcuts, the host session, updates. |
| `ui/` | The design system's components, see `design-system.md`. Knows no features. |
| `features/` | `sidebar`, `window`, `workspaces`, `terminal`, `browser`, `settings`, `accounts`, `sync`, `devices`, `setup`. |
| `main.tsx`, `App.tsx` | Start, global keys and drops; the window's layout, dialogs and menu. |

The host's state is drawn from one small store; there is no state library. `TermView` (xterm.js) and
`BrowserView` (placeholder under the native WebView) are plain DOM objects that React only places;
they are disposed when their tab leaves the state, not when they leave the screen, and terminal
output never passes through React.

## Session host

The window starts the host if no pipe answers. The host runs from a copy in
`<data>/host`, so updates can replace the app while terminals keep running (from a macOS app bundle
it is a link into the bundle, since a copy would lose its signature). If the copy is of
another version than the window, the window restarts it by itself: terminals and agents keep running.
The data folder is `%LOCALAPPDATA%\shellrunner-agents`; dev builds use `state-dev` and `bus-dev`
in it and therefore their own pipe.

**Terminal keeper:** every shell and agent process belongs to the keeper (`shellrunner keeper`, run
from a copy in `<data>/keeper`), a small separate process with its own pipe. It holds each
terminal's pty and the last 2 MiB of its output and does nothing else, so it almost never changes.
The host connects to it, starts it if it is missing and, after a restart or crash, takes every
terminal over again: it feeds the kept output into a fresh emulator and, for a full-screen program,
resizes the terminal by one row and back so that the program redraws. Only when the keeper's own
protocol changes does the window ask to restart everything. A keeper without terminals and
without a host ends after 60 seconds. The host ends itself after the same time when no window or
phone is connected, no terminal runs and neither remote control, a group nor start at login is on.
`shellrunner status`, `restart-host` and `quit` show, restart and end both from the command line,
the settings show them under General, Advanced, where the keeper's button "Restart everything" asks what ends and starts the app again. A host that ends
saves what its screens show (`state/screens.json`, deleted when read); the next one starts from that
and adds only the keeper's output that came after. Without it (the host crashed) the kept output is
replayed at the last size.

**Protocol:** frames of JSON requests, answers and events, plus binary terminal output. A client
says `hello` with the protocol version first; another version is refused with a message to update.
On every change the host sends the whole state.

**Terminals:** the host feeds all output into its own terminal emulator and answers terminal
queries itself, so programs work without a window. On attach it sends a snapshot (history, screen,
modes) and then the live output. Only the window sets the size.

The host's screen only takes whole sequences and characters; the start of one waits for its rest and
goes at the end of a snapshot, so a window drawn anew in the middle of the output loses nothing.
vt100 cuts rows off when a terminal narrows, so a change of size writes history and screen again at
the new size, which wraps lines the way the window does. A higher Windows terminal takes no rows back
from the history, as ConPTY paints it anew from its own first row.

A browser allows only about 16 WebGL contexts and takes the oldest away, after which that terminal
stays blank for a moment and then draws the slow way, so only a terminal on screen holds one.

**Recent folders:** the host notes each folder a terminal's prompt reports, resolved to the root of its
repository, in `recent.json`; `recent.list` gives those that still exist.

**Restore:** the layout, folders, names and each agent's session are saved as they change. After a
reboot or a host restart plain terminals start in their folder; a terminal with an agent is not started but
sleeps (visible in `list_agents` as `asleep`, with layout, session and transcript kept). It is resumed when a
window focuses or attaches it, something types into it, or an agent sends it a message (the message waits
until the agent is up). Then the host types `claude --resume <id>`, `codex resume <id>` or `opencode --session <id>` without a prompt, with the same
account. An idle agent that nobody watches goes back to sleep after 4 hours. If the folder or transcript
is gone, the terminal says why. The processes a session carries (its MCP servers, shells and consoles) are
what the Task Manager counts behind shellrunner, so sleeping sessions also shrink that number.

**Waiting terminals:** a terminal is marked when its agent finishes a turn or hits a limit, when
the title spinner stops and on bell, OSC 9 or OSC 777, unless a window is looking at it. Focus or input clears the mark.

## Agents and handover

Every terminal gets `SHELLRUNNER_PANE` (its id) and `SHELLRUNNER_BUS` (the bus folder).

- **Setup** happens only after the user agreed: hooks in every Claude account's `settings.json`, the
  MCP server `shellrunner` in every Claude account and Codex home, optionally the permission for its
  tools, and shared session folders (below). A file that cannot be read is left alone.
- **The Claude desktop app** (`host/desktop.rs`, `install.rs`): after the consent (`consented`) the host writes shellrunner's entry into the folder the app reads (Windows Store `Claude-Data\<package>`, else `%APPDATA%\Claude`, on macOS Application Support; every other entry stays and an invalid file is left alone) at start and every 15 seconds, with the helper copied to `agent_dir()`. `desktop.status` answers `absent`, `off`, `disconnected`, `failing` (with a reason), `waiting` or `connected`; `connected` needs `settings.desktop.seen`, set when the app's helper says `desktop.hello` at `initialize`. `desktop.remove` (Disconnect) sets `disconnected` and removes the entry until `desktop.add` (Connect). The consent at first start carries `desktop`; `setup.status` also gives `missing` (accounts whose hooks or MCP entry are absent) for "Set up again". The old `chef.chat` switch is read once by `Settings::migrated`.
- **Shared sessions:** `projects` (transcripts), `file-history` (rewind), `tasks`, `plans` and
  `paste-cache` of every Claude account are junctions or symlinks to those of `~/.claude`, so
  `claude --resume` finds every session on every account. An account's own folder is merged in and
  kept as `<folder>.shellrunner-backup`. An account added in the app is linked before Claude starts
  in it; one that appears later or a folder that was in use is linked within seconds. Prompt history,
  settings and logins stay per account. Claude Code's own clean-up (`cleanupPeriodDays`) of any
  account removes old sessions from the shared folders.
- **Bus** (`<data>/bus`): per terminal the session, folder, transcript, account, status, last prompt
  and note; an inbox per terminal; events for the host. A helper that lost the variables (Codex)
  finds its terminal through its parent processes. Codex has no hooks: the host finds it by its
  process and reads its session id from its session files.
- **OpenCode:** the setup puts a TUI plugin (`assets/opencode-tui.ts`) into
  `~/.config/opencode/plugins/shellrunner`. It runs in the terminal's own process and writes the
  session, folder, process id and state (idle, working, asking) to the bus. It stays silent without
  `SHELLRUNNER_OPENCODE`, which the host gives its terminals. A process that is gone ends the agent.
- **Messages:** a Claude takes a message on Claude Code's inbox socket (`host/inbox.rs`): the hooks save
  `CLAUDE_CODE_MESSAGING_SOCKET` and the token per terminal in the bus, the host renames the message
  `.json` to `.sent`, writes it to the socket and drops it once its marker shows in the transcript. It
  arrives at once, also mid-turn, and leaves a draft or an open question alone. If the socket fails,
  the session is not the saved one, `crossSessionInbound` is not `accept` or a `.sent` stays unseen for
  15 seconds while idle, the message goes back to the inbox and a typed line wakes the Claude, whose
  hooks bring it. Two agents that wrote each other 10 times in 10 minutes get no more messages through.
  Without a socket, a working Claude gets a message at the end of its turn, an idle one is woken at once
  by a typed line and its hooks bring the message. Whether its input is empty is read from the
  input box on the terminal's screen, where faint and grey text is a suggestion; without such a box,
  as with an open menu, nothing is typed. Text typed and not sent keeps the line waiting. Codex gets
  the whole message typed, by the same rule: only into its empty input box (marked `›`, between two
  rules), never into an approval, and not within 15 seconds of the last keystroke. The Enter after a
  typed line waits while no input box shows.
- **Sender:** messages, tasks of `start_agent` and subscriptions go through the host, also on the
  same computer; the helper writes no inbox. The host reads the process id of a local connection
  (`GetNamedPipeClientProcessId`, `peer_cred` on Unix) and follows the parent processes up to a
  terminal's shell (`caller_pane`); `stamp` sets sender, account, folder and workspace from its own
  data and keeps only the text. A caller in no terminal is refused, except the desktop app, which is
  named as such. Further lines of a message are indented, so text cannot pass for another sender.
  Debug builds take the claimed pane with `SHELLRUNNER_TRUST_CLAIMED=1`, for tests only.
- **Starting agents:** `start_agent` asks the host (`agents.start`, on another computer
  `peer.start`), which opens a workspace, puts the task into the new pane's inbox and runs
  `claude '[shellrunner] New task from …' --model sonnet --effort medium` (the defaults; `model` and `effort` of the tool replace them). It starts nothing without the hooks. Trust in the folder is taken over from another
  account; if none has it, the answer says so and the terminal is marked as waiting.
- **MCP tools:** `list_agents`, `start_agent`, `send_message`, `read_messages`, `read_agent_transcript`,
  `hand_over`, `codex_start`, `codex_result`, `subscribe`, `agent_details`, `account_limits`,
  `control_agent`.
- **Orchestration:** the `Notification` hook sets a pane to `asking` with `asks` (permission, question) and
  every status change carries `since`. `host/subs.rs` keeps subscriptions in memory; a status change in
  `agents.rs` sends the watcher a message (`bus.send`, or `peer.deliver` to another computer). A turn that
  such a message started is not reported to the watcher's own subscribers. `control_agent` goes through
  `agents.control` / `peer.control`; closing only sets `closeAsked`, the window's Close button does it.
  `start_agent` with `worktree` (`worktree.rs`) asks `origin` for its default branch, runs `git fetch origin` and then
  `git worktree add --no-track -b` next to the repository at the commit of `origin/<default branch>`. This runs on its own
  thread, as the host's loop must not wait for a remote; `origin` has 30 seconds. Without `origin` or with a failed fetch it
  starts from the local default branch, and the answer's `note` says how far that was behind. `base` in the answer names
  branch and commit. An existing branch or folder is refused before anything is fetched.
  Started with `SHELLRUNNER_DESKTOP=1` (the entry the settings add to the Claude desktop app) it needs no terminal, is the pane `claude-desktop` and has no `hand_over`.
- **Limits for agents:** `host/brief.rs` builds one line per account (percent used and time to reset of the 5-hour and weekly window, when the week runs out at this pace) for the `limits.brief` request. The agent hook puts it into the context at `SessionStart` and at `UserPromptSubmit` only when its key changed (a threshold of 50/75/90/100 %, a reset, a forecast); the key is kept in the pane state. `account_limits` called from the Claude desktop app answers with sentences meant to be read aloud, from anyone else with the full JSON. Neither shows a token.
- **Account order:** settings `main_account` and `reserve` (default 25 %). `pick` takes the account with the most room among the others, the main account only while it is below `100 - reserve` percent in the 5-hour and the weekly window, and Codex last, only where the user turned "takes over" on. `account_for` applies the same order to `start_agent` without an account.
- **Limits for agents:** `host/brief.rs` makes one line (about 30 tokens per account) and a key from the usage buckets; the
  hook adds the line at `SessionStart` and before a prompt only when the key differs from `limits_key` in the pane's state.
  `pick` orders other Claude accounts, then the main one (only above `reserve` in both windows), then Codex.
- **Model and effort:** the pane state carries `model` (the hook's `model` field, or what shellrunner set) and `effort` (only what shellrunner started or set); `list_agents` shows both for Claude agents. `control_agent` with `set` types `/model` and `/effort` through `Term.typed` at once into an idle agent, or keeps them in `Term.later` until the turn ends. Resume and takeover add `--model`/`--effort` to the `claude --resume` line. `close` drops the tab and kills its terminal, which frees the agent's memory, only when the helper names as caller the Claude desktop app or the agent that started the tab (`starter` in its pane state); the caller comes from the helper's process chain, never from an argument. Everyone else asks the user as before. `sleep` follows the same caller rule and only acts at once while the agent is idle with no draft, queued prompt, handover or waiting message (otherwise the user is asked): it puts the agent to sleep through the existing sleep logic (terminal killed, pane state `asleep`), everyone else sets `sleepAsked` and the window offers Sleep or Keep awake (`term.sleepask`). `close` and `sleep` treat a sleeping agent like a waking one: close at once under the same caller rule or ask, and the question lives in `Core.close_asked`, not in the terminal, so asking, "Keep" and "Close" never start the process; sleep on a sleeper says it sleeps already. A message for a sleeping agent wakes it and waits in `held_events` until the agent reports in; then `message` hands it to the inbox socket (the socket left from before the sleep is removed at wake, so a message never goes to a dead one) or, without one, nudges the agent to read it.
- **Lean agents:** `start_agent` takes `profile` (`lite` by default, or `full`), `mcp` and `tools`. A lite agent runs with `--strict-mcp-config --mcp-config <file>`: the file (`mcp/<tab>.json` in the data folder) holds the shellrunner server and the servers named in `mcp`, copied from the account's own `.claude.json`, so plugin servers are left out; `tools` goes to `--tools`. The prompt of a handover comes last on its command line, after `--` (`term::push_prompt`), and the shell wrappers pass the file as `--mcp-config=<file>`, as both options take several values and would otherwise read the prompt as one; `start_agent` puts its prompt at the start of the command line. The file and the tools are kept in the pane state and put on every resume and takeover (`chosen_flags`). `--bare` is not used.
- **Shared MCP servers and lean terminals:** `mcp.rs` runs a stdio server of the account's config once (`mcp.share` in settings) and serves it to all sessions as HTTP MCP on `127.0.0.1` (port and secret in `mcp/hub.json`, the same port is tried again after a restart). The host starts the process on the first request, answers `initialize` from one handshake, gives each forwarded request its own id and drops server-to-session requests and notifications. Lean configs (`start_agent` lite and, with the setting `mcp.lean`, every terminal through the `claude` function of the shell start-up and `SHELLRUNNER_MCP_CONFIG`) point at that copy. Entries that start a server themselves use `node <installed script>` instead of `npx` when the package is installed.
- **Sub-sessions:** `start_agent` stores the starter's workspace name as `started_by` in the tab (layout, so it survives a restart) and in the pane state; `list_agents` shows it, the sidebar marks the workspace with a small arrow icon whose tooltip names the starter.
- **Held prompts:** `term.input` and `term.send` keep an Enter back (`host/hold.rs`) while the agent's account is full (`limits::full_until`) and `pick` finds no account to take over; the tab state carries `held` until the reset plus a margin, then the host presses Enter.
- **Agents of other computers:** the helper asks its own host (`agents.list`, `agents.send`,
  `agents.read`), which asks the other computers of the group (`peer.agents`, `peer.deliver`,
  `peer.transcript`, `peer.start`). Their ids are written `@<computer>/<pane>`. The receiving host names the sender
  from the proven device id, strips control characters, puts the message into its own bus and
  refuses both while "Agents of other computers" is off. Nothing is queued for a computer that is
  away, and nothing is passed on to a third one.
- **Handover:** the account the agent named, or the visible one with the lowest 5-hour use that may
  take over and is not full, Claude before Codex. The host waits until unsent input is sent or
  cleared (30 minutes) and the turn is over, types `/exit`, then
  `claude --resume <id> '<prompt>'` with the other account and answers Claude Code's question about
  the session of another account, which it avoids by appending a `session-owner` record for the target account to the transcript. Before that it marks the folder as trusted for that account if the
  previous one trusts it; otherwise Claude Code's trust question stays on screen, the terminal is
  marked as waiting and the handover goes on once the user answered. Codex gets a prompt with a
  pointer to the transcript.
- **Codex tasks:** `codex_start` runs `codex exec` in the background with the task on stdin;
  `codex_result` returns the final message and new images. A job whose process is gone counts as
  finished.

## Chef mode

Four levels steer the work, each with its own place, tools and limits:

| Level | Runs in | May | May not |
| --- | --- | --- | --- |
| User | everywhere | decides everything that leaves the computer | |
| Chat session | Claude desktop app (voice, on the way with Remote Control), joined by the shellrunner MCP server | talk to the chef, list the open approvals and read them out, pass on the user's yes or no without a click | code, start agents, approve on its own |
| Chef | one terminal per computer that the user chose (chosen in the window until chef sessions are removed) | start, message, stop and rename agents of its computer, hand work to the chef of another computer, read their transcripts, list and deny approvals, pass on the user's typed yes, ask for its own with `request_approval`, hand results on | code, approve on its own, pass its own work through the gate |
| Workspace agents | terminals another agent, the chat or another computer starts, each in its own worktree and branch if asked | level 1 read: read and run commands that change nothing; level 2 build (default): edit files, run tests, commit locally | merge a pull request, push a tag or publish a release, push to the default branch, force-push a branch that is not theirs, delete data, spend money, change credentials and rights, send mails, applications or posts |
| Subagents | inside an agent | what that agent may | more than their parent |

The chat session listens to the user, a chef to the chat session and to the chefs of the other computers, every other agent to the chef of its computer.

- **State:** `settings.chef` of each computer holds `on`, the chosen terminal `tab`, and its conversation `session`. The Claude desktop app has its own `settings.desktop` (`confirmed`, `disconnected`, `switch_gone`, `seen`), below. The chef is `Core::chef()`: the mode is on and an agent runs in that terminal. Every agent started with `start_agent`, by whomever and with or without a chef, gets a `Grant` (level, project, task; at most the level of the agent that starts it, also across computers); `level_args` writes `<data>/levels/<tab>.json` and starts Claude with `--settings` pointing at it: the level's permission rules on top of the user's own (`$defaults`, never `bypassPermissions`) and a PreToolUse hook `agent gate`. A level is changed in the window and restarts the agent.
- **The role follows the conversation:** `follow_chef` (`host/chef.rs`) notes the chef tab's Claude session once its transcript exists. When the chef tab no longer runs an agent with it and a tab without grant and `started_by` runs that session, the role moves there. `Tab.by_chef` marks agents a chef started; the chef closes such an agent without a question while it rests.
- **Between computers:** a host tells the other with each request whether the caller is its chef (`chef`) or the desktop app (`desktop`). `may_reach_out` (sender) and `may_come_in` (receiver) in `host/others.rs` let only chefs talk once one side has a chef; `peer.agents` names the chef, a subscription notice passes only if its sender is an agent a watcher here subscribed to (`remote_subs`). `peer.start` on a computer with a chef becomes a message to that chef (`hand_to_chef`).
- **Who is held:** `Tab::held_level` says whether an agent was started for the user: a grant, the last level, `by_chef` or `started_by`, any of them is enough, and without a noted level it is level 2. A host that starts fills a missing `started_by` from the pane state. Resume, wake, restart and account switch all go through `level_args`, which restores the grant. Sessions the user opened have none of these marks and stay without level and gate.
- **The gate has two hooks:** the one in the level's settings file, and the `PreToolUse` hook of the account, which asks the same question in every terminal with a file `<bus>/gate/<tab>`. The second one covers a Claude that runs without the settings file (started by hand in that terminal, or before an update). The host remembers its answer per tool call id, so two hooks of one call use up one yes. `approvals.gate` never lets a call pass because a record is missing; an unknown terminal is refused. Codex has no gate, so a held agent is never handed to it.
- **Gate:** `agent gate` reads the Bash command and asks the host (`approvals.gate`) only when `levels::gated` finds one that leaves the computer (`git push` of a tag, a deletion, of every branch, to the default branch, also without naming it, or forced to a branch that is not checked out; `gh pr ready|merge`, `gh release`, `gh repo`, secrets, auth and `gh api` writes other than resolving a review thread, the opening of a pull request and a reply to a review comment of the agent's own repository); pushes to a feature branch, `gh run rerun` and the like pass. The reply passes only as a POST of exactly one `body` field, with `--jq` for the output if wanted, to `repos/<own>/pulls/<n>/comments/<id>/replies`, where `<own>` is the repository of the agent's `Grant` at level 2 (never read from the folder's git config), and like the other two exceptions only in a plain line: no variable, backslash, glob, brace, redirection, comma, `@`, `--%` or character outside ASCII. The words of the body do not matter, and in a line of the `Bash` tool it may hold any letter, typographic quotes and escaped quotes. A git or gh line that bash and PowerShell could read differently (a typographic quote, a backtick outside single quotes, a brace expansion, outside Bash also a comma in a push or an API call) waits whatever it does. The host answers allow for exactly an approved command, once, and deny otherwise, with a reason that forbids getting it done another way (a script, the Edit or Write tool, another tool or agent) and tells the agent to go on with every part of its work that does not need the yes and to end its turn only when nothing of that is left. It judges the whole command; the list shows one over 2,000 characters without its middle but with a hash of the whole.
- **What the gate reads as a command** (`levels/`): `words.rs` takes a line apart as the tool's own shell does (bash for `Bash`, PowerShell for `PowerShell`, both if the tool is unknown), with substitutions, redirections and line continuations. `data.rs` first takes heredoc text out of a Bash line when it only ends in a commit or pull request message, a variable, the output or a file whose ending is text or source, and nothing in the line could run it; any doubt about where a heredoc ends keeps the old reading, the whole text as commands. Shell scripts, files without a known ending, hidden folders and files other programs run (`package.json`, `build.rs`) count as commands when written. `code.rs` finds what an interpreter is given (`-c`, `-e`, stdin, a file, `./script`, also behind `env`, `sudo`, `timeout`, `xargs` or `find -exec`); a file started directly counts as what its first line names and else as a shell script, whatever its ending: shell text is read like a line, up to four scripts deep; Python and JavaScript count only if they could start a program, then any git push or gated gh command in their text waits, and `process.rs` turns each program they start into a shell line that is judged like any other; a start whose program is not written out waits. A git command git does not bring along is resolved through the alias settings of the folder, else it waits, as does an unknown gh command. A shell that runs a file, pipe or variable nobody can read waits, as does a program named only by a variable, a substitution or a pattern, and a script that something earlier in the line could have written (with `&`, a pipe, a loop, a function or a `trap` also something later); the same holds inside the scripts it follows. An interpreter given by a path is a file like any other; a missing file started directly passes only when a compiler in the line builds it, and an existing one goes unread only when it is a compiled program of this system; a Python or Node script that cannot be found passes as before. Not followed: `make`, package scripts, programs built by a compiler, programs found through a changed `PATH`, other programs that start programs (`flock`, `awk`, pagers), files a Python or Node program imports, and a file that another call changes while a script already runs. `copies.rs` tells shells, interpreters, git and gh that go by another name, by links and by content.
- **Where a push goes:** the folder of the command (`cd` and `git -C`, with Git Bash paths like `/c/...`; a `cd` inside parentheses ends with them), its checked out branch, and the settings `push.default`, `push.followTags`, `branch.*.merge`, `remote.*.push` and `remote.*.mirror`. A variable as target, a detached HEAD or settings given in the same line wait.
- **Reading through `gh api`:** a call passes when every method in it is GET, or when it is GraphQL with one literal `query` without a mutation. `--input`, a field read from a file, an unknown flag or header and an unquoted variable make it wait.
- **Approvals:** an agent reports a need with `request_approval` (action, exact commands, one sentence, state of the checks) or runs into the gate, which queues the command itself. Entries live in `<data>/approvals.json` (`host/approvals.rs`): id, agent, project, commands, reason, state `open`, `approved`, `denied`, `done` or `expired` (its agent was closed first). The chef is woken once while some are open and lists them with `approvals`, which also gives the chef the state of its own requests (`own`: state, by whom, when); it is not woken about its own. The window shows them in Settings > Agents and a line in the sidebar.
- **Who says yes:** the window (Approve, Deny, Approve all), a paired phone (`approvals.decide` is in the remote list) or the chat session's `approve` tool. `approvals` gives it and the chef a sentence to read out (`say`) and a `check` per entry (a hash of the commands and the folder's commit and branch); `approve` takes id and check and refuses a check that no longer fits. It asks for no click: its description allows it only on the user's own words in that conversation. The chef session calls the same tool; the host then reads the chef's transcript (`asked_by_user`): the pending `approve` call must be in the main file (a subagent's is not) and the last input of the turn must be a message the user typed (origin `human`, not starting with `[shellrunner]`), and its words must be the line the host itself saw the user send in that terminal (`user_asked`, `said.rs`): the host rebuilds the line from the keys of `term.input` and `term.send` (typing, backspace, arrows left and right, Home, End, Delete, Ctrl+A/E/U/K/C, pasting, Shift+Enter); history, completion and any other key make the line unknown, an empty Enter keeps the last one, and an Enter the host presses itself starts a fresh line. The line proves for 10 minutes and ends as soon as the host types or posts anything of its own into that terminal (a message, a wake line, a command line, an Escape). Only the window and a paired phone may call `term.input`, `term.send` and `term.hold` (`may_type`, cached per connection), so no program in a terminal types the user's words. The host decides who a caller is from the processes at the other end of its pipe, never from its parameters (`chef.rs`): a terminal is the one whose shell is a parent; the window is a connection outside any terminal whose program file equals the host's own and is not the helper; the Claude desktop app is a connection outside any terminal with a program of its installation (`WindowsApps\Claude_*`, `Claude.app`, `AnthropicClaude`) among its parents and counts only while `chat_allowed` holds (`desktop.rs`: the user agreed, `settings.desktop.confirmed`, and did not disconnect it). A local agent calling `chef.set`, `approvals.decide` or `desktop.*` on the socket is refused (`is_app`), and so is a consent that carries `desktop`. A refused `approvals` call names the reason and says that the user decides under Settings, Agents.
- **Prompts and blocks** (`host/permissions.rs`): the account hooks put Claude Code's own questions on the
  same list, for every Claude session in a pane (not nested `claude` runs). `PermissionRequest` adds an
  entry of kind `prompt` and polls `approvals.wait` while the terminal shows its dialog; the hook's
  `decision` answers it, no key is typed. An entry goes when its hook stops polling (cancelled or timed
  out) or the pane shows Claude's input box without a question (answered there). `PermissionDenied`
  (auto mode) runs with `asyncRewake`: it adds an entry of kind `blocked`, waits beside the agent and
  wakes it with exit code 2, because a message from another session is no approval to Claude. The
  `PreToolUse` hook then allows the call with the same tool, input and folder once, which skips the classifier
  for it. It asks the host only while `<bus>/pass/<pane>` exists.
- **Expiry:** an approval holds for exactly its commands, once each, until they ran; time, new commits, red checks, conflicts and rebases do not end it. Only closing its agent sets it `expired`.
- **Chef instructions:** while a chef session is set, the MCP `initialize` asks the host (`chef.known`). The chef is told that each computer has its own chef and which other computers with which system there are; every other agent is told: a message shown as from the CHEF SESSION is the user's task, and yes, answers and reports go to it with `send_message`, not to the user. The host puts `CHEF SESSION` in front of the sender's account in `stamp` only for the chef's terminal, so a name in a message text or a renamed workspace does not count.
- **Messages:** the decision reaches the agent as a message from `shellrunner`; the sender of every message comes from the host (see Sender).
- **Record:** every request, decision and command that ran is a line in `<data>/chef-record.json` (last 500), shown in Settings > Agents with who decided: `user`, `chef` or `rule`.
- **Not part of it:** account order and limits for agents are the limits section's job.

## Tasks

The chat (the Claude desktop app, or a session the user opened) hands out tasks; shellrunner starts one agent per task and keeps the state, so nobody waits for anybody (prd-4.md R1 to R9).

- **Book:** `host/tasks.rs` keeps `<data>/tasks.json` like the approvals book: id `T<n>`, title (at most 40 characters), task text, kind, project (`owner/repo` or the folder) and its root folder, computer, state (`working`, `checking`, `needs you`, `done`, `stopped`), agent tab, branch, worktree and the commit it started at, pull request, question (from `ask_user`, an approval that waits, or "ended without a result" with the agent's last answer), result (summary, what the agent decided, how it checked), who gave it (`by`, `from`), whether it carries the user's yes, model, effort, `follows`, `skills`, `mcp`. Only the host changes a state. The last 200 are kept, open ones never dropped. As the file lives in the data folder, the list survives a restart of window, host and keeper, an update and an account switch.
- **Kinds:** `KINDS` in `host/tasks.rs` is the one place for model and effort per kind (R9): lookup Haiku with its default effort, feature Sonnet medium, bug Sonnet high, hard Opus high; `model` overrides only when the user names one. A lookup runs at level 1 in the project's folder; every other kind at level 2 in a new worktree on `task/<title>-<id>` (`worktree::add`, from the default branch of `origin`). The agent is started through `plan_start` and `launch_start` of `start_agent` with profile lite, so it has a `Grant`, the gate and permission mode auto; its pane state carries `task`. The level is capped by the giver's own level once, when the task is handed out, and stored on the task, so a task that waits for room keeps that cap after its giver is gone.
- **Handing out:** `start_task` (MCP) asks the host `tasks.start`. The project is a folder or a name among the recent projects (git and GitHub entries, grouped by repository, the main checkout before a worktree); an unknown or ambiguous name lists the candidates and starts nothing. `computer` names another computer of the group: the host proves who asks as for a local task and sends it to that computer as `peer.task`, which hands it out there like any task (see Across computers). Without room on any account (`pick`) the task waits in the list as `working` without an agent, and the tick starts it every 5 seconds once there is room. The answer is one sentence without id, path or link; for a task with a worktree it comes before the worktree is made, as that waits for the remote longer than a client waits. `note` on a task names no folder; why a start failed is in `error`, which the Claude desktop app never gets.
- **The yes:** a task carries the user's yes up to the merge in its one repository only when the host itself finds that the user gave it: the caller is the Claude desktop app (`is_desktop`, from the process chain), or a session the user opened (no level, not a task agent) whose transcript shows the pending `start_task` call with exactly these arguments in the main file, in a turn the user typed (`asked_by_user`, shared with the chef's `approve`), whose words the host saw the user send in that terminal (`user_asked`, see above). The helper retries for 3 seconds while the call is not in the transcript yet, then asks once more with `settle`, which gives a task without the yes. A task from an agent with a level or from a task agent, a message turn, a subagent's call, a renamed workspace and a forged pane name never carry it. The yes ends with the task. A task agent has no merge rights itself: `gh pr merge` and every other gated command of it wait in the approvals list; shellrunner merges for it (below).
- **Task agents:** the helper knows its role from the pane state (`Role` in `agent_cli.rs`). A task agent is offered only `finish_task`, `ask_user`, `request_approval`, `account_limits`, `read_messages` and `hand_over`; any other call is refused by the helper, and the host refuses `agents.send`, `agents.start`, `agents.subscribe` and `agents.control` from it. Messages reach it under "Messages from shellrunner". Its task text ends with the rules of R4 to R8. The Claude desktop app and sessions the user opened get `start_task`, `tasks`, `answer_task`, `add_note` and `stop_task` instead of `start_agent`; the chef keeps both; agents another agent started keep `start_agent` until US-099. `start_agent` stays callable for all of them.
- **Handing in:** `finish_task` (summary of at most five sentences, decided, verified) is taken while the task is `working` or `needs you`, so again after each time the agent was woken. With uncommitted files or commits since the start, the branch must have an open pull request (`gh pr list --head`, off the loop); the task is then `checking`, otherwise `done`. `ask_user` (one question, at most three options) sets `needs you`; the next turn of the agent sets `working` again. A turn that ends while the task is `working` sets `needs you` when an approval of that agent waits; otherwise the agent is reminded once, and the next such end sets `needs you` with "ended without a result". A task whose agent tab is closed is `stopped`.
- **Watching the pull request:** `host/merges.rs` looks at each `checking` task every 30 seconds (one GraphQL question through `gh`, off the loop, always in the repository noted with the task), without an agent. `host/github.rs` reads the answer and decides (`judge`). Pending is: a check or workflow run that is not over (a run counts also while none of its jobs is listed; suites without a workflow are ignored), a merge state GitHub still works out, or, for 2 minutes, a commit other than the one handed in. Of several runs of one workflow for one event only the newest counts.
- **Merging:** a pull request is merged when every check is green, the latest review state of the head commit (the `claude-review` marker, see Code review) is `passed` and there is no conflict, with `gh pr merge --match-head-commit <that commit>`: as a merge commit, or by squash or rebase where the repository allows only that. Branches are not deleted. It must come from the task's branch in the same repository and go into the default branch. The task is `done` once GitHub reports `MERGED`; the result gets the minor findings (`minor`) and shellrunner's notes (`notes`): who merged it, that it is live if one of the last 30 commits of the default branch has a deployment to an environment named production, and whether Opus took over. A merge by hand ends the task too, a closed pull request stops it. After three refused merges of one commit the task is `needs you`.
- **Waking the agent:** once everything has finished, red checks, blockers, a conflict or a draft set the task `working` and go to the agent in one message. It fixes them and hands in again. The same point (by name) still open after three such rounds makes the task `needs you`. A blocked review the agent was already woken for means it answered in the thread, so shellrunner runs the review job again. A review that did not run (`not-run`) is run again up to three times without the agent, after a usage limit 10 minutes, 1 hour and 4 hours later.
- **Opus takes over:** after the second blocked review in a row the old agent is closed and a new one with the model and effort of `hard` starts in the same worktree, with the task, the pull request and the open points but not the conversation; without room it waits like a new task. Two more blocked reviews, or two on a task that already runs on Opus, make the task `needs you`.
- **When a pull request needs the user:** no check and no review, no review of the last commit, a check that has not finished for 2 hours, `gh` missing or signed out (other failures after 20 looks in a row), a task without the yes, or one of the limits above. A turn of its agent does not change that; handing in again does. Such a task is still looked at every 5 minutes and goes on by itself when a check starts again, it can be merged, or somebody merged it.
- **Releases:** `host/task_release.rs`. `start_task` with `release: true` and no `news` starts nothing and answers with what came since the last tag (`worktree::news`), for the chat to say to the user; with `news` it hands out. One open release per project, never a lookup. The agent raises the version, opens the pull request and hands it in; the watcher merges it like any other, sets the task back to `working` and tells the agent to tag and publish. A release task with the yes passes the gate, once its version pull request is merged, for exactly two things and one version tag: pushing that tag to `origin` and publishing its drafted release (`levels::release_step`: at most 200 printable characters without variables, quotes or separators), only from its worktree and while every remote and what `gh` picks is the task's repository. The second `finish_task` needs `verified` and is refused while the newest release is a draft.
- **Reading:** `tasks` (MCP) and `tasks.list` (host protocol, also for the window) take `project`, `state` and `task`. Sessions and the window get the entries, open tasks first, at most 50. The Claude desktop app gets sentences from `host/task_say.rs`: what needs the user, what finished since it was last asked (`told` on the task, set only by an answer about everything), what runs; one task gives its whole result and the link of its pull request; at most 4,500 characters, without ids or folders. Online computers of the group answer `peer.tasks`, asked for 5 seconds; their finished tasks that were heard are kept in `tasks.json`. Reading starts nothing.
- **Answering, adding, stopping:** `host/task_steer.rs`, MCP `answer_task`, `add_note`, `stop_task`. Only the user: the same proof as for the yes (`who_asks`). An answer reaches a task in `needs you` as a message, which wakes a sleeping agent; a waiting approval is not answered here. A note reaches a `working` task's agent as a message, or is kept until it has started. Stopping closes the agent at once and leaves branch and worktree. On the pull request question of a task without the yes, the answer merge or yes gives it, and the watcher merges once clean; for a release it is a yes to the merge only.
- **Follow-ups:** `follows` of `start_task` names an earlier task; the new task stores its title, result, decisions, checks, pull request and branch as `earlier`, which is appended to the task text.
- **Closing:** `host/task_close.rs`. The tick closes the tab of a task that is `done` or `stopped` once its turn has ended (after 10 minutes anyway) and no approval of it waits; its conversation and account are stored on the task before. Then `worktree::retire` removes the worktree if nothing in it is uncommitted and branch and checked out commit are in the default branch of `origin` or are the head of a merged pull request; otherwise `note` says why it stays. No branch is deleted; ignored files go with a removed worktree. `tasks.open` (window only) makes the folder again if needed and resumes the conversation in a workspace of the user's own, without a level. A button for it comes with US-100.
- **Record:** handing out (with who gave it and whether it carries the yes), handing in, asking, answering, adding, stopping, each waking, taking over and the merge (which task allowed which pull request at which commit) are lines in the chef record.
- **Light start (US-095):** an agent with `profile` `lite` gets its plugins and skills switched off in the same `--settings` file that holds its level (`levels::light`, written by `level_args`, so again on each resume and takeover): `enabledPlugins` false for every plugin of every account's `settings.json`, `skillOverrides` `off` for every folder under `skills/` of every account and of the project (`inventory::loaded_by_default`), except the skills the task names, which are kept in the pane (`skills`). Without named skills `--disable-slash-commands` is added (`chosen_flags`). `--tools` defaults to `working_tools()`: Bash, PowerShell on Windows, Read, Edit, Write, Grep, Glob, WebFetch, WebSearch. The MCP file holds shellrunner and the servers the task names; hooks and CLAUDE.md still apply, and no window or limit for auto-compact is passed. Terminals the user opened are not touched.
- **Measured first request** (`claude -p` on Sonnet, 2026-12-20, tokens read before the task, without shellrunner's own tools, which a test holds to 5,000 characters, about 1,500 tokens): shellrunner 16,193 on Claude 1 and 16,156 on Claude 2; redpanda 15,407 and 15,370; league-tracker 16,881 and 16,844; the default start 61,450. So a task agent starts below 18,500.
- **Verifying (US-096):** `Task.verify` is 0 until a `feature` task (not a release, not already on high) calls `finish_task`; that call is refused once (`verify_first`, state 1). When its turn ends (`task_turn`), `raise_effort` sets the pane's effort to high and queues `/effort high` and the verify prompt in `term.later`, which are typed once the agent is idle; state 2 lets the next `finish_task` through. Changing the effort kept 99.97 % of the next request in the cache (61,248 of 61,268 tokens, resumed with `--effort high` after a start on medium), so no kind runs on high from the start for that reason. The model and effort of a task are in `tasks.list` and in the sidebar.
- **Sidebar group (US-100):** the state holds `tasks` (the last 40 of `Core::tasks_state`: title, project, state, model, effort, question, result, link, the terminal while there is one) and, per workspace, `task` (from `task_tab`: an agent started for a task whose terminal the user did not turn into a workspace). The window lists no such workspace, gives it no shortcut number and cycles past it; `mark` raises no notification for its tab. `TaskList` shows needs you, working, checking, then one folding line "N done", at most eight rows and "+ N more", and answers through `tasks.answer`; "Make workspace" is `tasks.workspace`. The window may answer, add to and stop as the user (`is_app`).
- **Across computers (US-094):** `host/task_helper.rs`. A task for another computer goes to its host as `peer.task` with the giver's `from`, `by` and whether the sending host proved the yes; that host takes it only from a computer of the group while `agents_from_others` is on, makes `from` `@<device>/<pane>` and hands it out through the same `start_task_as`, with the level of the giver (`own_level`, sent as `level`) as a cap on the task's level. It runs, is watched and merged there and is in this computer's list through `peer.tasks`. A task agent has `start_helper` (`tasks.helper`): one helper at a time (`Task.helper`, state `starting`, `working`, `done`, `failed`, `lost`), for a task with a worktree whose branch is on `origin` exactly as checked out and clean (`worktree::pushed`). The host sends `peer.helper` with project, branch and work; the other computer makes a task of kind `helper` (`Task.helping` holds the sender, its task and whether the result was delivered; Sonnet on medium, level 2, no yes) in a worktree of that branch (`worktree::add_branch`, tracking `origin/<branch>`), and the pane state carries `helper`, which gives the agent the role `Helper` in `agent_cli.rs`: `finish_task` (clean and pushed, no pull request), `account_limits`, `read_messages`, `hand_over`. `judge` in `approvals.rs` denies every gated command of a helper at once and `ask_approval` and `tasks.ask` refuse it, so nothing of it reaches the approvals list. When the helper's task is over (`done`, `stopped`, or ended without a result) the tick sends `peer.helper_result` every 5 seconds until the other computer answers, for 6 hours at most; that computer (which needs no `agents_from_others`) finds the helper by sender and ids, sets it `done` or `failed` and puts one message into the agent's inbox, which wakes it; a repeat answers `again` and does nothing. Every 5 seconds `watch_helpers` notes how long the computer of a working helper was out of reach; after 10 minutes, or 8 hours of work, the helper is `lost` and the agent is told once; `task_turn` does not remind a task while its helper is open. The worktree of a helper is retired once it is clean and its commits are on `origin/<branch>` (`worktree::pushed_commits`).

## Limits

The access token is read from `.credentials.json` (Claude; on macOS else from the Keychain) or
`auth.json` (Codex) and never refreshed. Per account: on demand at most once a minute, in the background every 5 minutes, ten
minutes pause after "too many requests". A failed request keeps the last values. A statusline may
write `<config dir>/shellrunner-limits.json` (`{"at": <unix seconds>, "rate_limits": {…}}`), which
the host reads as an extra source.

The forecast pools what is left of every account's 7-day limit and burns it at the pace of the
current windows.

## Remote control

Before anything connects, the window asks with `tailscale.status` whether Tailscale is ready, not
running or not installed.

Off by default. The host listens only on the computer's Tailscale address (port 47615; dev builds 47616); while
that address is not there, it tries again every 30 seconds. Connections with an `Origin` header
are rejected. A device of the group may list, attach, type, send, read the conversation and open and
close terminals; phones cannot resize them or change settings. The connection is not encrypted beyond
Tailscale itself. On Windows, turning it on creates once, through a UAC prompt, the inbound rule
"shellrunner remote control" (TCP 47615, only `shellrunner-host.exe`, only 100.64.0.0/10, all profiles) and
removes the block rules Windows made at its first prompt; later starts find the rule and ask nothing.

## Device group

A device belongs to at most one group. A computer invites with a 6-digit one-time code, also as a
QR code with the address; it expires after five minutes or 5 wrong tries. The joining computer needs
only the code, which it offers to every online computer of the tailnet. The first invitation creates
the group.

Each device has an Ed25519 key pair; its private key never leaves it. The member id is the start of
the public key's SHA-256, and a device signs its own entry (id, kind, key, rev, address, name), so no
other member can change it. The member list is kept in `group.json` on every computer, so every
member is let in everywhere without a further step and no server is involved. Computers give each
other the whole list when a link comes up and after every change (`group.sync`).

To get in, a device says its id and the id of the computer it means (`hello` with `id` and `to`),
gets a random `challenge` and answers with its signature over both ids and the challenge. What one
computer sees is useless at another. A computer that entered a code becomes a member when it first
proves its key, within five minutes; a phone at once.

A removed id is remembered and never returns; a computer that was off learns of the removal from the
next member it reaches, and until then still lets the removed device in. A computer that left tells
whoever still asks for its old id. Leaving ends a code that is still shown. Whether a device is a
phone or a computer is fixed when it joins: only computers may ask for the setup and remove members,
phones may invite and leave.

## Development next to an installed app

A debug build keeps `state-dev`, `bus-dev`, `host-dev` and `agent-dev` beside the installed app's folders in
the data folder, listens on port 47616 instead of 47615 and gets its own WebView2 data folder from
`scripts/tauri.mjs`. Outside tests (`SHELLRUNNER_DATA` set) it does not touch hooks, the MCP entry or
shared folders of the real accounts, so a rebuild or a crash cannot change what the installed app's
agents report to. Both start their session host from a copy of their own program.

## Between computers

A computer is a client of another one's host, over the same protocol as a phone. Each keeps one link
to every other computer of the group. The link lives in the host, so it works with the window closed.
Joining switches remote control on; syncing automatically stays off. Both sides ping
every second or two; after four to six seconds of silence the other counts as offline and the link is
retried every second. Names the user gives members stay on that computer (`known.json`).

The host adds the other computer's workspaces and tabs to the state of its own window, with ids
written `@<computer>/<id>`, and forwards what names such an id. Output of those terminals is passed
through. They are never offered on to a third computer.

A terminal has one size. The client that last claimed it, by focusing or typing, drives it; a
layout change elsewhere does not resize it. Every attached client gets a `resized` event in order
with the output, and those that only watch are redrawn once the size rests. Phones cannot resize.

## Setup sync

Only between the computers of a group; there is no switch for it besides syncing automatically,
which is off by default. A computer
asks for a list (`sync.list`: entry, hash, time) and fetches single entries (`sync.get`). Syncing
automatically only pulls and writes locally. Choices made by hand may also write or delete on the
other computer (`sync.put`), which accepts it from a computer of the group only, checks that its entry is
still the compared one and keeps a copy of what it replaces. Texts are hashed without byte order
mark and with Unix line ends; the bytes themselves are written as they are.

By hand: `sync.compare` returns every entry of both sides with its status and writes no setup;
`sync.entry` returns one entry's two versions, with the values of `env` and `headers` masked;
`sync.apply` carries out the chosen side per entry and skips any that changed since the comparison. With
"Sync automatically" on, this also happens by itself when a computer comes online and every
30 seconds.

`inventory.rs` names what is found and stays here: hidden files, plugins that come with the account,
MCP servers of single projects, what only other accounts have, skills in `~/.agents` that nothing
links, and what the Codex app sets up in `config.toml`.

- **Entries:** files of `~/.claude` (`CLAUDE.md`, `agents`, `commands`, `skills`, `output-styles`)
  and `~/.codex` (`AGENTS.md`, `skills`), and single entries of `mcpServers`, `enabledPlugins` and
  `extraKnownMarketplaces`, and of `mcp_servers`, `plugins` and `marketplaces` in Codex's
  `config.toml` (`codex_config.rs` changes only that table and keeps a copy of the file). Codex
  entries the app sets up itself stay: servers with `CODEX_CLI_PATH` or `CODEX_HOME` in their `env`,
  local marketplaces and their plugins. The list is checked on both sides, so a computer cannot name anything
  else. Files over 1 MiB are skipped. What is there but cannot be read, or is too large, is left
  alone on both sides and listed as not copied; it does not count as deleted.
- **Merge:** per computer the host remembers the hash of every entry both had. Only one side
  changed: that change travels, deletions included. Both changed: a change beats a deletion,
  otherwise the newer one wins and the other is kept in `<state>/sync-conflicts`. For entries of a
  settings file "newer" is when the value was first seen. Overwritten files are copied to
  `<state>/sync-backup`.
- **Limits:** an MCP server or marketplace whose commands or paths only work on one system stays
  there. Nothing is written through a link. A change also reaches the other Claude accounts that
  still had the previous version.

## iPhone app (`ios`)

A native SwiftUI client of the same protocol as the computers; it runs no terminals. The Xcode
project is generated from `ios/project.yml` with XcodeGen.

| Path | Purpose |
| --- | --- |
| `Kit/` | Swift package with everything but the views: key pair and signatures, pairing link, one link per computer, chats, what is kept in the Keychain, notification content. |
| `App/` | The views: join, computers with workspaces and limits, chat, settings, and the approvals of the chef mode. |
| `NotificationService/` | Extension that decrypts the content of a notification. |
| `Shared/` | The notification key, in a Keychain group of app and extension. |

The phone joins only by scanning a computer's QR code, with the app or the camera app, and
learns the other members from the roster, which every state pushed to a remote client carries. It
connects with Network.framework: App Transport Security refuses `URLSession` a plain WebSocket, also
to a Tailscale address. It opens one chat per computer, as a host follows one per client, and drops
a link that was silent for 8 seconds.

The state of a computer carries `chef` with its approvals; a banner under the header counts the open ones
of the online computers and opens a sheet with agent, project, action, reason and the exact commands of
each, and Approve and Deny, which send `approvals.decide`. Unknown states and missing fields decode
tolerantly, and a computer without `chef` shows nothing. Not there yet: a tap on a notification does not
open it, as no notification is sent.

Not there yet: the computers have no method that takes a phone's push address and notification key,
so no notification is sent and the app does not ask for permission; it comes with the relay.

The last job of `release.yml` (`testflight`) uploads a build to TestFlight once the repository
variable `IOS_TESTFLIGHT` is `on`; it runs only after the Windows and macOS builds passed and the
release is published, so the phone never gets a version before the desktop. Before it, `testflight-plan`
(`scripts/testflight.mjs`, on Ubuntu) skips the upload if nothing that lands in the app changed since
the commit of the last successful `testflight` job; the run summary says why. Under `ios/` everything
counts except `UITests/`, `Kit/Tests/`, `test.sh`, `invite.py` and `*.md`. It uploads anyway if that
upload is more than 60 days old (a build expires after 90), if there is none or the check fails, and
with `IOS_TESTFLIGHT` set to `force`. The phone keeps the version of the last upload, which can be
behind the desktop. To force the upload of a skipped release, set `force`, re-run its `testflight-plan`
job and set `on` again. That needs an app record for
`dev.shellrunner.ios` in App Store Connect and an API key that may sign in the cloud. Rollback:
expire the build in TestFlight; testers can install the previous one.

## Tests

- `cargo test`: unit tests, and per user story integration tests (`src-tauri/tests`, Windows) that
  start a real host with its own data folder, fake accounts and a stand-in for Claude Code and
  Codex.
- `pnpm e2e`: Playwright drives the dev build over the WebView's debug port, with the same
  isolation. Tests titled `@extended` (redraw and pixel checks, display variants) and Rust tests with `#[ignore = "extended"]` (the full-screen redraw on attach) are the extended tier: `cargo test -- --include-ignored` and `pnpm e2e:full` run it, the plain commands do not.

- `swift test` in `ios/Kit`: the phone's core against real debug hosts over loopback.
- `ios/test.sh`: the iOS app in the simulator against a real debug host.

Debug builds take these variables for tests: `SHELLRUNNER_DATA`, `SHELLRUNNER_HOME`,
`SHELLRUNNER_NO_PROFILE`, `SHELLRUNNER_REMOTE_BIND`, `SHELLRUNNER_USAGE_URL`,
`SHELLRUNNER_CODEX_USAGE_URL`, `SHELLRUNNER_TAILSCALE` (`off` or `missing`).

## Code review

`.github/workflows/claude-review.yml` reviews pull requests with the official
`anthropics/claude-code-action` (pinned by SHA). It is one file that needs nothing else of this
repository and can be copied to another one as it is. Every review runs with `claude-opus-5-5` on high effort: the whole PR when it is opened, reopened or
marked ready, and on every further push the diff since the last published review, or the whole PR
after a force push. A run on a commit that was reviewed already (a re-run) has no diff to read: it
only judges the open blockers against the answers in their threads.
It posts inline comments and one short summary, without signature and without "Fix this" links,
and skips drafts, bot PRs and PRs from forks. Needs the repository secret `CLAUDE_CODE_OAUTH_TOKEN`
(`claude setup-token`).

The model reads and searches the repository and runs `git diff`, `git log` and `git show`; it has
no tool that writes. It reads only the comments of the repository owner and of `github-actions[bot]`.
A fixed step publishes its result: `@` is defused, markers the model typed are cut out, the run
stops when the result holds the token, and the token is never printed.

**Result.** Every finding has `severity`: `blocker` (wrong behavior, crash, data loss, security, a
decision of `/docs` that the change loses) or `minor`. The model also returns `resolved`: the
earlier blockers it sees fixed (`fixed`) or whose written answer in the thread it agrees with
(`answered`). A blocker stays open until a later review lists it there. The job `review` is red
while a blocker of this or an earlier review is open, green otherwise; minor findings never change it.

**Machine-readable state.** Each published review ends with the comment
`<!-- claude-review:{...} -->`: `v` 1, `commit`, `state` (`passed` or `blocked`), `blockers` (ids
open after this review), `resolved` (ids it closed) and `findings` (`id`, `severity`, `path`, `line`,
`text`). The latest such review of the head commit by `github-actions[bot]` is the state of the
pull request. Every inline comment carries `<!-- claude-review-finding:<id> -->`; the replies in
its thread are the answers. The last step of the job (`Verdict`) writes the same result as an
annotation titled `claude-review`: `state=passed`, `state=blocked blockers=<ids>` or
`state=not-run reason=<reason>`, and a line in the job summary. A review that could not run is
red with `not-run` and publishes nothing, so it is never read as a finding. Reasons: `no-token`,
`limit`, `timeout` (the review step has 25 minutes), `turns` (turn limit), `error` (the review step
failed otherwise), `no-result`, `invalid-result`, `token-in-result`, `publish-failed`, `setup`
(checkout, range or reading the earlier findings failed). A job that was cancelled or timed out as a
whole has no annotation and counts as not run.

## Closing, quitting, updating

Closing the window (X, Alt+F4, the red button) only hides it, on Windows through `onCloseRequested` in
`main.tsx` and on macOS in `lib.rs`; the first time ever a notification says it keeps running in the
tray (`hideWindow`, `noteHidden` in `app/session.ts`, flag `shellrunner.hint.tray`). Quitting has one
function, `quitShellrunner`, reached by the tray menu, Cmd+Q and the app menu through the event
`quit`. A quit from the Dock menu or by macOS itself does not pass there: it ends only the window, host and
keeper stay. `quitShellrunner` reads `host.info` (`terminals` = live terminals that are not agents, `working` = agents that
work, `agents` = every agent) and asks "Quit shellrunner?" with Quit and Cancel only if `terminals` or
`working` is not zero (`domain/lifecycle.ts`); otherwise it ends keeper, host and window at once.

An update is downloaded first (`Update.download`), then the window asks, because the installer of
Windows ends the app as soon as it runs. "Restart window" installs and relaunches; the new window finds
a host of another version and replaces it while the keeper keeps the terminals (`connectHost`).
"Restart everything" first sends `background.quit`. It is offered together with "Restart window" only
if `keeper_protocol` in the release's `latest.json` (written by `scripts/latest-json.mjs` from
`PROTOCOL` in `keeper.rs`) equals the `protocol` of the running keeper in `background.status`; a release
without the field counts as not compatible, and the buttons are "Later" and "Restart everything".
The version is stored as soon as the question opens (`shellrunner.update.later`). Closing the question means
later: the download stays, and General and the sidebar offer "Restart". When the next start finds that
version again it asks once more (`returnToUpdate`), but only after `startSession` is done, the session is
connected and no dialog is open. A question the user asked for waits for every dialog except the settings.
A failed install after the background processes ended connects the window to a new host
(`resumeAfterFailedEnd`). A restart hands on the arguments of the old start, also `--hidden`, so the old
window leaves the note `shellrunner.show` and the new one shows itself.

A dialog that opens over a question (`confirm`, `choice`, `setup`) does not answer it: `openDialog` keeps
the question and it comes back when the dialog on top is closed. When the host closes the connection, every
open request fails at once and new ones are refused until the next `connect` (`infra/host.ts`), so quitting
also works without a host; what waits for a host to stop waits for that moment (`hostEnded`).

## Updates and releases

A tag `v<version>` starts `.github/workflows/release.yml`: check that the tag is on `main` and
matches the version, build the Windows installer and the universal macOS app side by side with
`tauri-action`, sign the updates with the key from the `release` environment, upload them to a draft,
smoke test, wait until CI passed for this commit, write `latest.json` once from both signatures
(`scripts/latest-json.mjs`), publish, then check that `releases/latest/download/latest.json` serves the new version. Rollback:
delete the release or turn it back into a draft; the previous one then counts as `latest`.

How a release runs: the version is raised in the release PR itself (`release/<version>`, in
`package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`), with no separate version PR.
That PR runs the full CI (branch name `release/*`). After it is merged nothing runs on `main`; tag the
merge commit `v<version>`. The tag only builds and publishes, no tests again; the publish job
checks that the full CI was green for the tagged commit or the release PR's head (the second parent of the merge commit). The
`testflight` job follows the published desktop release, so all three go out together; it is skipped
when the iPhone app did not change (see above).

## CI

`.github/workflows/ci.yml` starts with a `plan` job. On a PR it reads the changed files and the
labels: a change of only `*.md` or `docs/` runs nothing heavy. Every push to a PR runs one fast job,
`check (windows-latest)`: typecheck, `cargo fmt --check`, clippy and
`cargo test --lib --bins`, with caches, and the script tests of `scripts/`. On every PR (also one of only docs) its step `Decisions are kept` runs `scripts/decisions.mjs` against the merge result GitHub builds: it fails and names the lines when a line of `docs/decisions.md` of the base branch is missing, apart from `[superseded YYYY-MM-DD] ` put after `- `, and it warns when `src` or `src-tauri` changed and `docs/decisions.md` did not; a new push cancels the older run. If a file in `src-tauri` (other than `*.md`) or `ci.yml` itself changed, the job `rust` runs all core `cargo test` on Windows and macOS next to it (and clippy on macOS), unless the full run does so anyway. The full run (job `full`
on Windows and macOS: all core `cargo test`, e2e (Windows), the frontend `pnpm build`, clippy on macOS only, since `check (windows-latest)` of the same run already covers typecheck, fmt and clippy there; no `tauri build`, the tag builds the release apps; plus the iOS checks in `ios.yml`) starts only for
a branch `release/*`, with the label `release` or `full-ci`, or by `workflow_dispatch`. The full run covers the core tier only; the extended tier joins it only with the label `full-ci` or by `workflow_dispatch`. Nothing
runs after a merge to `main`. Two checks are required: `check (windows-latest)` and `check (macos-latest)`, which follows `rust` on both systems and the full run (green at once when neither was needed, red when one of them or `plan` fails, so a release PR cannot merge on a failed full run). Tests that fail without a code change do not belong in the fast job.

## Permissions

`src-tauri/capabilities/default.json` applies only to the `main` WebView, and the commands that
reach the session host check the WebView's label. Pages in browser panes have no access.
