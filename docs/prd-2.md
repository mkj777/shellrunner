# PRD 2: shellrunner on the iPhone, and limits across computers

## 1. Introduction

This PRD continues [`prd.md`](prd.md). **`prd.md` is no longer changed.** New and changed
requirements go here.

What `prd.md` says still holds, with these exceptions:

- Its milestone 6 (US-018, US-019, US-021) is replaced by the iPhone stories below.
- Two criteria of US-013 are replaced by US-038: that an idle Claude is woken only if its input is
  untouched, and that the receiving terminal shows who wrote what.
- Its non-goal "no relay server and no remote access outside Tailscale" gets one exception: the
  iPhone's notifications go through a push relay of the project and Apple's push service (US-033).
  Terminals and data still travel only over Tailscale.

This PRD covers two things. Every computer of the group fetches the limits on its own today, although
several of them often use the same accounts. And the iPhone can join a group by protocol, but there
is no app yet to read and steer the terminals with.

## 2. Goals

- A limit fetched on one computer shows on every other computer that uses the same account, without
  another request.
- From the iPhone, every terminal and agent of every own computer can be read comfortably and
  steered, and new terminals can be opened.
- The iPhone says when an agent waits or is done, also while the app is closed, without the user
  setting anything up for it.
- Before connecting a device, everyone knows that Tailscale is needed and whether it is ready.

## 3. User Stories

"Checks pass" and "Verified in the app" mean what they mean in `prd.md`. "Checks pass on iOS" means
the iOS app builds and its tests pass in CI. The iOS app is built and tried on the MacBook and a real
iPhone.

### Milestone 7: Limits across computers

#### US-029: Limits reach the other computers when they change
**Description:** As a user with several computers, I want every one of them to show the newest
limits of my accounts.

**Acceptance Criteria:**
- [ ] Two computers have the same account when both are logged in to the same login of the same
      provider, whatever the account folder is called on each
- [ ] When a computer gets new values for an account, by request or from a statusline, every online
      computer of the group with that account shows them within 5 seconds
- [ ] A computer that comes online gets the newest values the others have
- [ ] The value fetched last wins; an older one never replaces a newer one
- [ ] A received value counts as fetched: the computer does not request the same account again
      before its own request budget would allow it after such a fetch
- [ ] A limit whose reset time has passed shows 0%, also for a received value
- [ ] A computer shows only its own accounts; accounts that only others have do not appear
- [ ] Only percentages, reset times, the time of the fetch and a fingerprint of the login travel;
      never a token, a name or an e-mail address
- [ ] Works with the window closed
- [ ] Checks pass
- [ ] Verified in the app with two computers

### Milestone 8: The iPhone

#### US-030: iOS app with all computers
**Description:** As a user, I want to see all my computers and their agents on the iPhone.

**Acceptance Criteria:**
- [ ] Native Swift app; joins the group by scanning the QR code a computer shows, so no address or
      code has to be typed, sees all its computers at once and keeps its private key in the Keychain
- [ ] Can invite another device and can leave the group, also when no computer can be reached; cannot remove others
- [ ] Shows every computer as online or not reachable, with its workspaces and the status of every
      agent; waiting agents are marked
- [ ] Shows the limits each computer sends it, updated as soon as that computer has newer ones; the
      phone fetches none itself
- [ ] Reconnects by itself after the background or a network change
- [ ] Before the first code is scanned, the app says that Tailscale has to be on, signed in
      to the same Tailscale account as the computers
- [ ] When no computer can be reached, it says the same instead of only "not reachable"
- [ ] An app that is too old for a computer's protocol says so
- [ ] Checks pass on iOS
- [ ] Tried on a real iPhone against a Mac and a Windows PC

#### US-031: Read and steer a terminal
**Description:** As a user, I want to read and steer an agent on the phone as in a chat, without a
squeezed terminal.

**Acceptance Criteria:**
- [ ] The view looks like a terminal (dark, monospace) but is a chat: wrapped messages and an input
      field, in an interface made for the phone, not a mirror of the desktop terminal
- [ ] The history is there on opening, and new messages appear as they are written
- [ ] Lines wrap to the screen; code and tables scroll sideways inside their block
- [ ] Tool calls are one line each and open on tap
- [ ] A permission question or menu shows as buttons; Esc and Shift+Tab are one tap away
- [ ] Messages can be typed, pasted and dictated; the working state of the agent is visible
- [ ] A plain shell shows its output as wrapped text and takes commands, also Ctrl+C
- [ ] The phone never changes the size of a terminal
- [ ] Tests turn hand-written sessions and terminal output in the original format into the expected
      chat items
- [ ] Checks pass on iOS
- [ ] Tried on a real iPhone with a long answer, a permission question, a menu and a resumed session

#### US-032: Open and close terminals
**Description:** As a user, I want to start new work from the iPhone.

**Acceptance Criteria:**
- [ ] A new terminal or tab opens in any workspace of any online computer
- [ ] A new workspace opens a terminal at once, on the computer chosen at the top or else asked
      for, in the folder set for that computer in the settings
- [ ] Terminals, tabs and workspaces can be closed; closing a working agent asks first
- [ ] The computer's window shows every change right away, and it works with the window closed
- [ ] Checks pass on iOS
- [ ] Verified in the app

#### US-033: Notifications on the iPhone
**Description:** As a user on the road, I want to hear when an agent needs me.

**Acceptance Criteria:**
- [ ] The iPhone gets a notification when an agent finishes a turn, asks a question or hits a limit,
      also while the app is closed
- [ ] It names the computer, the workspace and what happened; no message text, command or path
- [ ] A tap opens that agent's chat
- [ ] No notification for a terminal shown in a window that got input within the last minute
- [ ] Notifications can be switched off on the iPhone, per computer
- [ ] The visible text of the push itself is only "An agent needs you"; computer, workspace and what
      happened come from the decrypted content
- [ ] Nobody enters a key or token: allowing notifications on the iPhone is all there is to do
- [ ] A computer sends through the project's push relay (US-036); the content is encrypted for that
      iPhone, so neither the relay nor Apple can read it
- [ ] When the relay or the internet cannot be reached, everything else works as before
- [ ] A removed iPhone gets no further notification
- [ ] Checks pass
- [ ] Checks pass on iOS
- [ ] Tried on a real iPhone with the app closed, from a Mac and a Windows PC

#### US-036: Push relay
**Description:** As a maintainer, I want one small service that passes notifications to Apple, so
that no user needs a key.

**Acceptance Criteria:**
- [ ] The relay lives in `relay/` in this repository and alone holds Apple's push key, as a secret
      of its host
- [ ] It takes a push address and an encrypted content, sends them on for the project's iOS app only
      and stores and logs neither
- [ ] It limits how often one push address can be used and rejects oversized requests
- [ ] It is deployed by CI after the checks, followed by a test call; rolling back is documented
- [ ] Checks pass

#### US-034: iOS release
**Description:** As a user, I want to install the iOS app without building it.

**Acceptance Criteria:**
- [ ] The app lives in `ios/` in this repository
- [ ] A version tag uploads a build to TestFlight; no App Store release for now
- [ ] Rollback is documented

### Milestone 9: Tailscale is said before it is needed

#### US-035: Devices tab, pairing and first start name Tailscale
**Description:** As a user, I want to know that devices only connect over Tailscale before I try and
fail.

**Acceptance Criteria:**
- [ ] The "Devices" tab of the settings, the dialog with the pairing code and the first start say that
      devices connect over Tailscale and only when signed in to the same Tailscale account
- [ ] The "Devices" tab says whether Tailscale on this computer is ready, not running or not
      installed, before anything is connected, and notices a change while it is open
- [ ] When it is not installed, the command to install it is shown and can be copied
- [ ] While it is not ready, "Add a device" and "Join group" are disabled
- [ ] No text calls Tailscale something only the iPhone needs
- [ ] The same on Windows and macOS; the iPhone's part is in US-030
- [ ] Checks pass
- [ ] Verified in the app

### Milestone 10: Agents start other agents

#### US-037: An agent opens a new session
**Description:** As a user, I want an agent to start another agent, on this computer or another one
of the group, so that I do not have to open a terminal and pass the task on myself.

**Acceptance Criteria:**
- [ ] A folder that another of the accounts trusts is trusted for the new agent as well; if none
      does, the answer says that Claude asks there first and the terminal is marked as waiting
- [ ] A tool starts a Claude Code session with a task, in a folder, on this computer or a named one
      of the group; without a name of a computer it is this one, without a folder the caller's own
- [ ] It opens as a new workspace there, visible at once, also with the window closed, and works
      on the task without any input
- [ ] An account can be named; otherwise the one with the most room is used
- [ ] The tool returns the id of the new agent, which takes messages like any other
- [ ] A folder that does not exist, an unknown account or computer, an unreachable computer, or one
      without shellrunner's hooks give a clear error and start nothing
- [ ] A computer with "Agents of other computers" switched off starts nothing for others
- [ ] The new session has the user's usual permissions; nothing is skipped or allowed for it
- [ ] Checks pass

#### US-038: A message starts the agent at once
**Description:** As a user, I want a message to another agent to be worked on right away, without me
going there.

**Acceptance Criteria:**
- [ ] An idle agent whose input is empty starts on the message within 3 seconds
- [ ] Whether the input is empty is read from what the terminal shows; keys that leave no text
      (Shift+Tab, arrows left and right, Backspace, Esc) never hold a message back
- [ ] Suggestions and placeholders in the input do not count as text
- [ ] Nothing is typed while a menu or a question shows in place of the input
- [ ] A busy agent gets the message at the end of its turn, or as soon as it is idle
- [ ] Text the user has typed and not sent is never sent or changed; the message then goes along
      with it, or follows as soon as the input is empty
- [ ] No notice, hint or waiting mark about the message appears anywhere in the window
- [ ] The same holds for messages from other computers
- [ ] Checks pass
- [ ] Verified in the app

#### US-039: Every window shows the terminal as it is
**Description:** As a user, I want to move between terminals and computers without leftovers, gaps or
cut lines on the screen.

**Acceptance Criteria:**
- [ ] A window that is drawn anew while output is running shows the same as one that saw all of it,
      wherever in the output the drawing happens
- [ ] Making a terminal narrower or lower and back loses no text and no colors; long lines wrap and
      come together again, and the cursor stays at its place in the text
- [ ] A window applies a change of size exactly between the output written before and after it
- [ ] After any change of size or of who drives the terminal, every window shows the host's screen
- [ ] Switching between any number of terminals leaves no fragments or gaps on the screen
- [ ] Keys and requests of the window reach the host in the order they were sent, however busy the
      computer is
- [ ] Checks pass
- [ ] Verified in the app

#### US-040: Every entry in the sidebar says where it is
**Description:** As a user, I want every workspace and detached terminal to have a second line, so the
list reads evenly.

**Acceptance Criteria:**
- [ ] A workspace and a detached terminal name the GitHub repositories they are in
- [ ] Without one they say "No repository"
- [ ] The workspaces of other computers do the same
- [ ] Checks pass
- [ ] Verified in the app

#### US-041: Workspaces are ordered by dragging
**Description:** As a user, I want to drag workspaces in the sidebar into my own order.

**Acceptance Criteria:**
- [ ] Dragging a workspace of this computer up or down moves it there, and a line shows the place
- [ ] Pinned workspaces stay above the others
- [ ] The order survives a restart
- [ ] A click, a double click and a middle click work as before
- [ ] Checks pass

#### US-042: OpenCode is an agent like Claude and Codex
**Description:** As a user, I want OpenCode in a terminal to show, notify and come back like the other
agents.

**Acceptance Criteria:**
- [ ] A terminal running OpenCode shows its mark, and a dot while it works
- [ ] When it is done or asks for a permission, the terminal is marked and notifies
- [ ] After a restart its session is resumed
- [ ] The setup adds the plugin to OpenCode, and removing the setup takes it out
- [ ] Checks pass

#### US-043: Closing asks only about work
**Description:** As a user, I want to be asked before closing only when an agent is really working.

**Acceptance Criteria:**
- [ ] A workspace or tab whose agent waits for input closes without a question
- [ ] One whose agent works or waits for a permission asks first
- [ ] Checks pass

#### US-044: The limits stay out of the way
**Description:** As a user, I want the limits closed until I look at them.

**Acceptance Criteria:**
- [ ] The limits are one box that opens over the list on hover or keyboard focus
- [ ] Closed, it names every account with a window of 85 % or more, and a forecast that is tight
- [ ] Checks pass

#### US-045: Plus offers where to work
**Description:** As a user, I want to pick a recent project when I open a workspace, so I need not
change into its folder myself.

**Acceptance Criteria:**
- [ ] The plus button shows a picker in the main area: a plain terminal, a folder to choose, and the recent GitHub projects, other projects and folders
- [ ] GitHub projects show the GitHub mark and `owner/repo`; a project opens at its root
- [ ] Recent means where a terminal of this computer has worked; folders that are gone are left out, and the list survives a restart
- [ ] The plain terminal is chosen at first, so Enter opens one as before; Escape closes the picker
- [ ] Checks pass
- [ ] Verified in the app

#### US-046: The coffee switch on Windows
**Description:** As a user, I want to keep my Windows computer awake from the sidebar, as on the Mac.

**Acceptance Criteria:**
- [ ] The sidebar has the coffee switch on Windows too
- [ ] On, the computer and its screen stay on, also with the window closed and after an update; off, its own settings apply
- [ ] Checks pass

#### US-047: The settings say what is missing
**Description:** As a new user, I want to know what to install and what to type, so I do not guess.

**Acceptance Criteria:**
- [ ] Without PowerShell 7 the general settings recommend it and give the command that installs it
- [ ] The device settings say that Tailscale is needed to connect devices, on every one of them, the iPhone included
- [ ] Adding an account asks for a name used only inside shellrunner
- [ ] Checks pass

#### US-048: Closing the window asks
**Description:** As a Windows user, I want to say what closing does, so no terminal keeps running
without my knowing.

**Acceptance Criteria:**
- [ ] Closing the window asks: keep shellrunner in the tray, quit completely, or cancel
- [ ] The question says that open terminals only close when shellrunner is quit completely
- [ ] In the tray a click opens the window again, and the icon's menu quits shellrunner
- [ ] Starting shellrunner again shows the waiting window
- [ ] Checks pass

#### US-049: A terminal that switches accounts is covered
**Description:** As a user, I want to see that shellrunner is switching accounts and not be able to
disturb it, so a key pressed by accident does not break the resume.

**Acceptance Criteria:**
- [ ] While shellrunner types the switch itself, the terminal is covered by an animation naming the account
- [ ] Input to that terminal is ignored meanwhile, from every window and device
- [ ] A question only the user can answer, such as trusting the folder, is not covered
- [ ] Checks pass

#### US-050: Computers fold away and the sidebar's buttons sit at the bottom
**Description:** As a user, I want each computer's line to hold what belongs to it and the rest out of
the way.

**Acceptance Criteria:**
- [ ] A click on a computer's line folds its workspaces away and back; folded, it still shows what waits or works
- [ ] This computer's plus sits in its line, as with other computers, also without any other computer
- [ ] Plus offers a browser next to the terminal
- [ ] Settings and the coffee switch are at the bottom left, the sidebar button at the bottom right
- [ ] Checks pass

#### US-051: Workspaces say when they were last worked in
**Description:** As a user, I want to see which workspaces I am busy with.

**Acceptance Criteria:**
- [ ] Each workspace shows how long ago someone typed or an agent worked in it
- [ ] One untouched for a day is clearly dimmed until pointed at; selected, working and waiting ones never are
- [ ] A light runs behind a workspace while something works in it
- [ ] Checks pass

#### US-052: A prompt waits for the limit to end
**Description:** As a user with one account, I want to keep prompting when a limit is reached, and have
the prompt go out by itself once the limit is over.

**Acceptance Criteria:**
- [ ] With the 5-hour or the 7-day limit of an agent's account reached and no other account allowed to
      take over, Enter in that terminal is held back; the text stays in the agent's input
- [ ] The terminal says when the prompt will be sent, and offers "Send now" and "Cancel"
- [ ] Shortly after the limit resets the Enter is pressed and a notification says so; when another limit
      is still reached, the wait goes on until that one ends
- [ ] Ctrl+C takes the prompt back; a prompt sent from the iPhone is held the same way
- [ ] An Enter in a menu or dialog, on an empty input or in a shell is never held
- [ ] With another account that may take over, nothing is held: the session moves as before
- [ ] Checks pass

#### US-053: The Claude desktop app talks to the terminals
**Description:** As a user, I want to add shellrunner to the Claude desktop app with one click, so it can
see and message the agents in my terminals.

**Acceptance Criteria:**
- [ ] Settings show "Claude desktop app" with Add or Remove, only where the app is installed
- [ ] Adding writes shellrunner's MCP server into the app's settings and keeps every other entry; a
      settings file that is not valid JSON is left alone
- [ ] The app lists the agents, reads their transcripts, messages them and starts a Claude Code session in
      a folder it names
- [ ] Checks pass

#### US-054: Agents orchestrate each other
**Description:** As an agent, I want to know what the others do and to steer them, so that I can run
several without the user relaying between them.

**Acceptance Criteria:**
- [ ] `subscribe` wakes an agent with a message when another one finishes, asks, hits a limit or ends;
      once by default, repeating on request; `start_agent` can subscribe at once; two agents that watch
      each other do not wake each other endlessly
- [ ] `list_agents` says whether an agent waits for a permission, a question or something unknown, and
      for how long; Codex never says what it waits for
- [ ] `account_limits` shows usage, resets and forecast of every account and never a token
- [ ] `agent_details` shows last answer, last typed prompt, branch, uncommitted files, unpushed commits and
      the open pull request, null where unknown
- [ ] `control_agent` stops a turn, renames a workspace or tab, and asks the user to close an agent; nothing
      closes without the user's answer
- [ ] `start_agent` can open its own git worktree on a new branch and never overwrites or deletes anything
- [ ] All of it also reaches agents of the group's other computers
- [ ] Checks pass

#### US-055: Agents plan with the limits of every account
**Description:** As an agent, I want to know how much of each account's limits is left and when they reset, so
that I can plan my work, including for the next reset.

**Acceptance Criteria:**
- [ ] Claude Code gets one short line for all accounts at the start of a session, and again before a prompt only
      when an account crossed 50, 75, 90 or 100 percent, reset, or its weekly forecast changed
- [ ] The Claude desktop app's `account_limits` answers in sentences that read well aloud
- [ ] The settings can name a main account and a reserve (default 25 percent of its 5-hour and weekly limit);
      new tasks and takeovers use the other Claude accounts first, the main one only above its reserve, Codex
      only where its "Takes over" is on; when none is left the prompt is held until the reset
- [ ] Checks pass

#### US-055: Agents know the limits
**Description:** As an agent or the voice chat of the Claude desktop app, I want to know how much of every
account is left, so that I can plan the work until the next reset.

**Acceptance Criteria:**
- [ ] A new agent gets one short line per account (used, time to reset, when the week runs out) at its start
      and later only when a threshold, a reset or the forecast changed, not with every prompt
- [ ] `account_limits` answers the Claude desktop app in sentences that read well aloud, never with a token
- [ ] Checks pass

#### US-056: Account order and agent model
**Description:** As the user, I want the main account kept for me and agents to run cheaply, so that the
orchestration never runs dry.

**Acceptance Criteria:**
- [ ] The settings hold a main account and its reserve (default 25 %); new tasks, `start_agent` without an
      account and takeovers use the other Claude accounts first, the main one only while above its
      reserve, Codex only where "takes over" is on
- [ ] `start_agent` takes `model` and `effort` and starts `claude --model sonnet --effort medium` without them
- [ ] Checks pass

#### US-057: The chief steers the agents' model and effort
**Description:** As the orchestrating agent, I want to see and change model and effort of sessions and to end or close them, so that the work stays cheap.

**Acceptance Criteria:**
- [ ] `list_agents` shows model and effort of Claude agents, also on other computers
- [ ] `control_agent` with `set` changes model and/or effort of a running Claude agent, at once when it is idle, otherwise after its turn; a takeover or resume keeps them
- [ ] `start_agent` starts a lean agent by default (`profile` lite: the shellrunner server and the `mcp` servers named, optional `tools`); `full` starts it as before; `list_agents` and `agent_details` show the profile; resume and takeover keep it
- [ ] A session another agent started with `start_agent` carries a small icon in the sidebar and `started_by` in `list_agents`
- [ ] `control_agent` with `close` closes at once and frees the memory only for the Claude desktop app and for the agent that started it; any other caller asks the user
- [ ] Checks pass

## 4. Functional Requirements

| ID | Requirement |
| --- | --- |
| FR-27 | Computers of a group pass new limit values of an account on to each other; the newest fetch wins |
| FR-28 | Only usage values and a fingerprint of the login travel between computers, never a token or personal data |
| FR-29 | One iOS app connects to all computers of the group and shows their agents as chats in a terminal look |
| FR-30 | From the iPhone, terminals, tabs and workspaces can be opened and closed, and agents and shells take input |
| FR-31 | The iPhone is notified of a waiting or finished agent, with no conversation content and nothing to set up |
| FR-32 | A push relay of the project passes encrypted notifications to Apple and keeps nothing |
| FR-33 | Wherever a device is connected, the app says that Tailscale is needed and whether it is ready |
| FR-34 | An agent can start a new Claude session with a task, on any computer of the group |
| FR-35 | A message to an idle agent is acted on at once, without any notice to the user |
| FR-37 | Every workspace and detached terminal in the sidebar has a line naming its repository, or saying there is none |
| FR-38 | The workspaces of this computer can be dragged into any order; pinned ones stay on top |
| FR-39 | OpenCode in a terminal is recognized, shows when it works, notifies and resumes its session |
| FR-40 | Closing asks first only while an agent works |
| FR-41 | The limits show closed, naming what is nearly reached, and open on hover |
| FR-42 | A new workspace can be opened in a recently used project or folder |
| FR-43 | On Windows the coffee switch keeps the computer and its screen on |
| FR-44 | The app says what is missing for PowerShell 7 and Tailscale where it is set up |
| FR-45 | On Windows closing the window asks between the tray and quitting completely |
| FR-46 | A terminal that is switching accounts is covered and takes no input |
| FR-47 | Computers in the sidebar fold away; plus sits in the computer's line and offers a browser |
| FR-48 | Workspaces show their last work and are dimmed after a day without |
| FR-49 | An Enter sent while the agent's account is full and no other may take over is held until the limit ends |
| FR-50 | The Claude desktop app gets shellrunner's MCP server on one click in the settings |
| FR-51 | Agents subscribe to, inspect, steer and start agents in their own worktree through MCP, also across computers |
| FR-52 | The limits of all accounts are told to agents in one short line when they start and when they change much; a main account keeps a reserve |
| FR-36 | Every window shows each terminal as the host has it, through every change of size |

## 5. Non-Goals

- No mirrored desktop terminal on the iPhone, also not as a second view
- No remote access outside Tailscale; the only server is the push relay, which cannot read what it
  passes on and carries no terminal data
- No push relay for self-built iOS apps of others
- No accounts of other computers in a computer's sidebar
- No sharing of logins or tokens between computers
- No remote view of browser tabs, no file manager or editor in the iOS app
- The iOS app runs no terminals itself and does not wake a sleeping computer
- No Android or web client, no App Store release

## 6. Design Considerations

- The iOS app is built around one list: computers, their workspaces, and which agent is waiting. One
  tap opens the chat.
- Colours, type and brand as in `design-system.md`; the iOS parts are added there.

## 7. Technical Considerations

**Already there in the session host:** joining as a phone, the list of what a phone may ask for,
`chat.get` with the recognition of questions, and the state with workspaces and limits. A computer
already receives the other computers' limits with their state but does not use them. There is no
`ios/` folder yet.

**Limits**
- The app does not yet read which login an account folder belongs to for Claude Code. Check early
  where Claude Code and Codex name it, and compare a hash of it.

**iPhone**
- iOS will probably refuse unencrypted WebSocket connections to Tailscale names. Check this first;
  `tailscale cert` is the likely way.
- The text comes from the agent's own records, not from the screen: Claude Code's session transcript,
  Codex's session files, and for a plain shell the host's terminal emulator without control codes.
  The phone does the wrapping.
- Transcripts are written when a message is complete, so the working state comes from the hooks.
- Questions and menus are only on screen. Recognizing them changes with versions of Claude Code and
  needs recorded fixtures.
- Sending a message types the text and then Enter separately: Claude Code treats a chunk that ends
  in a line break as a paste.
- Nothing runs before the user is logged in, so after an unattended reboot the phone sees the
  computer only after login.

**Notifications**
- Apple's push service only accepts a sender that signs with a key of the developer team that
  publishes the app. The public desktop app cannot ship such a key, so the relay holds it. It speaks
  HTTP/2 to Apple.
- The iPhone gives each computer its push address and a key for the content over Tailscale. A
  notification service extension decrypts the content on the iPhone.

## 8. Success Metrics

- Two computers with the same accounts show the same limits.
- From opening the iOS app to typing into a waiting agent takes less than 10 seconds.
- A notification arrives within 10 seconds of the agent stopping.
- A new user gets notifications without creating any account, key or token.
- A device outside the group gets no data and can send no input.

## 9. Open Questions

- Where does the relay run, and who pays if it has many users?
- Who else gets the TestFlight build?
