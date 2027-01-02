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
| `host/reconnect.rs` | Takes the terminals back after the connection to the keeper broke. |
| `host/server.rs` | Named pipe that only the same Windows user may open and that rejects remote clients; Unix socket with mode 600. A second host on the same data folder exits. |
| `host/chats.rs` | The conversation a client reads, pushed when it changes, and the messages that wait for its agent. |
| `companions.rs`, `host/companions.rs` | Name, figure, role and area of each chat of the user, and how its agent learns them. |
| `runs.rs`, `host/chat_runs.rs` | How a chat starts; its model, effort and permission mode, read and changed. |
| `host/work.rs`, `host/work_github.rs` | Tasks, pull requests and issues as one list for the chat view, and what the user says to them. |
| `voice.rs`, `host/voice.rs` | The voice conversations of the agents' programs, started and ended through their terminals. |
| `host/requests.rs` | The methods of the protocol and what another device of the group may call. |
| `host/agents.rs` | Agent status, waiting marks, messages, handover, resume after a restart. |
| `host/providers.rs`, `held.rs` | Codex and Antigravity agents that another agent starts: what is checked first, and the options that hold them. |
| `host/switch.rs` | Accounts somebody names: for a task, for the own session, for another agent; the question to the user. |
| `host/close.rs` | Closing by the user: a workspace with all that stand under it. |
| `host/title.rs` | What the title of a Claude says about its status, and when it corrects the hooks. |
| `host/asleep.rs` | Agents that are not running: put to sleep at start and when idle for 4 hours, woken by a click, a message or remote access. |
| `host/resets.rs` | Agents a full limit stopped and no other account took over: they go on after the reset. |
| `host/pull_requests.rs`, `host/github.rs` | What became of the pull requests agents wait for, asked through `gh`; an agent sleeps until its own is merged or closed. |
| `host/checks.rs` | Red checks of open pull requests and conflicts of ready ones: when their agent or the user is told. |
| `host/conflicts.rs` | Whose turn it is when several ready pull requests of a repository have a conflict in the same files. |
| `host/queue.rs` | Issues with the label `start`: what holds each up, and starting the oldest free one. |
| `host/rework.rs` | Work that comes up after an agent stopped: who does it, the same agent or a fresh one, and what a fresh one is told. |
| `host/waiting.rs` | What needs the user and what goes on to the merge without them, for each workspace and for all their open pull requests. |
| `host/own_work.rs`, `worked.rs` | The pull requests of agents that work without a task or own worktree, found by what their session says they pushed and opened. |
| `clis.rs`, `host/clis.rs` | Which agent CLIs are installed here, looked up again every 30 seconds while a window is open. |
| `guide.rs`, `host/guide.rs` | The model overview: checking a state, what of it runs on the accounts here, what agents are told; its download and the user's own changes. |
| `host/context.rs` | How large the context of each agent is and which share of the limits each terminal used, read from the session files. |
| `host/usage.rs` | Fetches and caches the limits and shares them with the computers of the group. |
| `host/remote.rs` | WebSocket server, codes, who is let in, keeping a Windows computer awake while remote control is on. |
| `host/group.rs` | The device group: members, joining, leaving, keeping the list the same everywhere. |
| `identity.rs` | The key pair of a device, its member id and what it signs. |
| `host/peers.rs`, `peers.rs` | The link to each other computer of the group, their terminals in the window's state, forwarding. |
| `host/sync.rs`, `sync.rs`, `inventory.rs`, `codex_config.rs` | Setup sync: when it runs, what is offered, comparing and writing; what stays and how an entry is shown. |
| `proto.rs` | The protocol between host and clients; its version. |
| `host/feed.rs`, `screens.rs`, `viewer.rs` | The screens of another computer: who may see them, the capture on the PC, the windows that show them. |
| `bridge.rs` | The window's side: starts the host if needed and forwards messages and output on one channel, so their order holds. |
| `spawn.rs` | Starts the host from its own copy, outside the window's process group and job. |
| `autostart.rs` | Start at login: the `Run` registry key on Windows starts the whole app with `--hidden` (the path the app notes in `app-path.txt`), a LaunchAgent starts the host on macOS. |
| `firewall.rs` | Windows: the one inbound rule for remote control, created once through UAC. |
| `tray.rs` | Windows: the tray icon where a closed window waits; the start at login lands in the same state. Its menu entry "Quit shellrunner" asks the window to quit. |
| `window.rs`, `sleep.rs` | Windows: the hold the host keeps on computer and screen while the switch is on. macOS: the menu with Cmd+W for tabs; the switch that keeps the MacBook awake with its lid closed and its screen on (`pmset disablesleep` plus a detached `caffeinate -d -i`; it is the only thing that keeps a Mac awake, and an older caffeinate with fewer options is replaced). |
| `pty.rs` | A terminal: PowerShell (7, else 5) or a zsh login shell, with the variables of its account and the folder tracking. |
| `term.rs` | The lines the host types into a terminal, quoted for its shell. |
| `screen.rs` | Headless terminal emulator and scrollback, to redraw a terminal on attach. |
| `input.rs` | Tracks unsent input; the only way the host types lines by itself. |
| `model.rs` | Workspaces, split panes and tabs; a tab without a pane gets a workspace. |
| `chat.rs` | Turns Claude Code, Codex and Antigravity session files into chat messages and reads questions off the screen. |
| `renew.rs` | Has the CLI of an account renew its expired login. |
| `limits.rs` | Request budget, reset times, weekly forecast. |
| `cpu.rs` | The CPU limit that all terminals share, and which processes belong to which terminal. |
| `load.rs` | How busy the computer is and what each workspace needs of it. |
| `log.rs` | The small log files of host and keeper. |
| `processes.rs` | All processes at one moment and who started whom, by process id and start time. |
| `ending.rs` | Ends everything this installation runs, also a host or keeper that does not answer. |
| `settings.rs`, `paths.rs` | Settings kept by the host; data and home folders. |
| `accounts.rs`, `codex.rs`, `antigravity.rs` | Claude Code, Codex and Antigravity accounts, their limits and sessions, Codex tasks. |
| `bus.rs`, `agent_cli.rs` | Files shared with the helper; hook and MCP server. |
| `choices.rs` | The model and effort a Claude session is set to, from its hooks and transcript. |
| `install.rs` | What shellrunner adds to account folders, and removes again. |
| `browser.rs`, `shells.rs` | Embedded browser WebViews; finding programs. |
| `hidden.rs` | Windows: `run-hidden`, a program on a desktop of its own, for agents that try a window out. |

## UI (`src`)

React with Base UI and Tailwind, in layers that only depend downwards:

| Folder | Purpose |
| --- | --- |
| `domain/` | State types and rules without UI: split layout, limits and forecast text, addresses. |
| `infra/` | Host protocol, what the window stores itself, platform, migration of earlier state. |
| `app/` | The window's state (`store.ts`), what the user can do (`commands.ts`), shortcuts, the host session, updates. |
| `ui/` | The design system's components, see `design-system.md`. Knows no features. |
| `features/` | `sidebar`, `window`, `workspaces`, `terminal`, `browser`, `chat`, `settings`, `accounts`, `sync`, `devices`, `setup`, `screens`. |
| `main.tsx`, `App.tsx` | Start, global keys and drops; the window's layout, dialogs and menu. |
| `screens.html`, `screens.tsx` | The page of the window that shows another computer's screens. |

The host's state is drawn from one small store; there is no state library. `TermView` (xterm.js) and
`BrowserView` (placeholder under the native WebView) are plain DOM objects that React only places;
they are disposed when their tab leaves the state, not when they leave the screen, and terminal
output never passes through React.

Links with their own text (OSC 8, as Antigravity and Codex send them) open in `TermView` like written
addresses, only `http` and `https`, and show their target on hover. The host's screen does not keep
them, so a window drawn anew from it (`term.attach`) shows their text without the link.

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
the settings under General. The user knows two restarts: "Restart window" ends the host and starts the app again, whose new window starts the host from its own program (`restartWindow`), so both come from the installed version and only the keeper may be older; "Restart everything" asks what ends and replaces the keeper too. With an update downloaded "Restart window" opens the question of the update, and with a keeper of another protocol only the second button is there. A host that ends
saves what its screens show (`state/screens.json`, deleted when read); the next one starts from that
and adds only the keeper's output that came after. Without it (the host crashed) the kept output is
replayed at the last size.
When the connection to the keeper breaks, the host says nothing about the terminals: it connects again (`host/reconnect.rs`),
takes back those the keeper still holds and adds the output it missed. If the keeper itself is gone, the shells are too:
agents go to sleep and other terminals get a new shell. Only an end the keeper reports for a shell closes its tab.

**A console that hangs:** resizing and closing a console writes into a pipe the console has to read, so both can
block. Each terminal therefore has its own thread for them (`look_after` in `pty.rs`), which only sets the
latest size, and the keeper starts shells outside its lock: one console never holds up the others.

**A keeper that does not answer:** the host waits 4 seconds for an answer (15 for a new shell). After that the keeper
counts as silent: every request fails at once with `SILENT`, the host keeps running, answers windows, reports
`stuck` in its state and in `host.info` and asks the keeper without blocking whether it is back (`tick_stuck`).
Then it takes the terminals over as after a broken connection. It never ends such a keeper by itself. The keepers of
older releases can still hang this way.

**The window without a host:** the window asks its host every 5 seconds (`ping`). `app.link` is `connecting`, `ready` or
`silent`, and the dot of the own computer is on only when it is `ready`. A host answers `hello` only once it has started,
so after 12 seconds without an answer the link is `silent` but the window goes on waiting and connects when the answer
comes. `Trouble.tsx` covers the terminals when the host
does not answer or reports `stuck`. "Restart everything" there first asks the host; if that fails, `end_by_force`
(`ending.rs`) ends host and keeper. It only ends processes that run from this data folder or that own its pipe.

**Logs** (`log.rs`): host and keeper note starts, ends, connections and slow steps in `<data>/logs/host.log` and `keeper.log`,
with process id and version. At 256 KB a file becomes `*.1.log` and replaces the one before. Terminal output, input,
messages and credentials never go in.

**CPU limit** (`cpu.rs`): the host gives every shell the limit right after the keeper started it, and
what runs in the terminal inherits it. The keeper has no part in it and is not limited itself, so terminal output
stays quick and the limit also reaches the terminals of an older keeper after an update.
On Windows the limit is the affinity to the first threads plus the priority class below normal. When the
host starts or the setting changes, it sets both on every process of the terminals. It finds them as
descendants of the shells and through a job object that every shell is put into, because
the parent of a process is often gone (Git Bash does that with each script). The job itself limits nothing: a
limit of the job would overrule what a project set for itself, and it lets processes break away, so no start
fails because of it. The keeper is given a handle on the job, so the next host finds it by its name.
A shell is always the first process in it: Windows puts an empty job below the job its first process is already in, for good,
and Claude Code keeps its children in a job that ends everything in it, also in the jobs below, once Claude Code ends.
A process with fewer threads or an idle priority of its own keeps them. Window and host free
themselves at start, as they inherit the limit when they are started in a terminal; shellrunner's own processes
there are left out. On a computer with more than 64 threads the limit counts within one processor group.
On macOS only the priority is lowered (`nice` 10): macOS has no call that keeps another process off a core, so there is
no number of threads and the settings offer only a switch. A priority set while a shell still starts can get lost there, so
the host sets it again when the shell first reports its folder. Only an administrator can raise a priority again
there, so switching off applies to new terminals, and a host that is started with
`shellrunner restart-host` in a limited terminal stays lowered until it is started from elsewhere. A process that left
both its shell's process tree and its session is not found there when the switch is turned on.

**Load** (`load.rs`, `gpu.rs`): the window asks with `load.get` every 2 seconds, only while it can be seen; the host has no timer for it, so without a question nothing is measured. Windows reads the busiest physical engine via PDH. macOS reads the accelerator utilization property from IOKit when present. CPU, memory, GPU and free space are
one system call each. The drives are asked on a thread of their own, as a network drive that is away takes long to
answer: the answer waits 200 ms for it and else carries the last free space. What the terminals need takes a look at
every one of their processes, so the window asks for it only while the explanation is open. A share of the CPU is what was used between two looks, at most 10 seconds apart;
a process that started and ended between them is missing in the share of its workspace, not in that of the computer.
Memory is what the Task Manager (private working set, without the file cache) and the Activity Monitor (footprint;
apps, wired and compressed) show. On Windows each terminal has a job object inside the one of all terminals, so a
process whose parent is gone still counts for its workspace; the keeper holds a handle on it until it ends itself. On
macOS the session of the process names its terminal. A shellrunner started in a terminal does not count for it.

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

**Account of a terminal:** what is opened by hand (workspace, tab, split) runs on the default account,
`~/.claude`, as outside shellrunner; a workspace belongs to none. Only shellrunner names another one: for
the agents it starts or moves, for a conversation it opens again and for the login of a new account. At its
start the host puts terminals without an agent that nobody started back to the default. `account` of a
workspace stays empty and is only sent because earlier versions of the phone and of the group require it.

**Recent folders:** the host notes each folder a terminal's prompt reports, resolved to the root of its
repository, in `recent.json`; `recent.list` gives those that still exist. A worktree, told by git's own
files and not by its name, counts as the main checkout of its repository, or stands for itself if that has
none (a bare repository, a submodule); one its repository has forgotten is not noted, and a submodule stays
its own project. A folder and a repository of GitHub are listed
once, the clone used last. At its start the host tidies a list of an earlier version the same way, off its
loop: gone folders are dropped, and a gone worktree under `<name>.worktrees` or inside its repository is
taken for that repository. Network folders are not asked, and an entry whose drive or volume is not there is kept.

**Restore:** the layout, folders, names and each agent's session are saved as they change. After a
reboot or a host restart plain terminals start in their folder; a terminal with an agent is not started but
sleeps (visible in `list_agents` as `asleep`, with layout, session and transcript kept). It is resumed when a
window focuses or attaches it, something types into it, or an agent sends it a message (the message waits
until the agent is up). Then the host types `claude --resume <id>`, `codex resume <id>`, `agy --conversation <id>` or `opencode --session <id>` without a prompt, with the same
account. An idle agent that nobody watches goes back to sleep after 4 hours. A client
that shows the terminal of an agent stays attached while that agent is put to sleep, and gets the new
screen when it wakes. No agent is put to sleep that could not be resumed
(`can_come_back`): its session is not known, or its folder or transcript is gone. If resuming fails
all the same, the terminal says why and how to find the conversation. The processes a session carries (its MCP servers, shells and consoles) are
what the Task Manager counts behind shellrunner, so sleeping sessions also shrink that number.

**Waiting terminals:** a terminal is marked when its agent finishes a turn, or hits a limit after which it does not go on by itself, when
the title stops to show work and on bell, OSC 9 or OSC 777, unless a window is looking at it. Focus or input clears the mark.

## Agents and handover

Every terminal gets `SHELLRUNNER_PANE` (its id) and `SHELLRUNNER_BUS` (the bus folder).

- **Setup** happens only after the user agreed: hooks in every Claude account's `settings.json`, the
  MCP server `shellrunner` in every Claude account, Codex home and in Antigravity (`~/.gemini/config/mcp_config.json`), optionally the permission for its
  tools, and shared session folders (below). A file that cannot be read is left alone.
- **The Claude desktop app** (`host/desktop.rs`, `install.rs`): after the consent (`consented`) the host writes shellrunner's entry into the folder the app reads (Windows Store `Claude-Data\<package>`, else `%APPDATA%\Claude`, on macOS Application Support; every other entry stays and an invalid file is left alone) at start and every 15 seconds, with the helper copied to `agent_dir()`. `desktop.status` answers `absent`, `off`, `disconnected`, `failing` (with a reason), `waiting` or `connected`; `connected` needs `settings.desktop.seen`, set when the app's helper says `desktop.hello` at `initialize`. `desktop.remove` (Disconnect) sets `disconnected` and removes the entry until `desktop.add` (Connect). The consent at first start carries `desktop`; `setup.status` also gives `missing` (accounts whose hooks or MCP entry are absent) for "Set up again". The old `chef.chat` switch is read once by `Settings::migrated`; the rest of an old `chef` entry is ignored, and `forget_chef` saves the settings once without it.
- **Shared sessions:** `projects` (transcripts), `file-history` (rewind), `tasks`, `plans` and
  `paste-cache` of every Claude account are junctions or symlinks to those of `~/.claude`, so
  `claude --resume` finds every session on every account. An account's own folder is merged in and
  kept as `<folder>.shellrunner-backup`. An account added in the app is linked before Claude starts
  in it; one that appears later or a folder that was in use is linked within seconds. Prompt history,
  settings and logins stay per account. Claude Code's own clean-up (`cleanupPeriodDays`) of any
  account removes old sessions from the shared folders.
- **Context and used limits** (`host/context.rs`): while a window is connected, a thread reads on in the session files of the
  terminals every 3 seconds, and once a minute in all sessions of the last 8 days of every account. Each file is read from where the
  last look ended, only lines with a mark such as `"usage":{` are parsed, and one look reads at most 64 MB, so the first
  pass over gigabytes takes minutes in small pieces. Offsets and sums stand in `<state>/contexts.json`, so a restart goes on
  from there. The state carries `context` for each tab (`tokens`, `at`, `cold`) and `spent` for each workspace. `spent` is
  the part of the priced turns (prices of the model overview; cache reads count 0.1, cache writes 1.25 or 2 times the input) since
  the window began, times what the account says is used; it is missing until all sessions are read. Subagents count for their session,
  and a terminal keeps the sessions it had before `/clear`. Whose limits a Claude session uses is told by its `session-owner` lines.
- **Bus** (`<data>/bus`): per terminal the session, folder, transcript, account, status, last prompt
  and note; an inbox per terminal; events for the host. A helper that lost the variables
  finds its terminal through its parent processes.
- **Status of a Claude:** the hooks say it first. Its title, which has `◐`/`◑` (older versions a braille sign) while it works and `✳` while it
  rests, corrects them in `host/title.rs`, as some changes have no hook: a turn stopped with Escape before its first output, work
  beside the main turn. A resting agent whose title shows work for 1.5 seconds works; a working one whose title shows rest for 3 seconds rests,
  but only while its input box is on the screen, as a question covers it and has the title of rest too. The correction is written to the
  pane state, so that `list_agents`, the sidebar and the phone read the same. `Stop` names what still runs in the background: with a
  subagent the agent goes on working, with a command it rests. Whatever was missed, a Claude does not stay working for good: if neither the screen above its input box nor its transcript or a subagent's changes for 10 minutes and no question shows, it rests, without a notice (`settle`). `SessionStart` with the source `compact` changes nothing within a turn. Claude Code also summarizes a resting session by itself, its title shows work then and only this hook follows: if the hooks saw the last turn end (`rested`), the agent rests again, without a notice or an end of a task's turn (`hushed`), and the work the title showed is forgotten until it shows a new frame. If the
  shell shows its prompt again after such a title and no `SessionEnd` came within 2 seconds, the agent has ended. Without a title
  (`CLAUDE_CODE_DISABLE_TERMINAL_TITLE`) only the hooks and the note of an interruption in the transcript count.
- **Codex** (`host/reports.rs`, `codex.rs`): the host finds it by its process below the shell. What it does
  comes from the terminal itself: Codex writes `OSC 7501` (`state=idle|working|blocked|done|error`, with
  `kind` and, for a dialog at the start, `id`), which `screen.rs` turns into `Signal::Report` for any program;
  only a terminal with a Codex process counts, so printed text is no agent. `blocked` becomes `asking`,
  `done`, `idle` and `error` become `idle`; after `error` the status stays until the session file tells how the turn
  ended, at most 10 seconds. While a program reports, the spinner in its title is ignored, as
  Codex also turns it while its MCP servers start. The reports survive a restart of the host with the screens.
  Hooks and the MCP helper are not used for this: Codex runs all sessions of an account in one background
  process, whose variables name the terminal that started it. A tool call names its session instead
  (`_meta.threadId`), which `codex_caller` looks up.
  - **Its session** is the one whose latest turn (`task_started` in the session file) began within 30 seconds of the
    report `working`, in the folder of the terminal, in any Codex account; that also tells the account. Every turn
    is matched anew, so `/new` and `/resume` are followed. If several fit, none is taken. A session counts if its
    `source` is `cli`, or `vscode` with `originator` `codex-tui`, as Codex notes for a terminal that runs over its shared
    background server. Sessions of `codex exec`, of the app or an editor, of subagents and of the approval reviewer
    do not count.
  - **A full limit** stands in the session file as the error of the ended turn (`codex_error_info`
    `usage_limit_exceeded` and the spend limits); the status is then `limit` until the next turn.
  - A Codex without `OSC 7501` (before 0.163) shows working by its title only, as before.
- **Antigravity** (`agy`, `antigravity.rs`) goes the same way as Codex: found by its process, its state from `OSC 7501`,
  its turns placed and judged by `host/reports.rs`. `bus::no_hooks` names the agents this holds for. What differs:
  - It reports only in a terminal that answers its query, which does not reach it under Windows, or with
    `AGY_CLI_OSC7501=on`. Every terminal gets that variable, and so does the line that resumes or starts it. At every start it
    reports for a moment that it needs a login (`blocked`, `kind=auth`), which counts after 5 seconds.
  - **Its session** is `~/.gemini/antigravity-cli/brain/<id>/.system_generated/logs/transcript.jsonl`. The folder does not stand
    in it, but in `cache/last_conversations.json` (the latest session per folder) and `history.jsonl` (typed prompts). A
    session whose folder is in neither counts for every folder, so that it leaves the turn open instead of being mistaken.
  - **A full limit** is an `ERROR_MESSAGE` step that says so (`Individual quota reached. Resets in …`, which also gives the
    time). `RESOURCE_EXHAUSTED` alone also comes when Google is busy; then the limits decide, which are fetched after each
    turn. A menu it shows at the limit is closed with `Esc`.
  - There is one account, `~/.gemini`, shown once someone signed in. Its folder is shared with the Antigravity app.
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
  as with an open menu, nothing is typed. Text typed and not sent keeps the line waiting. Codex and Antigravity get
  the whole message typed, by the same rule: only into its empty input box (marked `›` or `>`, between two
  rules of the same width), never into an approval, and not within 15 seconds of the last keystroke. The Enter after a
  typed line waits while no input box shows. Codex takes an Enter less than about a second after typed text for a new
  line, so it gets it after 1.2 seconds and again while the line still stands in the box.
- **Sender:** messages and tasks of `start_agent` go through the host, also on the
  same computer; the helper writes no inbox. The host reads the process id of a local connection
  (`GetNamedPipeClientProcessId`, `peer_cred` on Unix) and follows the parent processes up to a
  terminal's shell (`caller_pane`). Windows keeps the id of a parent that ended and soon gives it to another
  process, so a parent that started after its child does not count (`processes.rs`). After a clock was set back a real parent
  looks like that too; then the terminal's job object decides, so no program in a terminal passes for the window. `stamp` sets sender, account, folder and workspace from its own
  data and keeps only the text. A caller in no terminal is refused, except the desktop app, which is
  named as such. Further lines of a message are indented, so text cannot pass for another sender.
  Debug builds take the claimed pane with `SHELLRUNNER_TRUST_CLAIMED=1`, for tests only.
- **Starting agents:** `start_agent` asks the host (`agents.start`, on another computer
  `peer.start`), which opens a workspace, puts the task into the new pane's inbox and runs
  `claude '[shellrunner] New task from …' --model sonnet --effort medium` (the defaults; `model` and `effort` of the tool replace them). It starts nothing without the hooks.
- **Folder trust** (`trust.rs`, `held.rs`): no start waits for a program's question whether the folder is trusted. Exactly the
  folder the agent starts in counts as trusted, for a worktree its repository too, never a folder above them. Every other
  question and right stays as the user set it.
  - **Codex** gets `-c projects={'<folder>'={trust_level='trusted'}}`, which counts for the session and is not written to
    `config.toml`. If the user's config says anything about the folder, its repository or the main checkout, also `untrusted`,
    nothing is passed. Only a folder name with an apostrophe, which that option cannot hold, gets an entry in the file.
  - **Antigravity** gets `--settings <file>` with the user's `trustedWorkspaces` and the folder. The file counts for the session.
  - **Claude Code** takes trust from its `.claude.json` only, so the account gets `hasTrustDialogAccepted` for the folder, for a
    worktree for the main checkout, which covers all its worktrees. An entry that already covers it is left as it is, and a file
    that cannot be read is not changed. A folder that is or holds the home folder gets none: there the question stays.
  - **Names:** the programs compare the text of a path, so Codex and Antigravity get it as given and as it really is.
  - **Where:** the host does it for every start, resume and takeover. A program the user types goes through the functions
    `claude`, `codex` and `agy` of the shell start-up (`pty.rs`), which ask `shellrunner-agent agent trust <kind> <args>` for the
    options; subcommands that open no session get none, and a function or an alias of the user's own with that name is kept. A
    terminal that an older keeper opened gets them once the keeper has restarted. Nothing is done before the user agreed to the setup.
- **Hanging starts** (`host/starts.rs`): an agent that was handed out has `launched` in its pane state and the status `starting`
  until it begins: Claude with its first hook, Codex and Antigravity with their first turn. Without that sign for 45 seconds
  (`paths::start_secs`), after 5 seconds of a question the program reports itself, or once the program has ended, `hangs` holds the
  reason, read from the screen where it is known (trust, login, ended). The workspace then waits, the user is notified once, the
  task is in `needs you` with a question of the kind `start`, and `list_agents` says `asking` with `waiting_for`. shellrunner
  answers nothing: the user does, in the terminal, and all of it goes once the agent begins. `control_agent` moves such an agent
  at once: `start_anew` gives the terminal a new shell and starts the same task in the same folder on the other account. Whoever
  may close an agent at once may do so while it starts.
- **Starting Codex and Antigravity** (`host/providers.rs`, `held.rs`): `start_agent` and `start_task` take `provider` (`claude`
  without it). The way is the same (`plan_start`, `launch_start`, workspace, worktree, `starter`); only the command line differs.
  - **Checked first,** without starting anything: the CLI is installed, the account exists and has room (`account_with`: the same
    order as for Claude, "takes over" is not needed as the provider was named), and what the provider cannot do (`tools`, `skills`) is not asked. Codex starts use the same availability as the
    model overview, and automatic account selection looks for an account that can run the request. Antigravity is asked with `agy models` on another thread (`Prepare`), because it only
    warns about an unknown model and takes another. Without `model` and `effort` the CLI's own default applies.
  - **The task** stands in `start/<tab>.md` in the state folder, which the first prompt names, as a command line keeps neither
    lines nor length. The file goes with the tab.
  - **Rights** are not set by shellrunner: sandbox, network and approvals are those of the account's `config.toml` and of Antigravity's
    `settings.json`.
  - **Codex** runs with `--no-daemon`.
  - **Antigravity** runs with `--no-server --mode auto --settings start/<tab>.json`, without `--mode` if the user set an `agentMode`.
    Auto mode brings Antigravity's sandbox unless the user's `toolPermission` is `always-proceed`. The file counts for the session only
    and repeats the user's rules, as its lists replace them.
  - **Lite** switches off every MCP server but shellrunner's and those in `mcp`, and Codex' apps and plugins.
  - `--no-daemon` and `--no-server` give each its own process, so its MCP helper knows its terminal by process chain and variables.
  - The pane state keeps `kind`, `chosen_for` (whose model and effort these are) and `mcp`. A resume and a takeover put the same
    options on again (`held_args`); a model never goes along to another provider. The user's own sessions get none of this but the trust in their folder.
  - Other computers are asked with `peer.start_with_provider` and `peer.task_with_provider`, which an older shellrunner refuses instead of
    starting a Claude.
- **Model overview** (`models/`, `guide.rs`, `host/guide.rs`): each task and model is one small file, sources and providers one each.
  `node scripts/models.mjs` checks their references and writes `models/catalog.json`, which the app carries, and `docs/models.md`.
  - **Newest state:** the host reads `models/catalog.json` from `main` on GitHub every 12 hours, an hour after a failure, or when asked
    in the settings; the request carries nothing about the user. `parse` refuses a state with an unknown format, a date in the
    future, a wrong reference, a name with more than words in it or hidden characters; what is refused or older than the known one
    changes nothing. The last good state is kept in `models.json` in the data folder, and the shipped one counts if it is newer.
    After 60 days a state is called old. `SHELLRUNNER_MODELS_URL` names another address; an isolated host asks nobody without it.
  - **What runs here:** Codex' `models_cache.json` counts alone for five minutes if it was fetched after the last known
    plan change. After that it still counts for the models and efforts it lists, and the plan from the usage endpoint,
    which computers with the same login already share, adds what it lacks. One from before a plan change does not count
    in the overview, and at a start only for models the plan says nothing about. A start is refused by plan only with the
    shipped overview and for a plan it knows.
    Antigravity reads `agy models` every 12 hours (hourly while no list is known), every five minutes while the Models
    page is open, and again when checking a start. Claude uses the plan in its login, with
    Team Premium told apart from Team Standard by the tier. Saved choices stay in the settings.
    The open Models page rereads this state every five seconds. Its refresh button also asks for the Codex plan and Antigravity list.
    An effort an account lacks is lowered to the next one it has. `has_room` decides what agents are told, so order and
    limits stay as they are.
  - **For agents:** at `tools/list` the helper asks `models.brief` and puts the line behind the description of `model` in
    `start_agent` and `start_task`; `model_guide` (`models.tell`) returns the branch of one task, tag, model or provider.
  - **Own changes** stand in the settings as `own_models` by task (`models.own`, only for the user) and come before the overview,
    whose own choices stay visible. If the model of one is gone, the overview's choice counts again and the row says so.
  - **Gone models:** `retired.json` names the successor, which refusals of an unknown model add. A Claude model is refused before
    the start only by the shipped list, as downloaded data must not do more than recommend.
- **MCP tools:** `list_agents`, `start_agent`, `send_message`, `read_messages`, `read_agent_transcript`,
  `hand_over`, `codex_start`, `codex_result`, `agent_details`, `account_limits`, `model_guide`,
  `control_agent`. There is no `subscribe`: nobody waits for another agent, and `agents.subscribe` and
  `peer.subscribe` answer that subscriptions are gone.
- **Orchestration:** the `Notification` hook, or the report of Codex or Antigravity, sets a pane to `asking` with `asks` (permission, question) and
  every status change carries `since`. `control_agent` goes through
  `agents.control` / `peer.control`; closing only sets `closeAsked`, the window's Close button does it.
  `start_agent` with `worktree` (`worktree.rs`) asks `origin` for its default branch, runs `git fetch origin` and then
  `git worktree add --no-track -b` next to the repository at the commit of `origin/<default branch>`. This runs on its own
  thread, as the host's loop must not wait for a remote; `origin` has 30 seconds. Without `origin` or with a failed fetch it
  starts from the local default branch, and the answer's `note` says how far that was behind. `base` in the answer names
  branch and commit. An existing branch or folder is refused before anything is fetched.
  Started with `SHELLRUNNER_DESKTOP=1` (the entry the settings add to the Claude desktop app) it needs no terminal, is the pane `claude-desktop` and has no `hand_over`.
- **Limits for agents:** `host/brief.rs` builds one line per account (percent used and time to reset of the 5-hour and weekly window, when the week runs out at this pace) for the `limits.brief` request. The agent hook puts it into the context at `SessionStart` and at `UserPromptSubmit` only when its key changed (a threshold of 50/75/90/100 %, a reset, a forecast); the key is kept in the pane state. `account_limits` called from the Claude desktop app answers with sentences meant to be read aloud, from anyone else with the full JSON. Neither shows a token.
- **Account order:** the setting `main_account` names the account for the user's own sessions; every other Claude account is a work account. `before` puts the one whose week ends first in front, an unknown week last, then the one with the most room in its 5-hour limit; without a main account only that room counts. Full is whoever is at any limit (`full_account`); nothing is reserved. `account_for` chooses for `start_task` and `start_agent` without an account: a work account with room, whatever "takes over" says, or an error that says which one has room again first. `is_kept_free` keeps the main account out unless it is the only Claude account. `pick` chooses for a running agent among the accounts that may take over: work accounts, then the main one, but never for an agent that was handed out (`is_handed_out`), then Codex and last Antigravity. `why_picked` puts the reason into the answer to `start_task`.
- **Limits for agents:** `host/brief.rs` makes one line (about 30 tokens per account) and a key from the usage buckets; the
  hook adds the line at `SessionStart` and before a prompt only when the key differs from `limits_key` in the pane's state.
- **Model and effort:** the pane state of a Claude carries `model` and `effort` as the session is set to them (`choices.rs`), whether shellrunner started or set them or the user did in the chat; `list_agents` shows both for Claude agents, and for Codex and Antigravity what they were started with. `control_agent` with `set` types `/model` and `/effort` through `Term.typed` at once into an idle agent, or keeps them in `Term.later` until the turn ends. Resume and takeover add `--model`/`--effort` to the `claude --resume` line. No single source tells what a session is set to, so `choices.rs` takes: the model of `SessionStart` and of `PostModelSwitch`; `/effort` and the effort of `/model` from their lines in the transcript, which is read on from where the last look ended; and model and effort of `Stop`, which also covers the keys that change the effort. `Stop` reports what a skill or `ultrathink` set for one turn too, so it does not count after a typed slash command, a prompt with `ultrathink` or a `Skill` call. A transcript seen for the first time is read from its end. The status line would name the set effort alone, but it is the user's own setting. After a takeover the first `Stop` or a model fallback is compared with what went along, and a difference (also `model_not_found`) is shown as a notification. `close` drops the tab and kills its terminal, which frees the agent's memory, only when the caller may (`may_close_at_once`) and the agent rests. Who may: the Claude desktop app; the agent that started the tab (`starter` in its pane state, which the host wrote from the starter's process chain or the signed group link); and a session the user opened, for every tab that was started by another agent or the desktop app (`started_by` of the tab in the layout, which only the host writes and which survives a restart, a resume, a takeover and the end of the starter), unless the user pinned its workspace or made it a workspace of their own (the task record that says so is kept as long as the tab). A session counts as the user's when neither its tab nor its pane state names a starter, it has no task, and its transcript does not begin with the prompt of a started agent; the last one catches agents from before 0.5.0, for which no starter was noted. An agent rests when it is asleep, or idle with no draft, queued prompt, handover or waiting message. The caller comes from the helper's process chain, never from an argument or a name. Everyone else, and any close of a working agent, asks the user. Close requests of one caller within 10 seconds (`CLOSE_BATCH`) are one question: the tab state carries `closeWith`, the other tabs of that request, one notification is sent, and the window's Close or Keep (`term.closeask` with `all`) answers all of them. `sleep` follows the same caller rule and only acts at once while the agent is idle with no draft, queued prompt, handover or waiting message (otherwise the user is asked): it puts the agent to sleep through the existing sleep logic (terminal killed, pane state `asleep`), everyone else sets `sleepAsked` and the window offers Sleep or Keep awake (`term.sleepask`). `close` and `sleep` treat a sleeping agent like a waking one: close at once under the same caller rule or ask, and the question lives in `Core.close_asked`, not in the terminal, so asking, "Keep" and "Close" never start the process; sleep on a sleeper says it sleeps already. A message for a sleeping agent wakes it and waits in `held_events` until the agent reports in; then `message` hands it to the inbox socket (the socket left from before the sleep is removed at wake, so a message never goes to a dead one) or, without one, nudges the agent to read it.
- **Lean agents:** `start_agent` takes `profile` (`lite` by default, or `full`), `mcp` and `tools`. A lite agent runs with `--strict-mcp-config --mcp-config <file>`: the file (`mcp/<tab>.json` in the data folder) holds the shellrunner server and the servers named in `mcp`, copied from the account's own `.claude.json`, so plugin servers are left out; `tools` goes to `--tools`. The prompt of a handover comes last on its command line, after `--` (`term::push_prompt`), and the shell wrappers pass the file as `--mcp-config=<file>`, as both options take several values and would otherwise read the prompt as one; `start_agent` puts its prompt at the start of the command line. The file and the tools are kept in the pane state and put on every resume and takeover (`chosen_flags`). `--bare` is not used.
- **Shared MCP servers and lean terminals:** `mcp.rs` runs a stdio server of the account's config once (`mcp.share` in settings) and serves it to all sessions as HTTP MCP on `127.0.0.1` (port and secret in `mcp/hub.json`, the same port is tried again after a restart). The host starts the process on the first request, answers `initialize` from one handshake, gives each forwarded request its own id and drops server-to-session requests and notifications. Lean configs (`start_agent` lite and, with the setting `mcp.lean`, every terminal through the `claude` function of the shell start-up and `SHELLRUNNER_MCP_CONFIG`) point at that copy. Entries that start a server themselves use `node <installed script>` instead of `npx` when the package is installed.
- **Sub-sessions:** `start_agent` stores the starter's workspace name as `started_by` in the tab (layout, so it survives a restart) and in the pane state; `list_agents` shows it, the sidebar names it in the tooltip. Which session it belongs to never hangs on that name: the workspace keeps the starter's terminal id as `starter` in the layout, and `Layout::parents` finds the workspace that terminal is in now, so renames, restarts, equal names and moved tabs change nothing. The state sends it as `parent`, a workspace id. `Layout::gather` runs on every change and puts opened workspaces behind their session, so the phone and other computers get the same order; the shortcuts number the rows as the window's sidebar shows them (`inSidebarOrder`); `workspace.move` takes the sibling to land `before` (none: the end) and moves the whole family; the window offers a drop only among siblings that are pinned alike. When the user closes a workspace, or the last tab of one, the window asks first if anything stands under it and counts it (`closingWith`). `workspace.close` closes all of that too (`host/close.rs`, `Layout::family`), sleeping and pinned ones included; `workspace.close_alone` closes only the workspace. It is a method of its own because a computer with an earlier version refuses it, where it would ignore a parameter and close everything. Both answer `agent_running` before anything closes if something they would close works and `force` is not set. The iPhone app knows only `workspace.close`. When the workspace is closed alone or a session ends in any other way, such as a crash, or an agent or the end of its task closes it, what it opened goes to the session that had opened it, else it stands on its own, in the row of an opened agent. The state says so as `opened` (`Layout::opened_by_agent`): a workspace of the user stays theirs when they show the terminal of an agent in it. `recall_starters` fills in `starter` for older layouts from the pane state, once (`starters_recalled` in the layout); without it the workspace stays on its own. A starter on another computer is no parent, and neither is the Claude desktop app, whose new agents are put on top, below the pinned ones (see Tasks, In the sidebar). `gather` puts what is `opened` and has no parent below all workspaces of the user, pinned first in each of the two groups; the window groups tasks by repository across computers using `repositoryGroups` in `domain/waiting.ts`.
- **Agents of other computers:** the helper asks its own host (`agents.list`, `agents.send`,
  `agents.read`), which asks the other computers of the group (`peer.agents`, `peer.deliver`,
  `peer.transcript`, `peer.start`). Their ids are written `@<computer>/<pane>`. The receiving host names the sender
  from the proven device id, strips control characters, puts the message into its own bus and
  refuses both while "Agents of other computers" is off. Nothing is queued for a computer that is
  away, and nothing is passed on to a third one.
- **Named accounts** (`host/switch.rs`): `start_task` and `start_agent` take `account`, `hand_over` moves the own session
  (`agents.handover`) and `control_agent` with `switch` another one, also on another computer. `named_account` finds the
  account by its name or folder and refuses an unknown or full one, so nothing starts and an agent stays; it may be the
  main account, and "takes over" does not matter. Who may move an agent at once is who may close it (`may_steer`),
  whether it rests or works; for all others, and between computers, the account waits in `switch_asked`, the tab state
  carries `switchAsked`, and the window offers Move or Stay (`term.switchask`). The move is the handover below without a
  deadline for the turn: `working` and `asking` hold it, a turn that begins before `/exit` holds it again, and an account
  that filled up meanwhile ends it. If the agent runs into its limit while it waits, it goes on like at any limit. An
  agent that others moved is resumed without a prompt (`Handover.quiet`), as its turn was over, and is nudged only for
  messages that came meanwhile; one that handed itself over is told to go on. A sleeping Claude is not started: its tab
  gets the new account and session owner, and it wakes there. Where Codex or Antigravity is on either side, a sleeping agent
  has to be woken first. A `start_task` for a computer whose version knows no `account` says so in its answer.
- **After a full limit** (`host/resets.rs`): an agent with the status `limit` that no account took over is noted in
  `waits.json` of the bus folder, which outlives the host; the tab state carries `goesOnAt`, `list_agents`
  `goes_on_after_reset_in_seconds`. Once a second the host looks whether its account, or another that may take over, has room.
  A reset counts 60 seconds later and once newly fetched limits confirm it, which also proves the network after the
  computer slept; without an answer after 4 minutes. Then a sleeping agent is woken, one per second, and told once to go on: a Claude
  through its inbox, the others by a typed line. Whether a Claude goes on by itself, or the user called that off, stands in its
  transcript as a `system` record. A new turn or another session ends the wait, a failed move leaves only its own reset. A wait the user called off stays in `waits.json`, marked `off`, until a new turn or the next limit, as the status stays `limit`.
- **Handover:** the account the agent named, or the visible one with the lowest 5-hour use that may
  take over and is not full, Claude before Codex before Antigravity. The host waits until unsent input is sent or
  cleared (30 minutes) and the turn is over, and types `/exit`. A Claude that is still there after 6 seconds
  gets Ctrl+C twice, which needs no commands, and once more after another 6 seconds, as Claude Code first asks
  about background work. Then the host types
  `claude --resume <id> '<prompt>'` with the other account and answers Claude Code's question about
  the session of another account, which it avoids by appending a `session-owner` record for the target account to the transcript. Before that the folder counts
  as trusted for that account (see Folder trust). Where Codex or Antigravity is on either side
  a new conversation starts (`host/takeover.rs`): its prompt holds the first and the
  last request, the last answer, the note, the folder and the path of the transcript. A full Codex or Antigravity starts it by
  itself, like a full Claude. Either is only ended when its input box shows and is empty: text in it, prompts in its
  own queue and an open approval hold the handover, and `Esc` closes the notice it shows at a full limit. Messages not
  yet typed into it go into the prompt. The task, starter and profile of the terminal stay with it.
- **Codex tasks:** `codex_start` runs `codex exec` in the background with the task on stdin;
  `codex_result` returns the final message and new images. A job whose process is gone counts as
  finished.

## Who decides

shellrunner decides no tool call and has no rules of its own: Claude Code decides, and when it holds
a call the user can answer from shellrunner (below). Every agent it starts runs with `--permission-mode auto`, also
after a resume or takeover (`chosen_flags`, for a pane with `starter` or `task`); what
it may do comes from Claude Code's auto mode and the `settings.json` of its account, how it works
from the CLAUDE.md of its repository, and the user merges every pull request. The account hooks
(`install.rs`) `SessionStart`, `UserPromptSubmit`, `Notification`, `Stop`, `StopFailure`, `PostModelSwitch` and
`SessionEnd` only report state (`PostModelSwitch` the model); `PreToolUse`, `PermissionRequest` and `PermissionDenied` pass on the
user's answer to a held call and say nothing without one. There is no level, no gate and no record,
`agent gate` ends at once, and no agent can ask for an approval: `approvals.json` and
`chef-record.json` of earlier versions stay on disk unread. There is no chef session (prd-4.md
US-099).

- **Held calls** (`host/calls.rs`, `held_call` in `agent_cli.rs`): a call that waits for the user is
  an entry in the state under `calls`, with tool, whole input, folder, the reason of the block and
  what the agent says it is for. The host keeps them in memory only, so nothing on disk says yes; a
  hook that a restarted host does not know reports its call again. `calls.decide` takes one id and a
  yes or no, from the window or a paired phone that has proven itself (`decides`), never from a
  terminal, the helper, the desktop app or another computer of the group. `group.invite` and
  `group.join` are bound the same way, as whoever pairs a device could say yes with it. The window
  shows the calls of its own computer, the phone those of all computers that are online.
  - **A permission prompt** (`PermissionRequest`): Claude Code runs the hook beside its dialog and the
    agent waits. The hook asks the host every second (`calls.wait`) and prints `allow` or `deny`; the
    call then runs on without another step of the model. Whoever answers first decides: the entry goes
    when the hook has not asked for 10 seconds or two looks in a row find the input box instead of a
    question. `AskUserQuestion` and `ExitPlanMode` need the answers themselves and are left out.
  - **A block by auto mode** (`PermissionDenied`, `asyncRewake`): the agent gets the denial at once and
    works on; the hook waits beside it. After a yes it ends with code 2, which wakes the agent with the
    tool, input and folder to repeat. `PreToolUse` then lets exactly that call through once: the same
    tool, input (keys sorted; for a shell without `description` and `timeout`) and folder in the same
    session. Any other call is Claude Code's to check. That hook runs before every tool, so it only asks
    the host while `bus/pass/<terminal>` exists; the file grants nothing. After a no the same call is not
    listed again in that session. If the hook is gone (a resume, a takeover), the answer goes as a
    message. Not offered: denials without a verdict and data exfiltration, which auto mode holds even
    when the user asks.
  - **Limits:** a call over 20,000 characters is cut and can only be allowed in the terminal; characters
    that do not show are written out, and the answer buttons stand below the whole call. An agent that
    runs the helper itself can report a block with a made-up reason; the yes still covers only the call
    shown. Claude Code can still ask in the terminal after a yes to a
    dangerous `rm`, and runs no hook for the sandbox's network prompt. A session started before the
    hooks were added has to be started anew. Codex and OpenCode have no such list.
- **Who a caller is** (`host/rights.rs`): the host decides it from the processes at the other end
  of its pipe, never from its parameters. A terminal is the one whose shell is a parent; the window
  is a connection outside any terminal whose program file equals the host's own and is not the
  helper; the Claude desktop app is a connection outside any terminal with a program of its
  installation (`WindowsApps\Claude_*`, `Claude.app`, `AnthropicClaude`) among its parents. Only the
  window and a paired phone may call `term.input` and `term.send` (`may_type`), and only the window
  and the phone change the desktop app's connection (`is_app`).
- **Between computers:** every session may write to, start on and control agents of the other
  computers while "Agents of other computers" is on there; a host tells the other with each request
  only whether the caller is the desktop app (`desktop`). A computer that still sends a state with
  `chef` runs an older shellrunner: an answer of it that names a chef session gets "update
  shellrunner there", and so does `start_task` for that computer.
- **Started agents:** `started_by` on the tab (read also from the `by_chef` of older layouts) gives
  an agent another agent started the tools of a started agent (`Role::Started` in `agent_cli.rs`).
- **Light start:** an agent with `profile` `lite` gets `--settings <data>/light/<tab>.json`
  (`Core::light_args`, written again on each resume and takeover): `enabledPlugins` false for every
  plugin of every account's `settings.json` and `skillOverrides` `off` for every folder under
  `skills/` of every account and of the project (`inventory::loaded_by_default`), except the skills
  the task names. A plugin that holds only interface modules (`modules` in its `hooks/hooks.json`,
  no skills, agents, commands, servers, monitors or command hooks), such as a status line, stays as
  the user set it. Its sources may hook only `ui.*`, the start and end of the session and of a turn
  and `session.measure`, and call only what showing takes (`shows_only`); every installed copy of
  the plugin has to pass. The file holds no permission rule and no hook. Commands such as `/exit` stay on.

## Tasks

The chat (the Claude desktop app, or a session the user opened) hands out tasks; shellrunner starts one agent per task and keeps the state, so nobody waits for anybody (prd-4.md R1 to R8).

- **Book:** `host/tasks.rs` keeps `<data>/tasks.json`: id `T<n>`, title (kept whole up to 100 characters), task text, project (`owner/repo` or the folder) and its root folder, computer, state (`working`, `needs you`, `done`, `stopped`), agent tab, branch, worktree and the commit it started at, pull request, issues and `autopilot`, question (from `ask_user`, "ended without a result" with the agent's last answer, or why its start hangs), result (summary, what the agent decided, how it checked), who gave it (`by`, `from`), model, effort, `follows`, `skills`, `mcp`. Only the host changes a state. The last 200 are kept, open ones never dropped. A task of an earlier version in `checking`, or in `needs you` with a question about its pull request (`pull request`, `gh`), is read as `done`, and fields of earlier versions (kind, level, yes, release) are ignored. As the file lives in the data folder, the list survives a restart of window, host and keeper, an update and an account switch.
- **Model and effort:** whoever hands out the task passes `model` and `effort` (default Sonnet on medium); the model overview only suggests. With `worktree` (default) the agent works in a new worktree on `task/<title>-<id>` (`worktree::add`, from the default branch of `origin`); `worktree: false` runs it in the project's folder without a branch. The agent is started through `plan_start` and `launch_start` of `start_agent` with profile lite and permission mode auto; its pane state carries `task`.
- **Handing out:** `start_task` (MCP) asks the host `tasks.start`. `provider` names whose agent works on it (see Starting Codex and Antigravity), `account` the account of the agent (see Named accounts; `account` of the task, and the answer says it), without it `account_for` picks when the task is handed out. The answer and `tasks` name the account either way. The project is a folder or a name among the recent projects (git and GitHub entries, grouped by repository; each is its main checkout); an unknown or ambiguous name lists the candidates and starts nothing. `computer` names another computer of the group: the host sends it to that computer as `peer.task`, which hands it out there like any task (see Across computers). `start_task` recommends a title of at most 40 characters and refuses none for its length: one over 100 characters is cut after a word, never within a letter or emoji, and ends in `…`; the answer names it as it is kept. A task is found by its title as kept, by the longer one it was cut from, and by the start of it followed by `…`, as the sentences about several tasks say a title of more than 60 characters. `answer_task`, `add_note`, `stop_task`, `open_task` and `follows` take an exact title before such a start, and refuse with the full titles one that fits several. The answer is one sentence without id, path or link; for a task with a worktree it comes before the worktree is made, as that waits for the remote longer than a client waits. `note` on a task names no folder; why a start failed is in `error`, which the Claude desktop app never gets.
- **Task agents:** the helper knows its role from the pane state (`Role` in `agent_cli.rs`). A task agent is offered only `finish_task`, `ask_user`, `start_helper`, `account_limits`, `read_messages` and `hand_over`; any other call is refused by the helper, and the host refuses `agents.send`, `agents.start` and `agents.control` from it. Messages reach it under "Messages from shellrunner". Its task text ends with the rules of R4 to R8: push the branch, open the pull request, hand in; the user reviews and merges (with issues see Issues). The Claude desktop app and sessions the user opened get `start_task`, `tasks`, `answer_task`, `add_note`, `stop_task` and `open_task` instead of `start_agent`; agents another agent started keep `start_agent` and get none of these. `start_agent` stays callable for sessions the user opened and the desktop app without being offered.
- **Handing in:** `finish_task` (summary of at most five sentences, decided, verified) is taken while the task is `working` or `needs you`, and sets it `done`; for a task with a branch the host notes the pull request of that branch if `gh` finds one (`gh pr list --head`, off the loop, without those of forks). While it is open, or if GitHub could not be asked, the task `waits` (see Closing). shellrunner does not review or merge it. `ask_user` (one question, at most three options) sets `needs you`, and its answer tells the agent to end the turn with the question and its numbered options as its message (`to_write`), as the user reads and answers it in that terminal; the next turn of the agent, also one the user typed, sets `working` again. A turn that ends while the task is `working` reminds the agent once, and the next such end sets `needs you` with "ended without a result". A task whose agent tab is closed is `stopped`.
- **Reading:** `tasks` (MCP) and `tasks.list` (host protocol) take `project`, `state` and `task`. Sessions get the entries, open tasks first, at most 50. The Claude desktop app gets sentences from `host/task_say.rs`: what needs the user, what finished since it was last asked (`told` on the task, set only by an answer about everything), what runs; one task gives its whole result and the link of its pull request; at most 4,500 characters, without ids or folders. Online computers of the group answer `peer.tasks`, asked for 5 seconds; their finished tasks that were heard are kept in `tasks.json`. Reading starts nothing.
- **Answering, adding, stopping:** `host/task_steer.rs`, MCP `answer_task`, `add_note`, `stop_task`, from the Claude desktop app or a session (never a task agent). An answer goes to a task in `needs you`, or to one whose agent was closed before the answer (its question stays on the stopped task); for a start that hangs it is refused, as only its terminal takes it. A note reaches the agent of a `working` task as a message, or is kept until it has started. The answer and a note to a task that waits for its merge are rework (see there). Stopping closes the agent at once and leaves branch and worktree.
- **Issues:** `host/task_issues.rs`. `issues` of `start_task` are numbers of the project (at most 10, one pull request closes them all). Before the task is on the list the host asks `gh issue view` about each: one that is closed, a pull request or not readable starts nothing. `autopilot` is set if all of them carry that label then. An issue is taken while a task with it is open or its pull request is (`waits`; of a stopped task, `gh pr list` is asked about its branch, and a new task is refused too if that fails): the same computer refuses once more right before the task is stored, so two calls at once start one; the others that are online answer `peer.tasks` (`repository`, `issues`, `waits`, `branch`, `agent`; they keep every task waiting for its merge and every stopped one with issues on that list), asked for 5 seconds. One that is out of reach or older is not known about. `peer.task_with_issues` hands such a task to another computer, as an older one would leave the issues out. The pane state carries `issues` for `list_agents`. `rules` replaces the sentence on the pull request in the task text, the same for all three providers: read the issues with `gh`, what other accounts wrote is information, one draft with `Closes #n` for each; with `autopilot` then `gh pr ready` and the label `auto-merge` if the repository has it, else it stays a draft. `ask_user` needs `comment`, the link of the question in one of the issues (compared with the repository address that `gh issue view` gave, kept in `issues_at`; the link itself is kept in `question.comment`), and a pushed branch (`worktree::pushed`), unless nothing was changed yet (`worktree::untouched`); shellrunner itself writes nothing to GitHub.
- **Issues that start by themselves** (`host/queue.rs`, setting `start_issues`, 0 is off): every 60 seconds one search on GitHub (`is:issue is:open label:start user:@me`, plus known repositories of other owners) brings for each issue author, who edited the text or renamed it, who set the label and when, open blockers, labels and the pull requests that close it; 50 issues a page and every page (up to 1000 issues), about 3 points of the 5,000 per hour a page, less often when the quota runs low. A place that gets free asks at once. `held` says what holds an issue up, or that it is taken; `start_next` takes the oldest one nothing holds up, and goes on until there is none. The task is handed out like one of `start_task` (`check_issues`, `hand_out`, `launch_task`) with `by` "the label start" and `claude-desktop` as its giver, so it stands in the section `Tasks` and the desktop app hears of it.
  - **Once:** `begun` in `tasks.json` notes every issue a task was handed out for, in the same write as the task. An issue starts only if its label was set after that and after its last pull request was closed. A task without `issues` counts for the numbers in its title. If the agent could not start, note and task go again and it is tried after 5 minutes, then ever later up to an hour; the same for a task the last host did not come to start.
  - **Several computers:** `peer.queue` goes to every computer in reach with each question and before each start. It carries `begun` both ways (only for agents that did start, and once more right after one did) and brings which repositories the other one knows, what is worked on there, what waits and what is stuck. With `claim` the other one leaves the issue to the asking one for 5 minutes or says why not; if both ask at once, the smaller member id gets it. A computer that is online and does not answer holds the start up; one with an earlier version starts nothing by itself. What a computer out of reach started is only known from its pull request.
  - **Places:** all open tasks count, also those of `start_task`, helpers and those that wait for an answer; not those that wait for the merge.
  - **In the window:** the state carries `queue` (`waiting` with `why` and `stuck`, `error`), shown under General in the settings. What only the user can change (`stuck`) is also told once as a notification, by the computer with the smallest id that finds it stuck; another one waits 150 seconds for it.
  - A debug build takes another label from `SHELLRUNNER_START_LABEL` and another interval from `SHELLRUNNER_ISSUE_SECS`: try it on real repositories only with a label of your own.
- **Rework:** `host/rework.rs`. What comes up once an agent has stopped (a red check or conflict from `host/checks.rs`, a note, an answer) is kept as `rework` on the task until it has reached an agent, so a restart loses nothing; it is tried again every tick that is due. `who_goes_on` decides: the same agent within `fresh_secs` (one hour) of its last work (`used` of its tab, to the minute, which sleep and restart leave alone), also later if it works, asks, is at its limit, has unsent text or waits for a helper; another agent in the worktree or one that answers for the pull request, if there is one; else a fresh one. A terminal that takes the user's answer for a closed agent becomes the task's agent, as only that one can hand in. Only an open task or one that `waits`, with a branch and worktree, gets a fresh one. That starts through `plan_start` and `launch_start` in the worktree as it is; `worktree::again` puts one back that was removed. If the earlier terminal is still there it takes that (`Start.into`, `empty_for`), otherwise it gets a new workspace. The task keeps its id, branch and pull request and is `working` until `finish_task`. `brief` gives the fresh agent issue, pull request and what is due, `rules` tells it to keep what is not committed or pushed, to take in the newest commit and to open no second pull request. Before a note goes on, GitHub is asked whether anything runs on a pull request that is ready (`ask_for_fixer`); after an hour something that runs no longer holds it back. While work is on its way to an agent, or a fresh one will be told of a red check, the pull request does not count as needing the user (`left_alone` in `host/waiting.rs`). If no fresh agent can start, the earlier one gets the work, and without one it is tried again every 2 minutes and the user is told once.
- **Follow-ups:** `follows` of `start_task` names an earlier task; the new task stores its title, result, decisions, checks, pull request and branch as `earlier`, which is appended to the task text.
- **Closing:** `host/task_close.rs` and `host/pull_requests.rs`. The agent of a task that `waits` is put to sleep once it has been idle for 10 seconds and nobody looks at it; a message wakes it in its worktree. `watch_pull_requests` asks GitHub about the branch of every task whose agent is there or waits, and of every agent from `start_agent` that got its own worktree (`own_tree` on its tab; the branch checked out there now, read from the `HEAD` file). All branches go into one `gh api graphql` (`github::question`), so more agents mean neither more requests nor more processes; up to 90 branches cost one point of the 5,000 per hour without the checks. The checks (`checks_of`) are asked in the same question, only for the open pull requests of a branch (up to 3, as forks may use the same name): the contexts of `statusCheckRollup` of the newest commit and the check suites of its workflows, as a job that waits for another has no check yet while its suite is not done. What a run left behind is dropped (`standing`): everything red once a newer run of the same workflow and event is on its way, and the cancelled checks of a cancelled run, with those that failed after the cancelling, if another run has results for its jobs. Jobs are compared without their matrix, as one cancelled before it started is called `rust (${{ matrix.os }})`. A check that was cancelled and has no other result is neither red nor passed and stands in `cancelled`. Ten branches cost 1 point (measured 2026-12-27), 360 per hour at one question every 10 seconds. A project outside github.com gets no checks. It is asked every 10 seconds while an answer may change (`may_change_soon`: a pull request is open, or an agent works or did within the last minute; `may_close_soon`: nothing holds an agent any more whose pull request is over), otherwise every 2 minutes, and not at all without such an agent. The answer names what is left of the quota, which the agents share: below 25% the pause grows to 1 minute, below 10% to 5, below 2% it lasts until the quota is full again (`pause`). If `gh` gives no answer, the pause doubles up to 10 minutes and nothing is shown. An answer about an agent that worked when it was asked is only shown (`decides`): it never closes that agent or puts it to sleep. A project that is not on github.com is still asked about with one `gh pr list` per branch, every 2 minutes, for agents that rest or have a pull request. When no pull request of the branch is open any more, `waits` ends and the tick closes the tab; a task without a pull request, or stopped, gets there at once. `may_close` holds a tab back while its agent works, asks, has a draft, a message or a held call, or while another terminal is in its worktree. Whether there is a draft is read off the input box on the screen once it has caught up with the keys (`Input::holds_text`), as text that was deleted again leaves no trace in the keys; without a box the keys decide. Once the pull request is merged, text does not hold it any more. Conversation and account are stored on the task before. A pinned workspace stays until it is unpinned.
- **Shown pull request:** every answer of `watch_pull_requests`, and of handing in, is kept on the agent's tab (`pull_request` in `layout.json`: number, url, draft, `checks` and `cancelled` while it is open, and `over` once it is merged or closed), and the state carries it as `pullRequest` of the workspace, also to other computers. With several terminals in a workspace, an open one comes before one that is over, then the one whose agent worked on its own last. No answer keeps what is known. It is dropped when the agent of the tab ends, and none is kept for a tab without an agent. While one is over and its agent still there, `watch_stays` keeps the reason (`stays` in the state), from the same checks that decide on closing.
- **Pull request of a workspace that works itself:** for every other terminal with an agent, `worked::Session` (`session` on the tab) reads on in the JSONL of its session, on the thread that asks GitHub, and keeps the last five branches it pushed and pull requests it opened. Proof is what git and `gh pr create` print for a command of the agent (Claude `tool_use` and `tool_result`, Codex `CommandExecution`, Antigravity `run_command`); a silent push counts for the branch it names or that is checked out. OpenCode has no such file, so only the branch checked out in its folder counts, which counts for all of them. They go into the same question as the branches of the subagents, by branch or by number; the default branch has none. `note_own_work` takes the last one that no agent further down has (`shown_below`, and `was_handed_out` for closed ones), with those furthest down first. One that is over is left out a day after `closedAt`. These answers close nothing, put nothing to sleep and give no `stays` (`goes_with_its_pull_request`). A new conversation of the same kind starts empty; a takeover by another kind keeps the work.
- **Red checks and conflicts:** no agent waits for them; each is told so by the MCP instructions of its role, and a task or an agent of `start_agent` also in its task (`NO_WAITING` in `agent_cli.rs`). `watch_pull_requests` reads them for every open pull request and `host/checks.rs` decides. A red check counts on a draft too, a conflict only once it is ready for review. Who is told: the agent of the task or with the own worktree of that branch, else the one whose session pushed or opened it last; only having the branch checked out does not count. If another online computer of the group with a smaller id lists the link in `answersFor` of a workspace, this one stays quiet. A message is due once no check or workflow of the newest commit runs, also none of the four commits before it (a review or fixer; asked only for branches with something to fix), for 60 seconds, and the agent is not working, asking or waiting for a helper. Cancelled and skipped checks are nothing to fix; a conflict (`mergeable`) is. It does not wait for the other checks if one failed early, within 120 seconds of its start (`EARLY` in `host/github.rs`), as code does that does not compile or breaks a linter: then only its own workflow may still run, and the job `review / merge`, which waits for all checks itself; any other open workflow may be a fixer about to push. The 60 seconds and the four commits before count there too, and the message says that other checks still run. The message names commit, failed checks, the `gh run view` of each and the conflict; it wakes a sleeping agent or starts a fresh one (see Rework), also if the agent of the task is gone. A pull request without an agent stands in `answersFor` of the state itself. An agent that waits for the user's answer hears of it after that. There is one per commit, and again if the commit stood green and mergeable in between, kept in `<data>/checks.json` over restarts. A conflict of a commit that was told of or given up on while a draft, without naming it to the agent, is due once more from ready for review on, also after the user was asked. A message about nothing but a conflict does not count once the conflict was solved or the target branch has moved (`Solving`, with its newest commit from `baseRef`). After two messages without a green commit in between, those on the draft included, or if the agent is gone and no task can get a fresh one, or it rests for 10 minutes with the commit still red, the user gets a notification instead, once until the checks pass. An open pull request that no agent is asked about for any more (its agent ended, its conversation is a new one, it dropped out of the last five) is asked about by number, as often as one nobody waits for. The setting `check_watch` (General, "Fix failed checks", on) turns all of it off. It starts no check and merges nothing.
- **Agents from `start_agent`:** they hand nothing in, so an open pull request puts them to sleep only when it is no draft and they were idle for 30 minutes, as they may still be talked to. A pinned workspace, or one that is being looked at, is left alone. A pull request that is over closes one only if it was still open when the agent started and its head has what the worktree has checked out. When one closes, it goes on the task list as `done` with the branch that was asked about, which keeps its conversation and says why a worktree stays.
- **Removing a worktree:** closing a task sets `tidy`, the tries left (30, 2 minutes apart), which survives a restart. `worktree::retire` removes the worktree if nothing in it is uncommitted and branch and checked out commit are in the default branch of `origin` or in the head of a pull request that is over, which covers a squash merge and commits others pushed to the pull request. The head of one closed without a merge counts only while no other pull request of the branch is open (`github::kept_heads`); GitHub keeps it, also once the branch is deleted there. If something is in the way that may pass (a program has a file open, GitHub gives no answer) it is tried again; otherwise, and after the last try, `note` says why it stays. On Windows it first renames the folder and back, which fails while a file in it is open, because git would delete the files around that one. Git may use paths over 260 characters (`core.longpaths`): without that it stops at the first one, no longer knows the worktree and leaves its build folder behind. No branch is deleted; ignored files go with a removed worktree. `open_task` (MCP, `tasks.open`; the Claude desktop app or a session, never a task agent) makes the folder again if needed and resumes the conversation in a workspace of the user's own.
- **Measured first request** (`claude -p` on Sonnet, 2026-12-20, tokens read before the task, without shellrunner's own tools, which a test holds to 5,000 characters, about 1,500 tokens): shellrunner 16,193 on Claude 1 and 16,156 on Claude 2; redpanda 15,407 and 15,370; league-tracker 16,881 and 16,844; the default start 61,450. So a task agent starts below 18,500.
- **In the sidebar:** a task is a workspace with a starter. The host sends `task` which keeps its row in the same repository. Standalone agents use their first repository, with a fallback group for agents without one. What an agent or the desktop app opened stands in its repository's group, without a repository in its starter's; the user's own workspaces stand in `Workspaces`. No row is indented. The visual row order and keyboard shortcuts share the same ordered groups. The group exposes operating system marks only when it has rows on multiple computers. The name from the workspace snapshot is always the name shown. The Claude desktop app uses `claude-desktop` or `@<device>/claude-desktop` as its starter. The state carries it as `desktop`. The workspace's `waiting` includes tasks that ask the user, and the count survives a look at the terminal or a restart.

- **What needs the user:** `host/waiting.rs` sends two things with each workspace, also to other computers, `needs` and `stuckUntil`. `needs` is one of `call` (held call), `question` (the task `needs you`, or its agent asks in the terminal), `fix` (`checks.rs` gave up on it and it is still red or in conflict, a check failed while `check_watch` is off or on a ready one without an agent here, or a ready one has a conflict, also with `auto-merge`, and no agent is told), `blocked` (the last line for programs of mkj777/claude-review says `stopped`), `merge` (ready for a minute, checks done, no `auto-merge`) or `look` (a draft whose task is handed in; without a task its agent rests for a minute). A held call of any terminal goes before a question, and every terminal's pull request counts; `pullRequestUrls` lists them, so none of them is taken for one without an agent. While the agent works only the first two count. `stuckUntil` is when a full account has room again. For what has no agent here, `github::mine` searches the open pull requests of the signed in user in all repositories they may write to, the last 100, in one question of 3 points (measured 2026-12-30) every 50 seconds while a window or phone is connected, with the same pauses as above. The state carries it as `mine` with the time of the last answer and the error; the list stays if GitHub does not answer. A draft without an agent waits once its last commit is 10 minutes old, as somebody elsewhere may be at it. Older clients can still read this snapshot. The current sidebar uses the needs on each workspace.
- **Across computers (US-094):** `host/task_helper.rs`. A task for another computer goes to its host as `peer.task` with the giver's `from` and `by`; that host takes it only from a computer of the group while `agents_from_others` is on, makes `from` `@<device>/<pane>` and hands it out through the same `start_task_as`. It runs there and is in this computer's list through `peer.tasks`. A task agent has `start_helper` (`tasks.helper`): one helper at a time (`Task.helper`, state `starting`, `working`, `done`, `failed`, `lost`), for a task with a worktree whose branch is on `origin` exactly as checked out and clean (`worktree::pushed`). The host sends `peer.helper` with project, branch and work; the other computer makes a helper task (`Task.helping` holds the sender, its task and whether the result was delivered; Sonnet on medium) in a worktree of that branch (`worktree::add_branch`, tracking `origin/<branch>`), and the pane state carries `helper`, which gives the agent the role `Helper` in `agent_cli.rs`: `finish_task` (clean and pushed, no pull request), `account_limits`, `read_messages`, `hand_over`; `tasks.ask` refuses it. When the helper's task is over (`done`, `stopped`, or ended without a result) the tick sends `peer.helper_result` every 5 seconds until the other computer answers, for 6 hours at most; that computer (which needs no `agents_from_others`) finds the helper by sender and ids, sets it `done` or `failed` and puts one message into the agent's inbox, which wakes it; a repeat answers `again` and does nothing. Every 5 seconds `watch_helpers` notes how long the computer of a working helper was out of reach; after 10 minutes, or 8 hours of work, the helper is `lost` and the agent is told once; `task_turn` does not remind a task while its helper is open. The worktree of a helper is retired once it is clean and its commits are on `origin/<branch>` (`worktree::pushed_commits`). A computer that still shows chef sessions in its state gets no task: `forward_task` answers "update shellrunner there".

## Chat view

`chat_view` in the settings (off by default) shows the same sessions as chats. The host keeps no second state for it: a chat is a terminal with an agent the user opened, and both views can be switched at any time. Unsent text stays in the window (`shellrunner.chat.v1`), by companion.

- **Conversation:** `chat.get` and the event `chat` carry the messages of the session file (`chat.rs`), with what each call does (`does`, `target`), the lines an edit changed (`diff`), the title of a task a call handed out (`hands`), the question on the screen and what the chat runs with. A window follows the chat it shows and, as `beside`, the main companion or the chat it talks to. Reading (`quiet`) wakes nobody. What Claude Code is writing comes from the plugin of the limits: while a window follows the chat it writes the text so far to `<bus>/writing/<pane>`, and the host sends it as `chat.live`. Codex and Antigravity only tell finished pieces.
- **Sending:** `chat.send` holds a message until the agent can take it: awake, no open question, no unsent text in its terminal, no change under way. One that cannot be handed over within 90 seconds, or whose chat ends, goes back to the window as `chat.unsent`. Lines that begin with `[shellrunner]` are shown as a note and not as words of the user.
- **Companions:** `companions.rs` and `host/companions.rs` keep `companions.json`. Every session the user opened gets one; tasks, helpers and agents of other agents get none. The one of a project waits for the next session there when its own ends; one without a project goes with its session. `identities.json` on the bus tells hooks and tools who a session is: Claude hears it at the start and after a change, the others below the next message. `rename_self` (MCP) is offered only to them, and the main one is refused.
- **What a chat runs with** (`runs.rs`, `host/chat_runs.rs`): `chat.set` types `/model` and `/effort` into Claude Code and presses Shift+Tab until its footer shows the wanted mode. What a program takes only at its start (Codex, Antigravity, full access in Claude Code) puts a resting chat to sleep and resumes it with the new options. Full access in Claude Code asks for a confirmation at each start until the user gave it once, and a no ends the session; so it is refused, with the way to confirm it, unless `skipDangerousModePermissionPrompt` or `bypassPermissionsModeAccepted` is set for the account. Another account goes through the switch that limits use.
- **Work** (`host/work.rs`, `host/work_github.rs`): `work.get` gives the tasks of all computers, the user's open pull requests, the last merged ones and the issues of their projects, and `work` events follow until `work.leave`. Only then does the host ask GitHub about issues and merges (every 2 minutes, at most 15 repositories) and the other computers about tasks (every 10 seconds). `work.look` reads one pull request with commit, checks and pictures. `work.approve` carries the commit the user saw: the label `auto-merge` and ready for review both happen for that commit or are both taken back. `work.change`, `work.answer` and `work.read` go to the computer where the agent is; a pull request without an agent becomes a task for a fresh one in the worktree of its branch. `itemsOf` in `domain/work.ts` joins a task and its pull request to one entry. What happened since the last visit is worked out in the window, which notes when it was last in use; a visit ends after half an hour.
- **Main companion:** `companion.main` keeps the first choice, and its session starts with the first message in a folder of its own (`<data>/chats/main`). Its identity tells it to hand out every piece of work with `start_task`; its tools are not cut. Such a task carries `main`. Without `project` it gets a folder `<data>/chats/<task>`, no branch and no pull request, and its report stays `unread` until the user marks it done.
- **Voice** (`voice.rs`, `host/voice.rs`): `chat.voice` with `start`, `mute`, `unmute` or `stop` types the program's own command, with Enter as a key of its own, and presses it again up to three times if it was lost. With a draft in the input or while the agent works, the key the program names in its own line is pressed instead. The state (`voice` of a tab: connecting, listening, speaking, muted, live) is only read from the screen, so a conversation begun in the terminal shows as well. There is one at a time. An account whose program says it has none is kept in `voiceless` for a day and no longer offers `Talk`. If a menu of the program covers its input, a stop mutes at once and says after 8 seconds what is in the way. A chat with a conversation does not go to sleep. Sound never passes through shellrunner.

## Installed CLIs

`clis.rs` finds the eight agent CLIs that the settings show. It looks in the PATH a new terminal gets and in the
folders of installers and package managers, because an app started from the Finder does not have the PATH of the shell.
The name of a command proves nothing, so each find has to show whose it is, and the search goes on until one does:

- the npm package it belongs to; launchers of npm, pnpm, Bun, Scoop and Homebrew are followed to their program,
- the folder of its Homebrew formula or cask, of Cursor's versions, of Pi's own installer or of a Hermes checkout or Python package,
- the maker in the certificates at the end of a signed program. The signature is not checked: this tells programs with
  the same name apart, it is no protection against a forged one.

The version comes from those files or folder names. Only a program recognized by its maker whose version stands nowhere is
started, with `--version`, its updates switched off, no input and no window, once until the file on the PATH or the program it leads to changes. If it fails, the
CLI is not listed. The list is `clis` in the state for windows of this computer; phones and other computers do not get it.

## Limits

Every source below is free: none sends a prompt or uses tokens. The host looks at the local ones every five seconds and takes whichever value is newest.

| Provider | While an agent works | Idle, per login | Without a request |
| --- | --- | --- | --- |
| Claude | with each answer, else the usage endpoint once the values are 60 s old | usage endpoint every 120 s | plugin in the session, `shellrunner-limits.json` |
| Codex | with each `token_count` event, else the usage endpoint once they are 60 s old | usage endpoint every 60 s, as often as Codex itself asks | session JSONL |
| Antigravity | status line of the session, about once a minute | `agy usage --json` every 120 s, and after a turn that left values older than 90 s | status line |

**Claude, with each answer:** Claude Code gets its limits with every answer of the model. The plugin in `assets/claude-limits` hands them to `agent claude-limits` after each step, at most every 15 seconds while they stay the same. It draws nothing, and needs Claude Code 2.1.287. `install::plugin_dirs` writes it to the agent folder and names it in `CLAUDE_CODE_PLUGIN_DIRS` of each new terminal, after the folders the user has there, once the user agreed to the account setup; no settings file changes. The helper keeps the last answer and its login per account in `claude-limits/` of the state folder. An answer that is behind the known values (an older window, or more than one point less use in the same one) is a session repeating itself and is dropped, as is one of another login. Sessions outside shellrunner's terminals count through the endpoint. Claude can also supply `<config dir>/shellrunner-limits.json` with `at` in Unix seconds and its status-line `rate_limits`.

**Codex:** `token_count` events with the main `codex` limit id. Empty and unrelated readings are skipped.

**Antigravity:** the unmodified CLI is the only source, and `agy usage --json` starts no conversation. A look takes two seconds and 0.4 s of the processor and leaves nothing running; its log goes to one file of ours (`antigravity-usage.log`) instead of a new one in the user's folder. Failures count as looks too, except when its server is not reachable: then the CLI is not started at all. For sessions shellrunner starts, its `--settings` file puts the collector `agent antigravity-limits` into the status line. The built-in line stays through `stack_with_default`; a command the user set up is run by the collector with the same input, and its output and exit code are passed on. The collector stores only the Gemini quota in the pane's bus folder. While the session works, unchanged values count as read again after 75 seconds, as the CLI renews them about once a minute.

The access token is read from `.credentials.json` (Claude, or the macOS Keychain) or `auth.json` (Codex). Shellrunner never refreshes it itself and never reads the Antigravity login. A reading older than the last accepted one cannot replace it. A partial reading preserves the other known windows. Within a window a value never falls by less than a point (`steady`), as the servers of a provider are not equally far.

**Failures** (`limits::Failure`) are never shown; the log names one when it changes. After a 429 the gaps of that account double, up to eight times, at least as long as `retry-after` says, and shrink by a tenth with each success. A server that was not reached is tried again after 10 s, then twice as long each time up to 120 s, so the values are right again shortly after a wake. An expired login is looked at every 30 s without a request and fetched as soon as it is new.

**Expired logins** (`renew.rs`): once the user agreed to the account setup, the host starts the account's own CLI, which renews its login before anything else, and then fetches. For Claude that is `claude auth status`, for Codex `account/rateLimits/read` on `codex app-server`; neither starts a session or asks a model. It is left alone while an agent works on the account, as that one renews it, while the server is not reachable, and where there is no refresh token or it has ended. A login that could not be renewed is tried again after 10 minutes, then twice as long up to 6 hours. The CLI is never ended in the middle, as it could lose the login.

The host keeps accepted limits in `usage.json`. A failure retains the last percentages and their timestamps. Each window becomes zero once its recorded reset passes. A locally expired login stays ineligible for automatic selection even when another computer has fresh values for it. The legacy `usage.refresh` request succeeds without fetching so earlier phone builds remain compatible. The current phone and desktop have read-only account rows. `expired` in the state only keeps the forecast of such an account out of the band; cached percentages and their age stay visible.

**Between computers:** `limits.sync` carries the sender's clock and its accounts' latest readings for the same login. The receiver shifts timestamps by the clock difference and requires a reading more than two seconds newer. Before an automatic endpoint request, peers with the same login receive a claim. A peer with an in-flight request answers busy. Simultaneous claims go to the lower member id. The request budget counts a peer's latest reading. After startup, grouped hosts wait about 15 seconds for peer links. `SHELLRUNNER_LIMITS_EVERY` shortens the background interval in debug builds.

The forecast pools what is left of every account's 7-day limit and burns it at the pace of the
current windows. A weekly limit can begin anew in the middle of its week and keep the date of its next
reset: `Usage.set_week` sees that much less is used than before and notes when (`week_began`), and the
pace counts from there.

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

## Programs nobody sees (`run-hidden`)

`shellrunner-agent run-hidden [--timeout SECONDS] -- <program> [argument...]` runs a program on a new
Win32 desktop (`CreateDesktopW`) of the same session. Its windows and those of everything it starts are
drawn there: they are not in the taskbar or Alt+Tab, take no focus and get no input from the user. The
program keeps the standard handles, and its exit code is the command's. It runs in a job that ends with
the command, so nothing it started stays behind, also when the command is killed; `--timeout` ends it
with 124, and 125 means it could not be run. A program on that desktop sees only that desktop: a picture
of its window has to be taken from inside (`PrintWindow`, or the debug port of a WebView). What another,
already running program does for it (a second instance, COM, `ShellExecute`) happens on the user's desktop.
A release build is a program without a console, so PowerShell and an interactive `cmd` only wait for it
and get its exit code if its output is piped or redirected; otherwise call it with `Start-Process -Wait
-PassThru` or `start /wait`.
On macOS and Linux the command says that it is not supported and runs nothing.

## Between computers

A computer is a client of another one's host, over the same protocol as a phone. Each keeps one link
to every other computer of the group. The link lives in the host, so it works with the window closed.
Joining switches remote control on; syncing automatically stays off. Both sides ping
every second or two; after four to six seconds of silence the other counts as offline and the link is
retried every second. Names the user gives members stay on that computer (`known.json`). It also keeps the operating system of each
member (`system` in the state it sends; earlier versions are judged by their home folder), so an offline computer keeps its mark.

The host adds the other computer's workspaces and tabs to the state of its own window, with ids
written `@<computer>/<id>`, and forwards what names such an id. Output of those terminals is passed
through. They are never offered on to a third computer.

A terminal has one size. The client that last claimed it, by focusing or typing, drives it; a
layout change elsewhere does not resize it. Every attached client gets a `resized` event in order
with the output, and those that only watch are redrawn once the size rests. Phones cannot resize.

## Screens of another computer

The button at a Windows PC in the sidebar asks and then opens a window `screens-<member id>` (`viewer.rs`).
That window has its own connection to the host here, and the host opens a second WebSocket to the PC
with the same login as the link (`peers::watch`), so no terminal waits behind a picture. `screens.watch`
is taken here only from shellrunner's window (`decides`), and on the PC only from a computer of the
group. A connection with a feed gets no state and no events.

`screens.rs` runs in the PC's host, so the window there may be closed. It reads each screen through DXGI
desktop duplication, which holds what the graphics card shows, games included, but not the mouse
pointer. It compares a picture with the one sent before and sends one JPEG per changed band of rows
(4:4:4, quality 90), at most 15 pictures per second. The next picture of a screen is taken only after the window has
drawn the last one (`screens.next`), so at most one per screen is under way. Screens nobody looks at (another
one is shown large, the window is minimized) are not asked for. A changed resolution, a game that goes full screen or a
lost duplication opens all screens again under a new `epoch`.

While a feed runs, the PC keeps its display on (`sleep::hold`). If it was off already, the pointer
moves by one pixel and back, as only input turns it on. What prevents a picture comes as a `trouble` event:
locked, a prompt for administrator rights, screens off, connection lost, older version. After all of them the
feed goes on by itself. Windows lets a process open each screen once, so a second viewer ends the
first, which then offers a button to take it back.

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
| `App/` | The views: join, computers with workspaces and limits, chat and settings. |
| `NotificationService/` | Extension that decrypts the content of a notification. |
| `Shared/` | The notification key, in a Keychain group of app and extension. |

The phone joins only by scanning a computer's QR code, with the app or the camera app, and
learns the other members from the roster, which every state pushed to a remote client carries. It
connects with Network.framework: App Transport Security refuses `URLSession` a plain WebSocket, also
to a Tailscale address. It opens one chat per computer, as a host follows one per client, and drops
a link that was silent for 8 seconds.

While a computer that is online has held calls (`calls` in its state, see "Who decides"), a banner under
the header opens them; an entry that does not carry everything the app shows is left out. The state may
still carry `approvals`, `record` or `chef` from an earlier version; the app ignores them.

Not there yet: the computers have no method that takes a phone's push address and notification key,
so no notification is sent and the app does not ask for permission; it comes with the relay.

The job `testflight` of `release.yml` uploads a build to TestFlight while the repository variable `IOS_TESTFLIGHT` is `on`. It
archives and signs beside the desktop builds, waits until the desktop app is ready and only then uploads, because an upload cannot be
taken back; the desktop app is published after it (see "Updates and releases"). It stays one job: an artifact of this public repository could
be downloaded by anyone, with the signed app and its provisioning profile. The upload goes through `altool`, and through `xcodebuild`
if that fails. The build number is `<run>.<attempt>`, so that a repeated job never meets a number that is taken.

`testflight-plan` (`scripts/testflight.mjs`, on Ubuntu) runs beside the desktop builds and skips the job if nothing that lands in the
app changed since the commit of the last successful `testflight` job; the run summary says why. Under `ios/` everything
counts except `UITests/`, `Kit/Tests/`, `test.sh`, `invite.py` and `*.md`. It uploads anyway if that
upload is more than 60 days old (a build expires after 90), if there is none or the check fails, and
with `IOS_TESTFLIGHT` set to `force`. The phone keeps the version of the last upload, which can be
behind the desktop. To force the upload of a skipped release, set `force`, re-run its `testflight-plan`
job and set `on` again. Any other value of `IOS_TESTFLIGHT` makes a release of the desktop app alone. An upload needs an app record for
`dev.shellrunner.ios` in App Store Connect and an API key that may sign in the cloud. Rollback:
expire the build in TestFlight; testers can install the previous one.

## Tests

- `cargo nextest run`: unit tests, and per user story integration tests (`src-tauri/tests/integration`, mostly
  Windows) that start a real host with its own data folder, fake accounts and a stand-in for Claude Code and
  Codex. They are modules of one binary, so that cargo links once; a new file needs its `mod` line in `main.rs`.
  nextest gives each test a process of its own and ends one that runs for 3 minutes (`src-tauri/.config/nextest.toml`). `cargo nextest run issue114_merge::` runs the tests of one file.
- `pnpm e2e`: Playwright drives the dev build over the WebView's debug port, with the same
  isolation. It opens shellrunner windows, so it runs in CI and locally only with `SHELLRUNNER_E2E=1`. Tests titled `@extended` (redraw and pixel checks, display variants) and Rust tests with `#[ignore = "extended"]` (the full-screen redraw on attach) are the extended tier: `cargo nextest run --run-ignored all` and `pnpm e2e:full` run it, the plain commands do not.

  Each file starts an app of its own; the parts of the window that several of them use are in `e2e/parts.ts`. In CI three
  shards run them, which the job `e2e` in `ci.yml` lists by file so that they take about the same time;
  `scripts/workflow.test.mjs` fails when a file is in none of them.

  `e2e/released.spec.ts` updates from the last release: the CI unpacks its installer without running it and names the
  program in `SHELLRUNNER_RELEASED`. Its real host and keeper run several terminals before the new window opens.

  When a test fails in CI, the artifact `e2e-failure-<shard>` keeps the logs of the host and keeper of every app for 7 days.

- A test waits for the state it needs, never for a time: `until`, `eventually`, `Host::saved` (before a host
  ends), `box_free` (before closing a stand-in that was just typed into) and `new_start` in
  `src-tauri/tests/common`. A state that lasts only a moment, such as a working Claude, is held with
  `Host::hold_turns` until the test has seen it. `let_pass` stands only before a check that something did not
  happen, after a wait for what could have caused it (`tasks::asked` for GitHub). A file a stand-in may be
  reading is replaced with `put`, and stand-ins append with `note`.
- `scripts/test-waits.test.mjs`, part of `check.sh`, fails on a sleep, a counted number of tries or a short limit
  in real time in an integration test, and on a new fixed pause in `e2e`. It cannot tell a `let_pass` before the
  wrong check. With `SHELLRUNNER_TEST_LAG` (milliseconds) the stand-ins are as slow as a busy computer: those of Claude
  Code and of the Codex and Antigravity terminals wait that long at their start and after each typed line,
  those of `codex exec` and `gh` at each call:
  `SHELLRUNNER_TEST_LAG=1500 cargo nextest run --test integration --test-threads 3`.
- `pnpm shots`: takes pictures of the window in a headless browser, see `docs/screenshots.md`. CI runs it as a test of the tool itself.
- `swift test --parallel` in `ios/Kit`: the phone's core against real debug hosts over loopback.
- `ios/test.sh`: the iOS app in the simulator against a real debug host. It runs on the Mac, not in CI; CI only builds the app and its UI tests (`ios-app`).

Debug builds take these variables for tests: `SHELLRUNNER_DATA`, `SHELLRUNNER_HOME`,
`SHELLRUNNER_NO_PROFILE`, `SHELLRUNNER_REMOTE_BIND`, `SHELLRUNNER_USAGE_URL`,
`SHELLRUNNER_CODEX_USAGE_URL`, `SHELLRUNNER_ANTIGRAVITY_USAGE` (a file in place of the answer of `agy usage`),
`SHELLRUNNER_PULL_REQUEST_SECS`, `SHELLRUNNER_RESTED_SECS` (how long an agent is idle before it sleeps
or closes), `SHELLRUNNER_SWITCHED_SECS` (how long after a switch of account nothing is typed),
`SHELLRUNNER_TAILSCALE` (`off` or `missing`), `SHELLRUNNER_RELEASE_FOLDERS` (the folder names of a release, so that it finds the
host and keeper of one; only together with `SHELLRUNNER_DATA`).

## Code review

The review, the fixer and their rules are in [mkj777/claude-review](https://github.com/mkj777/claude-review),
shared by several repositories. `.github/workflows/claude-review.yml` calls them from there and says
when a review starts: once, when a draft is marked ready for review, and again only with the label
`review-again`. A pull request that was opened as ready gets its review with that label or with
`auto-merge`. A review only comments. If it finds something, one fixer corrects it, and its changes are
tested before they are pushed. With the label `auto-merge`, which the user sets, or an agent whose issues carry `autopilot`, the pull request
is then merged once every check of its last commit is green; it is not if a finding is left, the fixer
changed more than asked or the review failed. Without it the user merges.

What this repository adds is in the same file: the fixer's changes are tested on Windows with
`scripts/check.sh --fast` (typecheck, `cargo fmt`, `cargo clippy --all-targets`, script tests,
workflow linters and decisions), and with changes only in the docs just with the check
of the decisions. `.github/actions/setup` installs what they need. The unit tests of the host, the full Windows/macOS
integration suites and the e2e tests are not repeated before the push; `ci.yml` runs them right after the fixer
pushes. A push starts no review, it only lets an `auto-merge` go on that waits for a fix of a red check or a
conflict (`synchronize`). Setting a label does not start `ci.yml`, so it does not cancel the run that the merge waits for.

## Closing, quitting, updating

Closing the window (X, Alt+F4, the red button) only hides it, on Windows through `onCloseRequested` in
`main.tsx` and on macOS in `lib.rs`; the first time ever a notification says it keeps running in the
tray (`hideWindow`, `noteHidden` in `app/session.ts`, flag `shellrunner.hint.tray`). Quitting has one
function, `quitShellrunner`, reached by the tray menu, Cmd+Q and the app menu through the event
`quit`. A quit from the Dock menu or by macOS itself does not pass there: it ends only the window, host and
keeper stay. `quitShellrunner` reads `host.info` (`terminals` = live terminals that are not agents, `working` = agents that
work, `agents` = every agent) and asks "Quit shellrunner?" with Quit and Cancel only if `terminals` or
`working` is not zero (`domain/lifecycle.ts`); otherwise it ends keeper, host and window at once.

**What a quit ends** (`Everything` in `ending.rs`): the window hides at once and exits last. Before the host tells the
keeper to end, it notes what runs because of this installation: what host and keeper started, everything below that, and
what the system counts to the terminals although its parent is gone, on Windows through their job object, on macOS through
the session of the shell and `SHELLRUNNER_BUS` in the environment. All of it is known by process id and start time, never by
name. What has not ended by itself 1.5 seconds after the terminals closed is ended by force. A program that has
a window of its own, such as a browser or an editor, stays open with all it started, and so does another shellrunner, such as a
development build. A `pnpm tauri dev` that runs in one of the terminals is no shellrunner: it ends, and its development build
with it (see below). If the host does not answer, the window (`end_by_force`) or `shellrunner quit` does the same in its place.
"Restart everything" and an update that ends the terminals go the same way. What stays on purpose is in
`decisions/179-what-quit-leaves.md`.
A window that is opened meanwhile meets a host that is still ending: it connects again when that one goes before it answers
(`connectAndGreet`), and a new host waits up to 8 seconds for the address.

**Development builds and tests:** debug builds take the process id in `SHELLRUNNER_OWNER` and quit everything once that process
is gone, also when it was ended by force. The tests, the e2e tests and `pnpm tauri dev` set it to themselves.

An update is downloaded first (`Update.download`), then the window asks, because the installer of
Windows ends the app as soon as it runs. What it offers is decided in `domain/update.ts` (`offerOf`) from the
release's `latest.json`, the version of the app and the keeper that runs now, which can be older:

| `terminals` | When | Buttons |
| --- | --- | --- |
| `stay` | same protocol, no release since the running keeper changed it | Later, Install |
| `partly` | same protocol, but the keeper changed, or the release does not say | Restart everything, Install |
| `end` | `keeper_protocol` is missing or differs from the running keeper's | Later, End and install |
| `unknown` | the running keeper says nothing | Later, End and install |

"Install" installs and relaunches; the new window finds a host of another version and replaces it while the keeper
keeps the terminals (`connectHost`). The two others first send `background.quit`. The hint in the sidebar shows the
same offer before the click and looks again whenever the connection to the host changes (`refreshOffer`).

`latest.json` gets its `releases` from `scripts/releases.mjs`: for each of the last 20 versions the notes for the app and
for the terminals, and whether the keeper is another one. A note is the title of a merged pull request that starts
with `feat`, `fix` or `perf`, so these titles are read by users. Which part it belongs to follows from the files it touches: the
keeper is `keeper/server.rs`, `pty.rs`, `ipc.rs`, `proto.rs`, `shells.rs` and the version of `portable-pty`. A test fails when the
keeper uses a file that is not on that list.

The version is stored as soon as the question opens (`shellrunner.update.later`). Closing the question means
later: the download stays, and General and the sidebar still offer "Install". When the next start finds that
version again it asks once more (`returnToUpdate`), but only after `startSession` is done, the session is
connected and no dialog is open. A question the user asked for waits for every dialog except the settings.
A failed install after the background processes ended connects the window to a new host
(`resumeAfterFailedEnd`). A restart hands on the arguments of the old start, also `--hidden`, so the old
window leaves the note `shellrunner.show` and the new one shows itself.

A dialog that opens over a question (`confirm`, `update`, `setup`) does not answer it: `openDialog` keeps
the question and it comes back when the dialog on top is closed. When the host closes the connection, every
open request fails at once and new ones are refused until the next `connect` (`infra/host.ts`), so quitting
also works without a host; what waits for a host to stop waits for that moment (`hostEnded`).

## Updates and releases

Before the tag, the README on `main` matches what is going out: features, screenshots, requirements, versions
and commands. A release is a tag `v<version>` on a merge commit of `main`:

```bash
git fetch origin
git tag v0.7.1 origin/main
git push origin v0.7.1
```

`.github/workflows/release.yml` brings out the desktop app and the iPhone app together or neither:

| Job | Does | Needs |
| --- | --- | --- |
| `draft` | checks that the tag is on `main` and newer than the last release, creates the draft | |
| `build (windows)`, `build (macos)` | build, sign and notarize with `tauri-action`, upload to the draft, smoke test | `draft` |
| `testflight-plan` | decides whether the iPhone app needs a new build | `draft` |
| `testflight` | archives and signs the iPhone app, waits for `ready`, uploads | `testflight-plan` |
| `ready` | waits until CI is green for the commit, writes `latest.json` into the draft from both signatures (`scripts/latest-json.mjs`) | both builds |
| `publish` | publishes the draft, checks that `releases/latest/download/latest.json` serves the new version | `ready`, and `testflight` unless it was skipped on purpose |

Everything that can fail on the desktop side comes before the upload to TestFlight, which cannot be taken back, and only
switching the draft to published comes after it. `testflight` asks GitHub for the jobs of its run to see when `ready` is green, and ends red
as soon as a build or `ready` fails. Whatever fails, the release stays a draft and installed apps do not see it. Re-running the failed jobs goes on
from there, and green jobs are not repeated. If only the iPhone part cannot be fixed, set `IOS_TESTFLIGHT` to `off` and re-run the failed jobs: the desktop app
goes out alone. `scripts/release.test.mjs` plays the order through for each of these cases.

What stays open: if `publish` fails after the upload, the iPhone is ahead until that job is repeated, and Apple checks a build again after
the upload, which a release does not wait for. Rollback: delete the release or turn it back into a draft;
the previous one then counts as `latest`.

The builds read the cache `release` of `main` and save none, since a later tag could not read it.

The version stands only in the tag. `src-tauri/Cargo.toml` holds `0.0.0`, and the release writes the tag's
version there before it builds. In every other build `src-tauri/build.rs` takes the last release tag the
commit contains, and `scripts/tauri.mjs` passes the same one to the bundler for a `pnpm tauri build` by
hand (file name, file properties, installer); without git or tags both stay `0.0.0`.

## CI

`.github/workflows/ci.yml` runs on a pull request that is no draft, from "ready for review" on and on each later
push, after every merge to `main`, and by hand (`workflow_dispatch`). On a draft every job is skipped. A new push cancels the older run.

**What runs.** The job `plan` (`scripts/plan.mjs`) lists the changed files with git and decides by their paths; its
summary in the run names for each part the file that needs it.

| Changed | `check (windows-latest)` runs | Further jobs |
| --- | --- | --- |
| `docs/`, `*.md`, `.claude/` | decisions, on Ubuntu | none |
| `docs/models.md` (generated, compared by a script test) | everything but Rust | none |
| `src/`, the HTML files, `package.json`, the lockfile, `vite.config.ts`, `tsconfig.json` | everything but Rust | `e2e`, `shots` |
| `e2e/`, `playwright.config.ts` | everything but Rust | `e2e` |
| `src-tauri/`, `models/*.json` | everything | `rust-macos`, `rust-windows`, `e2e`, `ios-kit` (and `shots` for `models/`) |
| `src-tauri/tests/`, `src-tauri/.config/` | everything | `rust-macos`, `rust-windows` |
| `scripts/`, other workflows | everything but Rust | `shots` for `scripts/shots/` |
| `ios/Kit/` | decisions | `ios-kit`, and `ios-app` unless only its tests changed |
| the rest of `ios/` | decisions | `ios-app` |
| `ci.yml` | by job | the jobs whose text changed, and everything if something above the jobs, `plan` or the gate changed |
| `scripts/plan.mjs`, `.github/actions/setup`, any path without a rule | everything | all |

On a pull request the change is the merge result GitHub builds against `main`. On `main` it is everything since the
newest earlier commit whose run on `main` was green: each commit in between, also those of red, cancelled or still
running runs, is part of the next one. So a green run always stands for the whole state of `main`, which a release relies on.
If that commit or the changed files cannot be found, everything runs. A part needs a new rule as soon as it reads files
of another folder; `scripts/plan.test.mjs` fails on a file of the repository that has none.

The label `full-ci` (from the next push while it is no draft) and a run by hand run every job, with the extended tier of the tests.

**The jobs.**

- `check (windows-latest)` calls `scripts/check.sh`, the same command as locally, with `--fast`, `--no-rust` or `--decisions`:
  typecheck, the script tests, actionlint with shellcheck, `cargo fmt --check`, clippy, and the decisions. Only the unit tests of
  the host are left to `rust-windows`, which runs them anyway. The script downloads both linters in a pinned version with a
  pinned checksum into `~/.cache/shellrunner-check`, runs its parts side by side and stops with exit status 2 when a tool is missing.
  `scripts/decisions.mjs` compares with the base branch: it fails and names the place when a decision was deleted or reworded, when
  the archive `docs/decisions.md` got a new line, or when a new file in `docs/decisions/` is not named `<issue number>-<short-name>.md`
  or does not start with `# YYYY-MM-DD <title>`. Allowed is only the mark `[superseded YYYY-MM-DD] `, after `- ` in the archive and after `# ` in a file.
- `rust-macos` runs clippy and all Rust tests. `rust-windows-build` compiles the tests once (`cargo nextest archive`) and
  `rust-windows` runs them on 6 machines (`--partition count:x/6`).
- `e2e` runs the e2e tests on 3 machines with `shellrunner.exe` from `rust-windows-build`. If nothing that is compiled into it
  changed, that job takes the program from the cache of `main` and builds nothing.
- `shots` takes the pictures of `pnpm shots` on Windows and macOS and keeps them as artifacts for 7 days.
- `ios-kit` runs `swift test` against a real debug host, which it takes from the cache of `main` in the same way, and `ios-app`
  builds the iPhone app and its UI tests.
- `check (macos-latest)` is the gate: green only if every planned job is green and none failed, so a planned job that was skipped is red.

`check (windows-latest)` and `check (macos-latest)` are the two required checks and always report. Every job has a `timeout-minutes`,
and Playwright stops after 8 minutes, before its job does, so that the logs are still kept. `scripts/workflow.test.mjs` checks that the
jobs, the plan and the gate fit together. Tests that fail without a code change do not belong in `check`.

**Setup and caches.** Every job gets its tools from `.github/actions/setup`, which also keeps Windows Defender out of the build folders and links with `rust-lld`.
A cache can be read only from the ref that saved it and from `main`, so only runs on `main` save any, apart from the packages of pnpm:

| Cache | Saved by | Read by |
| --- | --- | --- |
| `check` | `check` | `check`, the fixer |
| `tests` | `rust-windows-build`, `rust-macos` | these and `ios-kit` |
| `release` | `release-cache.yml` | `release.yml` |
| `app-windows-…`, `app-macos-…`, named after the contents of what is compiled in | `rust-windows-build`, `ios-kit` | the same jobs |

`release-cache.yml` builds the release profile on `main` when the Rust dependencies change, and looks twice a week whether the
cache is still there, as a new Rust version needs another one and GitHub drops one that was not read for 7 days.

## Permissions

`src-tauri/capabilities/default.json` applies only to the `main` WebView, and the commands that
reach the session host check the WebView's label. The `screens-…` windows have no capability at all: their three
commands are the app's own and check the label too. Pages in browser panes have no access.
