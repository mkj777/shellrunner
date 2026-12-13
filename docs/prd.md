# PRD: shellrunner

**This PRD is no longer changed.** It is continued in [`prd-2.md`](prd-2.md), which also replaces
milestone 6 (US-018, US-019, US-021).

## 1. Introduction

shellrunner is a terminal app for working with many coding agents at once, on Windows and macOS.
Workspaces sit in a sidebar, terminals and browsers sit side by side, and the limits of all Claude
Code and Codex accounts are always visible. When one account runs out, the session continues on
another one. Terminals keep running when the window is closed. The own devices form a group: every
member reaches every computer in it over Tailscale. An iOS app, which follows the first release,
shows each agent as a chat in the look of a terminal.

**Who it is for:** developers who run several Claude Code and Codex sessions in parallel, often with
more than one account. It is released publicly.

**The typical setup:** shellrunner runs on a MacBook and on a home PC, both in one group; the iPhone
joins that group, and from the road the user sees both computers and works in either. This setup
comes first: a feature is done when it works there. The Windows and macOS release comes before the
iPhone app.

## 2. Goals

- One app with the same features on Windows and macOS.
- One shell per system: PowerShell on Windows, zsh on macOS.
- Limits of every account are visible without any setup by the user.
- Every Claude Code conversation can be resumed from every account.
- A device is added once, to the group, and then reaches every computer in it.
- Every own computer can use the terminals of the others while both are on, and shows which are.
- Claude Code and Codex have the same instructions, agents, skills, plugins and tools on every own
  computer.
- A session that reaches its limit continues on another account without any input.
- Closing or updating the window ends no running agent.
- After a reboot every agent session is back where it was, without doing anything.
- From the iPhone, every agent on every own computer can be read comfortably and steered, and new
  terminals can be opened.
- Anyone can download, install and update it; on macOS without security warnings.

## 3. User Stories

Stories are ordered by dependency and grouped into milestones. Each milestone is usable on its own.
shellrunner is built in this repository. Where code for a story already exists, the story is done
when its criteria pass.

"Checks pass" means: `pnpm typecheck`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`
and `cargo test`.

"Verified in the app" means: tried in the running dev app, on Windows over the WebView's debug port
(Chrome DevTools or Playwright), on macOS with Safari Web Inspector. Embedded browsers are native
windows and are checked with a real screen capture. macOS and iOS are built and tested on the
MacBook.

### Milestone 1: Terminals on both systems

#### US-001: The repository becomes shellrunner, with CI on both systems
**Description:** As a maintainer, I want one clean base that is checked on Windows and macOS.

**Acceptance Criteria:**
- [ ] Product name, window title, installer, updater address, helper, MCP server, pane variables,
      data folders, README and docs say shellrunner
- [ ] Git Bash, cmd and WSL2 terminals, tmux and Linux-home accounts are removed
- [ ] The app compiles on both systems
- [ ] Every pull request and push to main runs install (frozen lockfile), checks and a production
      build on both systems; both are required checks on main
- [ ] Action versions are pinned and permissions minimal
- [ ] Checks pass

#### US-002: A terminal with the system's shell
**Description:** As a user, I want a terminal that behaves like my normal one.

**Acceptance Criteria:**
- [ ] Windows runs PowerShell 7, or Windows PowerShell 5 if 7 is missing; macOS runs zsh as a login
      shell with the user's configuration
- [ ] The current folder is tracked without changing the user's shell configuration
- [ ] Full-screen programs, copy, paste, image paste, dropped files, links and resizing work
- [ ] Checks pass
- [ ] Verified in the app

#### US-003: Terminals run in their own background process
**Description:** As a user, I want my terminals to keep running when the window closes, updates or
crashes.

**Acceptance Criteria:**
- [ ] A terminal keeper (the same program in another mode) owns every shell and agent process and
      keeps their recent output; a session host does everything else (layout, accounts, tools,
      messages, remote control, sync) and the window only connects to the host
- [ ] It starts with the user's login and is reachable only by the same user (named pipe on Windows,
      Unix socket on macOS)
- [ ] After closing or killing the window, every terminal is still running and shows its scrollback
      and an intact full-screen interface when the window opens again
- [ ] Updating the app (installer or auto-update) and starting a newer version leaves every terminal
      and running agent untouched; the host and the keeper run from copies of their own under other
      names than the app, so the installer neither closes nor blocks them
- [ ] Checks pass
- [ ] Verified in the app

#### US-027: Background processes can be seen, restarted and closed
**Description:** As a user, I want to see what keeps running in the background, restart the part
that does the work without losing a terminal, and close all of it when I want to.

**Acceptance Criteria:**
- [ ] Two background programs exist and are named in the app: the terminal keeper (shells and
      agents, small, changes rarely) and the session host (everything else). The keeper has its own
      endpoint and protocol version; the host connects to it and never owns a shell itself
- [ ] A new version of the app restarts the session host by itself, without asking: tools (MCP),
      messages, group links, remote connections and sync start again, every terminal and every
      running agent keeps running, and each terminal shows its scrollback and an intact screen
- [ ] Only a change of the keeper's own protocol needs the keeper to be replaced; the app then asks
      first and lists the running agents, which are resumed afterwards as after a reboot
- [ ] Killing or crashing the session host leaves every terminal running; the next start of the
      app or the next login finds them again
- [ ] Settings show both processes: version, running since, process id, number of terminals and
      running agents, with "Restart session host" (terminals stay) and "Quit everything" (asks first,
      lists the running agents, ends the terminals and both processes)
- [ ] Quitting everything, from the settings, the menu or the command line, also closes the open
      windows; none of them starts a new host.
- [ ] The same is available from the command line (`status`, `restart-host`, `quit`), so it can
      be scripted and tested
- [ ] The app's menu has "Quit shellrunner completely" next to closing the window, which only
      closes the window
- [ ] The host ends by itself 60 seconds after the last window and the last terminal are gone, unless
      start at login, remote control or a group needs it; the keeper ends when it has no terminal and
      no host. Settings say why a process stays
- [ ] The tools an agent started (the helper behind hooks and the MCP entry) find a restarted host
      again without the agent noticing
- [ ] A development build has its own keeper and host and never touches the installed app's
- [ ] Checks pass
- [ ] Verified in the app: update path with a running agent, host killed, host restarted from
      Settings, quit everything, idle exit

#### US-004: Workspaces
**Description:** As a user, I want one workspace per task in a sidebar.

**Acceptance Criteria:**
- [ ] Create a workspace in a chosen folder, switch, rename, pin and close it
- [ ] The name follows the first terminal until it is renamed or a second tab opens
- [ ] Closing a workspace with a running agent asks first
- [ ] Under its name a workspace lists the GitHub repositories its tabs are in, one per line
- [ ] Checks pass
- [ ] Verified in the app

#### US-005: Panes and tabs
**Description:** As a user, I want terminals side by side, each pane with its own tabs.

**Acceptance Criteria:**
- [ ] Every pane has a tab bar with buttons for new terminal, new browser, split right, split down
- [ ] A tab is 200 px wide however short its name is, and gets narrower only when the pane is full
- [ ] Panes resize by dragging and close with their last tab
- [ ] Closing a tab ends its terminal, asking first if an agent runs there
- [ ] A tab can be detached: its terminal keeps running, stays listed and can be shown in any pane
- [ ] Layout, folders and names are restored
- [ ] Checks pass
- [ ] Verified in the app

#### US-006: Browser tabs
**Description:** As a user, I want a web page next to my terminal.

**Acceptance Criteria:**
- [ ] Address bar, back, forward, reload, open in the default browser
- [ ] The page hides with its tab and follows splits and resizing
- [ ] A link clicked in a terminal opens in the workspace's browser tab, or in a new pane
- [ ] Pages have no access to the app
- [ ] Checks pass
- [ ] Verified in the app

#### US-007: Know which agent is waiting
**Description:** As a user, I want to see which agent is done or needs an answer.

**Acceptance Criteria:**
- [ ] A working agent is shown as working on its tab and workspace
- [ ] A finished or waiting agent gets a red number on its workspace until it is looked at
- [ ] If the window is not in front, a system notification appears
- [ ] Checks pass
- [ ] Verified in the app

#### US-026: Developing shellrunner inside an installed shellrunner
**Description:** As the developer, I want to work on shellrunner in the installed app and run my
changes next to it, so that building, testing and crashing the development copy never touches my
real terminals.

**Acceptance Criteria:**
- [ ] A development build (`pnpm tauri dev`, `cargo test`, the end-to-end tests) and the installed
      app share nothing they could collide on: data folder, session host and its copy, pipe or
      socket, remote port, window data and start-at-login are separate; tests use their own folders
- [ ] Rebuilding, restarting or killing the development copy never ends a terminal, an agent
      session or the session host of the installed app, and the other way round
- [ ] The installed app and a development build can both be on, also in one tailnet, without taking
      each other's port or answering for each other's group
- [ ] A development build leaves the real accounts alone: it does not add hooks, the MCP entry or
      shared folders to them and does not remove them; the installed app's hooks serve it, and a
      development build keeps its own helper copy. Tests and the end-to-end tests use their own
      accounts and are not affected
- [ ] Rust, Cargo or frontend files may be edited from a terminal of the installed app; the
      installer of a new version does not close a development build that is running, and the
      development build does not block the installer
- [ ] Documented in the README (Development)
- [ ] Checks pass
- [ ] Verified in the app: terminal of the installed app open, development build started, rebuilt
      and killed, terminal still there; installer run over the installed app, terminal still there

### Milestone 2: Accounts and limits

#### US-008: Accounts
**Description:** As a user, I want my Claude Code and Codex accounts in the app.

**Acceptance Criteria:**
- [ ] Logged-in accounts are found (`~/.claude`, `~/.claude-*`, `~/.claude2`, `~/.codex`, `~/.codex-*`)
- [ ] "Add account" creates a new folder and starts the official login in a terminal
- [ ] Accounts can be renamed and hidden; folders are never deleted
- [ ] Each workspace runs with one Claude account, chosen at creation and changeable
- [ ] A setting per account says whether it may take over; on for Claude, off for Codex
- [ ] Checks pass
- [ ] Verified in the app

#### US-009: The app fetches the limits itself
**Description:** As a user, I want to see the limits of every account without any setup.

**Acceptance Criteria:**
- [ ] The 5-hour and 7-day limits of every account show after install, with reset times
- [ ] An account with only a monthly limit, as on a free plan, shows that one bar as 30d
- [ ] The subscription shows behind the account name
- [ ] A line above them says whether the weekly limit of all accounts together lasts until the reset
- [ ] Requests follow the budget in FR-9
- [ ] A failed request keeps the last values and shows the reason in a tooltip
- [ ] A limit whose reset time has passed shows 0% and no reset time until the next fetch, at that
      moment and without waiting for a request, also in the window, on the phone and after a restart
- [ ] Checks pass
- [ ] Verified in the app

### Milestone 3: Agents working together

#### US-010: Hooks and tools in every account
**Description:** As a developer, I need Claude Code and Codex to report to the session host.

**Acceptance Criteria:**
- [ ] The helper `shellrunner-agent` adds its hooks and the MCP server `shellrunner` to every Claude
      account, and the MCP server to every Codex home
- [ ] Existing settings and other hooks stay; a file that cannot be read is left alone
- [ ] The host knows per terminal: agent, session, folder, account and status (working, idle, limit)
- [ ] Everything this adds can be removed again from the app's settings
- [ ] Checks pass
- [ ] Verified in the app

#### US-011: Conversations are available across accounts
**Description:** As a user, I want every Claude Code conversation to be there on every account, so I
can resume it with whichever account has room.

**Acceptance Criteria:**
- [ ] Every session can be resumed from every Claude account, by id and in the resume picker
- [ ] What belongs to a session comes along: transcripts, rewind states, task lists, plans and pasted
      text; prompt history, settings and logins stay per account
- [ ] These folders of all accounts point to one (junction on Windows, symlink on macOS)
- [ ] Existing data is merged without losing any; a backup stays
- [ ] An account added later shares them before its first session, also one created outside the app
- [ ] A folder in use is shared as soon as it is free, without a restart
- [ ] Removing the setup gives every account its own folders again, with all sessions
- [ ] Checks pass
- [ ] Verified in the app

#### US-012: Handover to another account
**Description:** As a user, I want a session at its limit to continue on another account by itself.

**Acceptance Criteria:**
- [ ] An account whose limit has reset counts as having room, also before it is fetched again
- [ ] At a limit, or when the agent asks, the session resumes in the same terminal on the account with
      the most room among those allowed to take over, without a key press
- [ ] Claude Code's question about a session of another account is answered or avoided
- [ ] Codex takes over only if allowed, and gets a pointer to the transcript
- [ ] Unsent input is never sent along; the handover waits for it
- [ ] Also works with the window closed
- [ ] Tested with two real accounts
- [ ] Checks pass

#### US-013: Messages between agents
**Description:** As a user, I want agents to talk to each other across workspaces and across the
computers of my group, so that one can have something built or tried on the other system.

**Acceptance Criteria:**
- [ ] Claude and Codex agents list each other with workspace, project, status and last prompt, and
      with the computer and operating system (Windows or macOS) each runs on, their own included
- [ ] They send messages to one agent, a workspace or all, and read each other's transcripts
- [ ] The list also holds the agents of every reachable computer of the group and names the group's
      computers, also those without an agent or not reachable; messages to them and reading their
      transcripts work as they do here, and an answer finds its way back
- [ ] "all" means the agents of the own computer; a computer passes nothing on to a third one; a
      message to a computer that is not reachable says so and is not delivered later
- [ ] A message from another computer names that computer and its system
- [ ] Each computer has a setting "Agents of other computers", on by default: switched off, its
      agents are still listed, marked as not taking messages, and can be neither written to nor read
- [ ] The MCP server says that agents on a Mac can build and test macOS and iOS apps, and that an
      agent is free to ask one there to do so
- [ ] An idle Claude is woken only if its input is empty and untouched; otherwise the message waits
- [ ] The receiving terminal shows who wrote what
- [ ] Also works with the window closed
- [ ] Checks pass
- [ ] Verified in the app

#### US-014: Claude gives Codex tasks
**Description:** As a user, I want Claude to hand a task to Codex and get the result back.

**Acceptance Criteria:**
- [ ] Claude starts a task in the background, is told when it ends and reads the result and new images
- [ ] A task whose process dies counts as finished, with a reason
- [ ] Checks pass
- [ ] Verified in the app

#### US-015: Everything comes back after a restart
**Description:** As a user, I want shellrunner to start with my computer and put every agent back
where it was.

**Acceptance Criteria:**
- [ ] Autostart is on by default and can be switched off in the settings
- [ ] With autostart on, shellrunner starts at login and restores without any click, also if the
      window is never opened
- [ ] Every terminal comes back in its workspace, pane and tab, in its folder
- [ ] Where Claude ran, the same session is resumed with the same account
- [ ] Nothing continues on its own: a resumed agent waits for the user, also if it was working before
- [ ] Codex sessions are resumed the same way
- [ ] The same happens after a crash or a restart of the session host
- [ ] A session that cannot be resumed leaves a shell in its folder and says why
- [ ] A Claude that never showed a conversation (only started, or only its resume list opened) is no
      reason for an error: the last conversation of that terminal is resumed, or else Claude starts anew
- [ ] Tested with a real reboot on both systems
- [ ] Checks pass

### Milestone 4: Devices in a group

Typical use: a MacBook works in the terminals of the Windows PC at home, and the other way round.

#### US-016: Remote control by the devices of the group over Tailscale
**Description:** As a user, I want my own devices to reach shellrunner, and nobody else.

**Acceptance Criteria:**
- [ ] Remote control is off until switched on in the settings, a code is shown or the computer joins a
      group; the app calls it "Remote control" everywhere
- [ ] The session host listens only on the computer's Tailscale address; without Tailscale it says so
      and listens nowhere
- [ ] A device joins with a 6-digit code, also shown as a QR code with the address; the code works
      once, expires after 5 minutes and stops after 5 wrong tries
- [ ] Every connection proves the private key of a group member; web pages are rejected
- [ ] Members are listed with last use; removing one cuts its connection at once
- [ ] While remote control is on, the app keeps a Windows computer from going to sleep; on macOS the
      sidebar switch alone decides
- [ ] On macOS the sidebar switch keeps the computer awake with the lid closed and also keeps the
      screen from dimming, switching off and locking by itself; it stays on after quitting the app
      and is restored after a restart while the switch is on
- [ ] Checks pass
- [ ] Verified in the app

#### US-017: Remote protocol
**Description:** As a remote client, I need to list, attach to and control terminals.

**Acceptance Criteria:**
- [ ] A client gets workspaces, panes and tabs with name, folder, agent status and waiting mark, the
      account limits, and every change to them
- [ ] Attaching shows the recent history, then what is new
- [ ] Input from a client counts as the user's input, also for the rules about unsent text
- [ ] A client can open and close terminals; the window shows it right away
- [ ] A client gets each agent's conversation as messages (user, agent, tool call) and new ones as
      they are written, and for a plain shell its output as text
- [ ] A client gets the questions an agent asks on screen (permissions, menus) with their choices
- [ ] A phone never changes the size of a terminal
- [ ] The protocol has a version; an app that is too old gets a clear message
- [ ] Works with the window closed
- [ ] Checks pass

#### US-023: Devices form a group
**Description:** As a user, I want to add a device once and have it work with all my computers.

**Acceptance Criteria:**
- [ ] A computer shows a 6-digit code; a device that enters it joins that computer's group, which the
      first invitation creates
- [ ] Without any further step the new member reaches every computer of the group, and every computer
      of the group reaches the others
- [ ] A computer that was off learns of new and removed members when it is on again; a new member
      is let in by it as soon as it has heard of that member
- [ ] A device is in exactly one group; to join another it leaves first
- [ ] The settings have one tab "Devices" for remote control, the group and everything about sharing
      setups; there is no tab of its own for syncing
- [ ] Under "Your group" this computer comes first. "Add a device" sits in the same row as the
      heading; rows are compact and carry no explaining text beyond what cannot be seen otherwise
- [ ] The own computer's name can be changed in the settings and the other computers show the new one
- [ ] Computers invite and remove members and can leave; a phone invites (through a computer) and
      leaves, but cannot remove others
- [ ] A removed member is cut off at once by every computer that is on, and by the others when they
      are on again; it never comes back without a new code
- [ ] Both computers of a join say so and show the comparison of their setups
- [ ] The window and the settings show every member, computers as online or offline with when they
      were last seen; offline within 6 seconds after its session host is gone
- [ ] A computer with another protocol version says that it needs an update
- [ ] No member can act as another one or change another one's entry
- [ ] Pairings and groups of earlier builds are dropped
- [ ] The group works with the window closed
- [ ] Two installed builds, also Windows and macOS, join and link; a failed join or link says which
      step failed and why (not reachable, wrong code, other version, not a member)
- [ ] Checks pass
- [ ] Verified in the app

#### US-024: Use another computer's terminals
**Description:** As a user, I want to work in the terminals of my other computer from this window.

**Acceptance Criteria:**
- [ ] The sidebar lists the workspaces of every online computer under its name
- [ ] Its terminals show their history and new output, and take input
- [ ] Workspaces and tabs can be opened and closed there; closing a running agent asks first
- [ ] Members of the group can be renamed here; the own workspaces carry this computer's name once
      the group has another member
- [ ] A terminal has the size of the computer that last focused it or typed into it, and every view
      shows that size
- [ ] Its agents' waiting marks and notifications show here too
- [ ] A computer never passes on the terminals of a third one
- [ ] Browser tabs of another computer are named, not shown
- [ ] Checks pass
- [ ] Verified in the app

#### US-025: Claude Code and Codex are the same on every computer
**Description:** As a user, I want my instructions, agents, skills, plugins and tools on every
computer without copying them.

**Acceptance Criteria:**
- [ ] The computers of a group can always compare; there is no switch for sharing, and joining says
      what is shared. Phones and devices outside the group cannot
- [ ] Comparing comes first: joining copies nothing. Syncing automatically is its own switch, off by
      default; it and "Compare" are in the Devices settings
- [ ] With more than two computers, the comparison is with one chosen computer of the group and writes
      only there and here; syncing automatically pulls from every computer that is on
- [ ] The values of `env` and `headers` of MCP servers are masked in a comparison
- [ ] Line ends and a byte order mark alone are no difference
- [ ] Synced: `CLAUDE.md`, subagents, commands, skills and output styles of `~/.claude`; `AGENTS.md`
      and skills of `~/.codex`; user MCP servers; enabled plugins and their marketplaces, which Claude
      Code then installs itself
- [ ] Synced from Codex's `config.toml`, keeping the rest of the file: MCP servers, plugins and
      marketplaces. What the Codex app sets up itself (its own servers, local marketplaces and their
      plugins) stays
- [ ] Never synced: logins, prompt history, other settings, hooks, shellrunner's own MCP entry, plugin
      caches and what Claude Code syncs from claude.ai
- [ ] An MCP server or marketplace that only works on the other system is not copied and is named
- [ ] A change on one side travels; a deletion travels unless the other side changed the entry
- [ ] Syncing automatically, changed on both sides: the newer one wins, the other is kept in shellrunner's data folder and
      named
- [ ] What gets overwritten or deleted is backed up
- [ ] Nothing is written through a link; the content of a linked skill is sent
- [ ] A change reaches every Claude account of the receiving computer that has not changed it itself
- [ ] Phones cannot read any of it
- [ ] Checked once with a real skill folder (several files), a plugin with its marketplace and an MCP
      server, for Claude Code and for Codex: made on one computer, compared, taken over on the other,
      changed there, taken back, and deleted on both; between Windows and macOS (the Mac is reached
      through the Mac's own shellrunner agent)
- [ ] Checks pass
- [ ] Verified in the app

### Milestone 5: Public release

#### US-020: Signed releases with auto-update
**Description:** As a user, I want to install and update shellrunner without warnings.

**Acceptance Criteria:**
- [ ] A version tag builds a Windows installer and a universal macOS app, after checks passed
- [ ] The Mac app is signed with a Developer ID and notarized; the Windows installer is unsigned for
      now, and the README says what Windows will show
- [ ] Both are started in a smoke test before publishing; a live check follows
- [ ] Installed apps update themselves; the session host restarts by itself and the terminals keep
      running (US-027); only a replaced keeper asks first and lists running agents
- [ ] Rollback is documented

#### US-022: A first start that explains itself
**Description:** As a new user, I want to know what is missing and what the app changes.

**Acceptance Criteria:**
- [ ] Missing requirements are named with how to install them
- [ ] The app offers to allow the shellrunner tools in each account and adds the permissions itself
      if the user agrees
- [ ] Before the first change to account folders the app says what it will change and asks
- [ ] The README covers install on both systems and says that reading the login token and switching
      accounts automatically may conflict with the providers' terms
- [ ] Checks pass
- [ ] Verified in the app

### Milestone 6: The iPhone

Starts after the first release of Windows and macOS.

#### US-018: iOS app with all computers
**Description:** As a user, I want to see all my computers and their agents on the iPhone.

**Acceptance Criteria:**
- [ ] Native Swift app; joins the group by scanning a computer's QR code or typing its code, sees all
      its computers at once and keeps its private key in the Keychain
- [ ] Can invite another device and can leave the group; cannot remove others
- [ ] Shows every computer as online or not reachable, with workspaces, agent status and limits
- [ ] Reconnects by itself after the background or a network change
- [ ] Builds and tests pass in CI; tried on a real iPhone against a Mac and a Windows PC

#### US-019: Chatting with an agent on the iPhone
**Description:** As a user, I want to read and steer an agent on the phone as in a chat, without a
squeezed terminal.

**Acceptance Criteria:**
- [ ] The view looks like a terminal (dark, monospace) but is a chat: wrapped messages and an input
      field, in an interface made for the phone, not a mirror of the desktop terminal
- [ ] Lines wrap to the screen; code and tables scroll sideways inside their block
- [ ] Tool calls are one line each and open on tap
- [ ] A permission question or menu shows as buttons; Esc and Shift+Tab are one tap away
- [ ] Messages can be typed, pasted and dictated; the working state of the agent is visible
- [ ] A plain shell shows its output as wrapped text and takes commands
- [ ] Terminals, tabs and workspaces can be opened and closed; closing a running agent asks first
- [ ] Tests turn recorded real sessions and terminal output into the expected chat items
- [ ] Tried on a real iPhone with a long answer, a permission question, a menu and a resumed session
- [ ] Builds and tests pass in CI

#### US-021: iOS release
**Description:** As a user, I want to install the iOS app without building it.

**Acceptance Criteria:**
- [ ] The app lives in `ios/` in this repository
- [ ] A version tag uploads a build to TestFlight; no App Store release for now
- [ ] Rollback is documented

#### US-028: Compare and decide
**Description:** As a user with two computers, I want to see in one glance what differs, take what I
want and leave the rest as it is.

The dialog answers three questions, and nothing else is on screen until asked for: what needs me,
what can come along, and what will happen.

**What needs me**
- [ ] The title names the other computer; "this computer" is the only other name on screen
- [ ] Differences are grouped by what the user can do, in this order: "Needs your decision" (changed
      on both sides, or deleted on one), "From <name>" (new or changed only there), "To <name>" (new
      or changed only here), "Cannot sync"
- [ ] An entry is one line: the icon of Claude Code or Codex, its name, its kind and a short state
      ("New", "Changed", "Different on both", "Deleted on <name>", "Some files deleted on <name>", or
      why it cannot sync)
- [ ] The first entry is open at once

**What I can take**
- [ ] A checkbox takes an entry of "From <name>" or "To <name>"; the checkbox of a group takes the
      group. An entry that needs a decision has no checkbox
- [ ] Nothing is preselected. "Apply selected" changes exactly what the user chose, so anything can
      stay different between the computers; an entry that changed since the comparison is left alone
- [ ] "Apply all" also takes everything in "From <name>" and "To <name>"; it never deletes and never
      decides for the user. Both buttons name their number of changes

**Looking closer**
- [ ] The open entry says in one line why it differs and offers its choices in one row, in words:
      "Copy here" or "Copy to <name>" when only one computer has it, "Use this computer's" or "Use
      <name>'s" when both do, and "Delete here", "Delete on <name>" or "Delete on both". One click
      chooses, a second undoes it
- [ ] One sentence says what the choice will do ("Replaces it here."), or that the entry stays as it
      is; a choice that cannot be made is disabled and says why
- [ ] Files that both computers have show side by side, each column headed with its computer and its
      number of lines the other lacks; a colour is never the only carrier of this. A file only one
      computer has shows alone
- [ ] A chosen choice shows on the entry's line

**What will happen, and the rest**
- [ ] The footer says what "Apply selected" will do per computer, and that backups are kept when
      something is replaced or deleted
- [ ] A search finds entries by name; identical entries and what is found but not synced, with the
      reason, are one click away and otherwise out of sight
- [ ] Without a second computer the dialog lists what was detected
- [ ] Checks pass
- [ ] Verified in the app

## 4. Functional Requirements

| ID | Requirement |
| --- | --- |
| FR-1 | Workspaces in a sidebar with name, account, pinning, rename and context menu |
| FR-2 | A workspace is a tree of split panes; every pane has its own tabs |
| FR-3 | One shell per system: PowerShell on Windows, zsh on macOS |
| FR-4 | Terminals belong to a terminal keeper, not to a window, pane or session host, and survive closing, updating and crashes of the window and of the host |
| FR-26 | The background processes are visible in the settings and from the command line, and can be restarted (terminals stay) or quit completely; they end by themselves when nothing needs them |
| FR-5 | Browser tabs with address bar; terminal links open there |
| FR-6 | A finished or waiting agent is marked and, if the window is not in front, raises a system notification |
| FR-7 | Several Claude Code and Codex accounts, found automatically, added in the app, never deleted |
| FR-8 | Each workspace runs with its own Claude account |
| FR-9 | The app fetches the limits itself: per account on demand at most once a minute, in the background every 5 minutes, 10 minutes pause after "too many requests"; it never refreshes a token |
| FR-10 | Limits that Claude Code passes to a statusline may be read as an extra source (low priority) |
| FR-11 | Every Claude Code conversation, with what belongs to it, can be resumed from every Claude account |
| FR-12 | At a limit or on request, the session continues on another allowed account without input |
| FR-13 | Agents find each other, exchange messages and read transcripts, across workspaces and the computers of the group, and know each other's operating system |
| FR-14 | Claude can give Codex a task and get its result |
| FR-15 | Nothing is ever typed into a terminal that holds unsent input |
| FR-16 | Remote control is optional, only over Tailscale, only for members of the group, each removable |
| FR-17 | One iOS app connects to several computers, shows their agents as chats in a terminal look, and opens and closes terminals |
| FR-18 | The app updates itself |
| FR-19 | With autostart (on by default), shellrunner starts at login and resumes every agent session in its place, without continuing its work |
| FR-20 | While remote control is on, a Windows computer does not go to sleep on its own; on macOS only the sidebar switch keeps it awake |
| FR-21 | Own devices form one group: a code adds a device to all of it, and computers show whether the others are online |
| FR-22 | The terminals of another computer in the group can be used from this one, in the size of whoever uses them |
| FR-23 | Instructions, agents, skills, plugins and MCP servers of Claude Code and Codex are synced between the computers of a group, after consent |
| FR-24 | A comparison of setups always names both computers and offers three outcomes per entry, in words: this computer's version, the other's, or deletion |
| FR-25 | A development build and an installed shellrunner can run side by side without sharing data, host, port or window data; neither's terminals end because of the other |

## 5. Non-Goals

- No other shells than PowerShell and zsh
- No Linux version, no Android or web client
- No agents other than Claude Code and Codex
- No own login flow and no token refresh
- No cloud sync (computers sync directly with each other), no own account system, no telemetry
- No relay server and no remote access outside Tailscale
- Sessions and transcripts are not copied between computers: each computer keeps its own, another one
  only shows and controls them
- Project files are not synced, so neither are a project's `CLAUDE.md` or `AGENTS.md` (git carries
  them) nor Claude Code's per-project memory
- No remote view of browser tabs, no file manager or editor in the iOS app
- The iOS app runs no terminals itself and does not wake a sleeping computer
- Running programs do not survive a reboot or logout; agent sessions are resumed instead

## 6. Design Considerations

- Dark and calm, one brand accent, flat sections separated by thin lines, no cards in the sidebar;
  tokens, components and brand as in `design-system.md`. Lucide icons, plus the Claude and Codex icons.
- Interactive controls are built on Base UI and Tailwind; layout and domain views do not need it.
- macOS uses its own window buttons, Cmd shortcuts and key hints.
- The iOS app is built around one list: computers, their workspaces, and which agent is waiting. One
  tap opens the chat.

## 7. Technical Considerations

- Tauri 2, Rust, React with TypeScript, Base UI, Tailwind, xterm.js, `portable-pty` (ConPTY on Windows).

- WKWebView on macOS differs from WebView2: terminal rendering and child web views are early risks.

### Session host

- Daemon mode of the same program, started at login (logon task on Windows, LaunchAgent on macOS).
  WezTerm's multiplexer server is a precedent.
- On Windows the host and the keeper run from their own copies of the program, so updates are not
  blocked, and outside the window's process tree and job object, so killing the window does not end
  them.
- Programs in a terminal end with the process that owns it, the keeper. It does as little as
  possible (start, write, resize, stop, keep the last output, report) and its protocol is small,
  versioned and kept stable. Everything that changes often lives in the host, which can therefore
  be replaced at any time; a new host replays the keeper's output into its terminal emulator and
  asks full-screen programs to redraw.
- Everything that writes to a terminal goes through the host, which therefore also tracks unsent
  input and runs handover and messages.
- Showing a terminal again needs a headless terminal emulator in the host, since replaying raw output
  can garble full-screen interfaces. Try this early.

### Restoring sessions

- The session host saves per terminal, as things change and not only on shutdown: its place, folder,
  account, agent and session id. Claude Code's hooks report the session id.
- A Claude session is resumed with `claude --resume <id>` from the folder it was started in.
- Codex has no hooks, so its session id has to come from its session files. Check this early.
- Nothing runs before the user is logged in, so after an unattended reboot the phone sees the computer
  only after login.

### Remote control

- Remote control means running any command on the computer: group membership, tokens and binding to the
  Tailscale address are required.
- The computer has to be on and awake with the user logged in.
- A MacBook with its lid closed sleeps unless it is on power with an external display. The sidebar
  has a switch for `pmset disablesleep`; it asks for the administrator password. With it on, a
  `caffeinate -d -i` of its own holds the display and the idle system, so the screen neither dims
  nor locks by itself; the switch restores it after a restart. Off, the app holds nothing and the
  Mac's own settings apply, so it can sleep and the remote devices cannot reach it.
- iOS will probably refuse unencrypted WebSocket connections to Tailscale names. Check this early;
  `tailscale cert` is the likely way.

### Chat on the iPhone

- The text comes from the agent's own records, not from the screen: Claude Code's session transcript
  (the host knows its path from the hooks), Codex's session files, and for a plain shell the host's
  terminal emulator without control codes. The phone does the wrapping.
- Transcripts are written when a message is complete, so the working state comes from the hooks.
- Questions and menus are only on screen. The host has to recognize them there; this changes with
  versions of Claude Code and needs the recorded fixtures.
- Sending a message types the text and then Enter separately: Claude Code treats a chunk that ends
  in a line break as a paste.

### Between computers

- MCP server definitions can hold API keys; with sync on they travel to the other computers of the
  group over Tailscale.
- Every device has one token of its own; the computers share the member list with the tokens' hashes,
  without a server. A computer that is off when a member is removed lets it in until it has heard of
  the removal.
- A device's token is kept in shellrunner's data folder, not in a keychain.

### Claude Code and Codex

- Claude Code deletes old session data itself (`cleanupPeriodDays`, 30 days unless set). With shared
  folders, the account with the shortest period decides for all.
- Anthropic's rules for Claude Code
  ([legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)) say that developers
  may not collect, store or intermediate Claude.ai credentials or session tokens. Reading the stored
  token to fetch limits (US-009) can fall under this. Decided: shellrunner reads it anyway and
  accepts the risk.
- The same page says the advertised limits assume ordinary, individual usage. Automatic rotation
  between accounts is not named there. Decided: it stays automatic, and the risk is documented.
- The limit endpoints are not public APIs and can change without notice.
- On macOS, Claude Code keeps its login in the Keychain.
- On Windows, Claude Code runs hooks in Git Bash, so Git for Windows is a requirement.

## 8. Success Metrics

- Account limits show within one minute after install, with no configuration.
- A handover finishes without input in 10 of 10 test runs on each system.
- From opening the iOS app to typing into a waiting agent takes less than 10 seconds.
- A device outside the group gets no data and can send no input.
- Installing on a clean Mac shows no security warning.
- After a reboot, every agent session is back in its place without a click.
- No release reaches users without green checks and a smoke test.
