# PRD 3: One clear way through the app

## 1. Introduction

This PRD continues [`prd-2.md`](prd-2.md). **`prd.md` and `prd-2.md` are not changed.** Where this
PRD contradicts them, this one holds; the contradictions are listed in section 7.

Since 0.4 shellrunner got many features: chef mode, approvals, the Claude desktop app, sleeping
agents, lean terminals, a keeper and a host. Each one brought its own switch, button or dialog. The
result, as the user put it: the settings are confusing, there are too many settings in too many
places, the Claude desktop app does not connect, the app has no rule for when it asks before closing
and what it asks, an update never asks whether to restart everything or only the window, and a chef
session has to be switched on, chosen and "bound" before it works.

This PRD goes through every user flow once, from first start to the second computer, and fixes
what was named:

- What each flow looks like step by step, and where the app asks and where it does not.
- Which settings stay, move, merge, become automatic or go.
- What the chat-session switch does today and how it goes away without letting an agent make itself
  the chef or say yes to a pull request.
- Observed in 0.5.1: (a) a session in the workspace "CHEF SESSION" got "Only the chef or the chat
  session lists the approvals" from the `approvals` tool because nobody had chosen it in the
  settings; (b) `control_agent` with `close` on sleeping agents asked the user for five of them and
  gave "It is asleep: wake it with a message first" for the sixth; (c) once a session is the chef,
  `start_agent` refuses a new agent on the MacBook ("The chef and its agents start agents on this
  computer only, so far"), although building and testing on the Mac is a normal part of the work;
  (d) the question about closing sleeping agents woke them (status "idle" afterwards); (e) a new
  worktree from `start_agent` once started from the old local state of the main folder, 97 commits
  behind `origin/main`.

The one fact that stays as it is: **a pull request, a merge, a tag, a release, deleting data, money,
credentials and rights, and mails, applications or posts need a real yes of the user.** No flow in
this PRD weakens that.

## 2. Goals

- A new user reaches a working app in one confirmation, without finding any setting.
- Every setting exists once, in one place, and says what it does in a few words.
- Closing, quitting and updating follow one written rule: the app asks only when something would be
  lost, and then with two clearly named buttons.
- A chef session works as soon as one exists; there is no switch to turn it on and no list to bind
  it in.
- The Claude desktop app connects with one click and the user can see that it did.
- The chef can start agents on every computer of the group and its yes rule still holds there.
- Asking to close an agent never wakes it, and a new worktree starts from the current main.
- No agent can make itself the chef, name itself the chat session or give a yes.

## 3. Today's settings and what happens to each

"Where" is the tab as of 0.5.1. Target tabs: **General**, **Accounts**, **Agents** (replaces Chef and
Workflow), **Devices**, **Shortcuts**.

| Setting today | Where | What it does | Decision |
| --- | --- | --- | --- |
| Terminal font size | General | Size of terminal text | Stays in General |
| Start folder | General | Folder of new workspaces | Stays in General |
| Start at login | General | Starts the app hidden in the tray at login | Stays in General |
| Notifications | General | Desktop notice when a terminal is done or asks | Stays in General |
| Agent tools: Set up / Remove | General | Consent to change the account folders (hooks, MCP server) | **Automatic**: asked once at first start (US-070), no row afterwards; a repair button appears in Agents only when something is missing |
| "Allow the shellrunner tools" switch | Setup dialog | Adds the tools to the accounts' allowed list | **Merged** into the one consent at first start (open question 3) |
| Claude desktop app: Add / Remove | General | Writes shellrunner's MCP server into the app's settings | **Moves** to Agents, shown as a status with one button (US-071) |
| Version / Check for updates | General | Update check and install | Stays in General; installing follows US-064 |
| Background processes: Session host, Restart | General | Restarts the host, terminals stay | Stays, moves under "Advanced" at the bottom of General |
| Background processes: Terminal keeper, "Quit everything" | General | Ends keeper, host and window | **Renamed** "Restart everything", does what the name says (US-063) |
| Account name, Sidebar, Takes over | Accounts | Per account | Stay in Accounts |
| Main account, Reserve | Accounts | Used last, keeps a share of the limits | Stay in Accounts |
| Add account | Accounts | Opens the add dialog | Stays in Accounts |
| Chef mode switch | Chef | Turns chef mode on; without it `chef()` is none and the chef tools refuse | **Goes**: chef mode is on while a chef session exists (US-065) |
| Chef session select | Chef | Names the one terminal that is the chef | **Replaced** by marking a workspace as chef session (US-065) |
| Chat session switch | Chef | See below | **Goes** (US-066) |
| Waiting for you, Approve, Deny, Approve all | Chef | The approvals | Move to the top of Agents; the count also shows in the sidebar |
| Steered agents: level | Chef | Read or Build per steered agent | Move to Agents |
| Record | Chef | What was decided by whom | Moves to Agents, below the approvals |
| Workflow graphic and five steps | Workflow | Explains the chain You, Claude app, chef, agents | **Goes** as a tab; one short sentence stays in Agents and the picture is shown once after first start (US-072) |
| Remote control | Devices | Switches remote access on | Stays in Devices |
| Your group, devices, rename | Devices | The group | Stay in Devices |
| Sync automatically | Devices | Syncs setups without a click | Stays in Devices |
| Agents of other computers | Devices | Whether other computers may message agents here | Stays in Devices |
| Lean terminals | Devices > MCP servers | `claude` in a terminal starts with few MCP servers | **Moves** to Agents |
| Share <server> (one per MCP server) | Devices > MCP servers | Runs a server once for all sessions | **Moves** to Agents, one list |
| Coffee switch | Sidebar | Keeps the computer awake | Stays in the sidebar, not a setting |
| Close dialog: Cancel, Quit completely, Keep in tray | Dialog | Asked on every close on Windows | **Replaced** by the rule in US-060 |
| Shortcuts | Shortcuts | List | Stays |

**What the chat-session switch does today:** it is `settings.chef.chat`; `is_chat()` is true only
while it is on and the caller is the Claude desktop app (found by the program files among the
connection's parent processes), and only then may that connection list the open approvals and pass
on the user's yes or no. **How it goes:** the user already makes the same decision when pressing
"Add" for the Claude desktop app (US-071); the host treats the desktop app as chat session when its
entry was added and the connection's process chain still proves it is the app, so the switch only
repeated that consent.

## 4. User flows

Each flow names the step, what the app does, and where it asks. "Asks" always means a dialog with
at most two buttons that name what happens, plus a way to cancel with Escape.

### 4.1 First start and setup

1. The window opens. If PowerShell 7 is missing, a notice with the install command shows (as now).
2. One dialog "Set up shellrunner" lists what is missing and what shellrunner will change in the
   account folders (hooks, the MCP server, permission for the shellrunner tools), once, with one
   button "Apply changes" and one "Not now".
3. After "Apply changes" the app shows, once, the picture of how to work (You, Claude app, chef
   session, agents) with a single "Got it". If the Claude desktop app is installed, the same screen
   offers "Connect Claude desktop app" (flow 4.8).
4. Nothing is left to switch on. "Not now" leaves agents unreported, as today, and the Agents tab
   says so with a "Set up" button.

### 4.2 Open a terminal or an agent

Unchanged: plus opens the launcher; a plain terminal is chosen first; Enter opens it. The launcher
gains one entry, **Chef session** (flow 4.7), shown only while no chef session exists.

### 4.3 Close the window, go to the tray, quit

| Action | Where | Rule |
| --- | --- | --- |
| Close the window (X, Alt+F4, macOS red button) | Everywhere | Hides the window; terminals and agents keep running. **No question.** The first time ever, a one-line notice says "shellrunner keeps running in the tray. Quit it there." |
| Cmd+W / Ctrl+W | Everywhere | Closes the tab, as now (asks only while an agent works there, US-043) |
| Quit shellrunner (tray menu, Cmd+Q, app menu) | Everywhere | Nothing running: quits at once. Something running: asks once. |
| The question | Quit | Title "Quit shellrunner?". Text names what ends: "3 terminals end, 1 agent is working. Agents that were open are resumed next time." Buttons: **Quit** and **Cancel**. |
| Other windows | Quit | Quitting also closes every window; no new host starts |

"Something running" means at least one terminal process or a working agent. Idle and sleeping agents
alone do not make it ask, because they are resumed.

There are never three buttons, and "Keep in tray" is never a button, because closing the window is
already that.

### 4.4 Update

1. shellrunner finds a version and shows it in General and as a quiet mark in the sidebar, as now.
2. The user clicks Install. The update downloads and installs.
3. The app then asks once: "shellrunner 0.6.0 is installed. Restart now?" with two buttons:
   - **Restart window** keeps every terminal and agent running. The window and the session host
     start again in their new version; the keeper stays. Offered only if the keeper of the new
     version is compatible with the running one.
   - **Restart everything** also replaces the keeper. Every terminal ends; agents that were open
     are resumed. The text says how many terminals and working agents end.
4. When the keeper is not compatible, only **Restart everything** and **Later** are offered, and the
   text says why.
5. "Later" leaves the old version running; the question returns at the next start and in General.

### 4.5 Restart everything from the keeper

In General, Advanced, the row "Terminal keeper" has the button **Restart everything**. It asks the
same question as 4.4 (what ends, what resumes), then ends window, host and keeper and starts the app
again. The tray and the app menu keep "Quit shellrunner" as the separate quit; the old name "Quit
everything" and "Quit shellrunner Completely" no longer exist.

### 4.6 Sleeping sessions

Idle agents sleep after 4 hours and wake on a click, a message or remote access (decision
2026-12-18). Flow additions:

1. A message to a sleeping agent wakes it, as now.
2. `control_agent` with `close` or `sleep` on a sleeping agent behaves like on a waking one: if the
   caller may act at once, it happens; otherwise the user is asked in the window. It never answers
   "It is asleep: wake it first".
3. Asking the user about a sleeping agent does not wake it: the question, its answer "Keep" and a
   refused close all leave it asleep; only "Close" removes it.
4. When an agent closes several others in a row, the user gets **one** question listing them
   ("Close 6 agents?" with **Close** and **Keep**), not one per agent.

### 4.7 A chef session arises and works

1. The user opens the launcher and picks **Chef session**, or right-clicks any agent workspace and
   picks "Make chef session". Both are actions in shellrunner's own window or a paired phone. The
   host marks that terminal as chef.
2. The workspace is named CHEF SESSION and shows a crown mark in the sidebar.
3. From then on chef mode is on: the chef's agents ask before they publish, messages from it show
   as "CHEF SESSION", the chef may list approvals and start agents. There is nothing to switch on
   and nothing to choose in Settings.
4. The Claude desktop app, once connected (4.8), can start the chef session itself by voice
   (`start_agent` with `chef`), because it speaks for the user; no other agent can.
5. A second chef mark on the same computer moves the mark; the previous one loses its powers.
6. Closing the chef session ends chef mode. A sleeping chef stays the chef and wakes on a message.

**How shellrunner knows the chef:** by a mark the host stores on the terminal, never by a name,
a workspace title or a message text. Only a request from the app's own window, a paired phone, or
the Claude desktop app counts, decided from the processes at the other end of the connection, as
`is_app` and `is_desktop` do today. An agent in a terminal that calls the marking request, renames
its workspace to "CHEF SESSION" or writes "I am the chef" gets nothing: the request is refused and
the name carries no power. An agent the chef starts is a steered agent, with a level, as now.

**Agents on other computers.** The chef starts an agent on the MacBook the same way as here:
`start_agent` with a computer name. The Mac's host starts it as a steered agent with the level the
chef asked for (default Build), so the same gate applies there: a pull request, tag or release on the
Mac waits for the user's yes, and the approval shows in every window and on the phone of the group.
The Mac accepts such a request only from a computer of the group, signed by that computer's host, and
only when that host says the sender is its chef or one of its steered agents; a request from an agent
without that proof starts a plain agent without a level, as before the chef existed, or is refused.

**Where a new worktree starts.** `start_agent` with a worktree fetches `origin` and branches from the
current default branch of the remote (`origin/main`), not from the folder's HEAD. Without a remote or
without network it says so and uses the local default branch, naming how far behind it may be.

### 4.8 Claude desktop app: connect and use

Target flow only; the cause of today's failure is examined elsewhere and its result changes the
technical part of US-071, not this flow.

1. The Agents tab (and the first-start screen) shows **Claude desktop app** with a status: Not
   installed (row hidden), Not connected, Connected, or Connected, restart Claude to load it.
2. One click on **Connect** writes the entry into every settings folder of the app that exists,
   keeps every other entry and leaves an invalid file alone, as now.
3. The status becomes "Connected" only when the host has seen a connection from the app, not when the
   file was written. Until then it says "Restart Claude to load it".
4. In the app the user lists agents, reads transcripts, messages agents, starts sessions, and when a
   chef exists talks to it. Approvals can be listed and passed on by the app without a switch
   (flow 4.9).
5. **Remove** takes the entry out.

### 4.9 An approval for a pull request or release

1. An agent hits the gate or calls `request_approval`. The entry waits, as now.
2. The user sees it in the window (Agents tab, top, and a red line in the sidebar), on the phone, or
   hears it from the Claude desktop app.
3. Yes only from: the window, a paired phone, or the Claude desktop app whose entry the user added
   and whose connection the host proves. The chef and every other agent can list and deny, never
   confirm.
4. The `approvals` tool works for the chef, for the Claude desktop app, and for nobody else. Its
   refusal says what is missing: "This session is not the chef. Ask the user to make it the chef
   session (right-click the workspace)."
5. Approvals have no time limit and end only when the agent is closed (decision 2026-12-19).

### 4.10 Limit reached and account switch

Unchanged in behavior (US-049, US-052, US-056). Settings for it are in Accounts only: Takes over,
Main account, Reserve. The text that explains them is one sentence under the table, not a hint on
every row.

### 4.11 A second computer and the iPhone

Unchanged in behavior (US-029 to US-035, decision 2026-12-12). Settings for them are in Devices
only. Agents of other computers can be listed only when "Agents of other computers" is on there.
A chef session on one computer is a chef for that computer; other computers show its approvals
through the group, and the user says yes in any window or on the phone.

## 5. User stories

Numbering continues after `prd-2.md`. "Checks pass" and "Verified in the app" mean what they mean in
`prd.md`. Stories are ordered: each only needs the ones before it.

### Milestone 11: Closing, quitting, updating

#### US-060: Closing the window never asks
**Description:** As a user, I want closing the window to simply hide it, so I am not asked the same
question every time.

**Acceptance Criteria:**
- [ ] Closing the window on Windows and macOS hides it and asks nothing; terminals and agents keep running
- [ ] The first time ever a one-line notice says it keeps running in the tray and how to quit it; it does not return
- [ ] A click on the tray icon or a second start shows the window again
- [ ] Cmd+W and Ctrl+W still close only the tab
- [ ] Checks pass
- [ ] Verified in the app on Windows and macOS

#### US-061: Quit asks only when something would end
**Description:** As a user, I want one short question before quitting, and none when nothing would be lost.

**Acceptance Criteria:**
- [ ] Quit from the tray menu, Cmd+Q and the app menu use one function and one question
- [ ] With no terminal process and no working agent it quits without asking
- [ ] Otherwise it asks with exactly two buttons, "Quit" and "Cancel", and the text says how many terminals end and how many agents work
- [ ] Idle and sleeping agents alone do not make it ask
- [ ] The names "Quit everything" and "Quit shellrunner Completely" no longer appear anywhere
- [ ] Checks pass
- [ ] Verified in the app

#### US-062: Update asks to restart the window or everything
**Description:** As a user, I want to choose after an update whether my running terminals survive.

**Acceptance Criteria:**
- [ ] After installing, the app asks once with "Restart window" and "Restart everything" and "Later"
- [ ] "Restart window" keeps every terminal and agent; the host is replaced, the keeper is not
- [ ] "Restart everything" also replaces the keeper and says how many terminals end and which agents resume
- [ ] If the keeper of the new version is not compatible, "Restart window" is not offered and the text says why
- [ ] "Later" leaves the old version running and the question returns at the next start and in General
- [ ] Checks pass
- [ ] Verified in the app with a running terminal and a running agent

#### US-063: The terminal keeper row says Restart everything
**Description:** As a user, I want the button to say what it does.

**Acceptance Criteria:**
- [ ] The row "Terminal keeper" in General, Advanced has the button "Restart everything", not "Quit everything"
- [ ] It asks the question of US-062 and afterwards starts shellrunner again
- [ ] The session host row keeps "Restart" and keeps terminals running
- [ ] Checks pass
- [ ] Verified in the app

### Milestone 12: A chef session without switches

#### US-064: A workspace is marked as chef session
**Description:** As a user, I want to make a session the chef with one action, so there is nothing to switch on or bind.

**Acceptance Criteria:**
- [ ] The launcher offers "Chef session" while none exists; it opens a Claude workspace named CHEF SESSION
- [ ] The context menu of an agent workspace offers "Make chef session"
- [ ] The host stores the mark on the terminal; it survives a restart, a resume and an account takeover
- [ ] A new mark on the same computer moves it
- [ ] The marked workspace shows a mark in the sidebar
- [ ] Closing it ends chef mode; a sleeping chef stays the chef
- [ ] Messages from it show as CHEF SESSION and every other agent's MCP text names it, as now
- [ ] Checks pass
- [ ] Verified in the app

#### US-065: No chef mode switch and no chef selection
**Description:** As a user, I want chef mode to be on whenever a chef session exists.

**Acceptance Criteria:**
- [ ] "Chef mode" and "Chef session" rows are gone from the settings
- [ ] `chef()` is true exactly when a marked terminal runs an agent
- [ ] An existing `chef.tab` setting is read once and turned into the mark; `chef.on` is ignored
- [ ] A session in a workspace named CHEF SESSION that nobody marked has no chef powers and its `approvals` error says how to mark it
- [ ] Checks pass

#### US-066: The Claude desktop app is the chat session without a switch
**Description:** As a user, I want the app I added to be allowed to pass on my yes without another switch.

**Acceptance Criteria:**
- [ ] The "Chat session" row is gone
- [ ] The Claude desktop app lists approvals and passes on a yes or no only while its entry is added and the host proves from the connection's processes that the caller is the app
- [ ] Removing the entry ends that right at once
- [ ] A connection from a terminal, from an agent's child process or from any other program claiming to be the app is refused for `approve`, `chef.set`, the chef mark and `approvals.decide`
- [ ] A test starts an agent that tries each of these and gets a refusal for all
- [ ] Checks pass

#### US-067: A refused `approvals` call explains itself
**Description:** As an agent, I want to know why I may not list approvals.

**Acceptance Criteria:**
- [ ] The refusal names the reason (not the chef, no chef exists, not the desktop app) and what the user can do
- [ ] The chef marked in the window lists approvals at once, without any setting
- [ ] A test covers: marked chef lists, unmarked session in CHEF SESSION is refused with the hint, desktop app lists
- [ ] Checks pass

#### US-068: Closing and sleeping agents is uniform
**Description:** As an agent, I want `control_agent` to treat sleeping agents like waking ones.

**Acceptance Criteria:**
- [ ] `close` and `sleep` on a sleeping agent either happen at once (same caller rule as for a waking one) or ask the user; the answer "It is asleep: wake it with a message first" is gone for them
- [ ] `stop` and `set` on a sleeping agent still say to wake it with a message first, as nothing runs to stop
- [ ] Several close requests from one caller within a few seconds become one question with the list and "Close" and "Keep"
- [ ] "Keep" answers every waiting call with the same refusal
- [ ] Checks pass
- [ ] Verified in the app with six sleeping agents

#### US-073: Asking to close does not wake a sleeping agent
**Description:** As a user, I want a sleeping agent to stay asleep while I decide whether to close it.

**Acceptance Criteria:**
- [ ] A question about closing or sleeping an agent that sleeps leaves its status `asleep` before the answer and after "Keep"
- [ ] The question, its text and its answer never type into the terminal and never start the agent's process
- [ ] "Close" on a sleeping agent removes it without starting it first
- [ ] A test asks to close a sleeping agent, answers Keep, and finds it still asleep
- [ ] Checks pass
- [ ] Verified in the app

#### US-074: The chef starts agents on other computers
**Description:** As a user, I want the chef to start an agent on the MacBook, so that building and testing there stays one flow.

**Acceptance Criteria:**
- [ ] `start_agent` with a computer name works for the chef and its steered agents; the refusal "on this computer only, so far" is gone
- [ ] The receiving computer starts it with the requested level (default Build) and the gate; a pull request, tag or release there creates an approval
- [ ] That approval shows in the windows of every computer of the group and on the phone, and a yes from any of them reaches the Mac
- [ ] The receiving host checks the sender is a member of the group and that the sender's host vouches the request comes from its chef or a steered agent; a request without that gets no level raised and no chef right
- [ ] The new agent on the other computer is listed with its computer name and `started_by`
- [ ] A test starts a steered agent on a second host and checks that its gated command waits for a yes
- [ ] Checks pass
- [ ] Verified between a Windows PC and a Mac

#### US-075: A worktree starts from the current main
**Description:** As an agent, I want a new worktree to start from the newest main, so I do not build on old code.

**Acceptance Criteria:**
- [ ] `start_agent` with a worktree runs a fetch of `origin` and starts the new branch at `origin/<default branch>`
- [ ] The answer names the commit it started from
- [ ] Without a remote or with the fetch failing, it starts from the local default branch and says how far behind `origin` it was last known to be, or that it does not know
- [ ] An existing branch or folder is still never touched
- [ ] A test with a bare remote that is ahead of the local main starts the worktree at the remote's commit
- [ ] Checks pass

### Milestone 13: Fewer settings

#### US-069: Settings have five tabs
**Description:** As a user, I want each setting in one obvious place.

**Acceptance Criteria:**
- [ ] The tabs are General, Accounts, Agents, Devices, Shortcuts; the tabs Chef and Workflow are gone
- [ ] Every row of the table in section 3 is where that table says, and no row exists twice
- [ ] Agents holds, in this order: approvals waiting, Claude desktop app, steered agents, lean terminals and shared MCP servers, record
- [ ] General ends with an "Advanced" part holding the background processes
- [ ] Each row has a title and at most one short hint
- [ ] Checks pass
- [ ] Verified in the app

#### US-070: One consent at first start
**Description:** As a new user, I want to agree to the changes once and not hunt for it later.

**Acceptance Criteria:**
- [ ] The first-start dialog covers hooks, the MCP server and permission for the shellrunner tools in one list and one "Apply changes"
- [ ] The separate "Allow the shellrunner tools" switch is gone; the permission is part of the list and is shown there in plain words
- [ ] After consent, General has no "Agent tools" row; the Agents tab shows a "Set up again" button only when a hook or entry is missing
- [ ] "Not now" changes nothing and the Agents tab says agents cannot report yet, with a "Set up" button
- [ ] Removing the setup stays possible from the Agents tab, with one question
- [ ] Checks pass
- [ ] Verified in the app

#### US-071: Claude desktop app connects with one click and shows that it did
**Description:** As a user, I want to connect the Claude desktop app and see whether it works.

**Acceptance Criteria:**
- [ ] The row is in the Agents tab and on the first-start screen, only where the app is installed
- [ ] "Connect" writes the entry into every settings folder of the app, keeps every other entry and leaves an invalid file alone
- [ ] The status reads "Connected" only after the host has seen a connection from the app; before that "Restart Claude to load it"
- [ ] After connecting, the app lists agents and reads a transcript in a real try, on Windows and macOS
- [ ] The technical cause found for the failing connection is fixed and recorded as a decision
- [ ] "Remove" takes the entry out and ends the app's right to pass on a yes (US-066)
- [ ] Checks pass
- [ ] Verified with the real Claude desktop app

#### US-072: How to work is told once
**Description:** As a user, I want to understand the chain You, Claude app, chef, agents without a settings tab for it.

**Acceptance Criteria:**
- [ ] The Workflow tab is gone
- [ ] After the first consent a screen shows the chain once, with one sentence per step and "Got it"
- [ ] The Agents tab keeps one sentence and a link "Show how to work" that opens the same screen
- [ ] Checks pass
- [ ] Verified in the app

## 6. Functional Requirements

| ID | Requirement |
| --- | --- |
| FR-60 | Closing the window hides it and never asks |
| FR-61 | Quit asks only if a terminal process runs or an agent works, with the buttons Quit and Cancel, and says what ends |
| FR-62 | After an update the user chooses between Restart window (terminals stay) and Restart everything (terminals end, agents resume) |
| FR-63 | "Restart everything" is the name of the keeper's button; "Quit everything" does not exist |
| FR-64 | A chef session is a terminal the host marked on a request from the window, a paired phone or the Claude desktop app |
| FR-65 | Chef mode is on exactly while a marked terminal runs an agent; there is no switch |
| FR-66 | The Claude desktop app may list approvals and pass on a yes while its entry is added and its connection proves it is the app; there is no switch |
| FR-67 | No agent in a terminal can mark a chef, enter itself as chat session, rename its way to powers or confirm an approval |
| FR-68 | A refusal of the approvals tool names the reason and the remedy |
| FR-69 | `close` and `sleep` treat sleeping agents like waking ones; several close requests become one question |
| FR-74 | The chef starts steered agents on any computer of the group, with the gate and approvals there |
| FR-75 | Asking to close an agent never wakes it |
| FR-76 | A new worktree starts at the remote's current default branch |
| FR-70 | The settings have five tabs and every setting exists once |
| FR-71 | One consent at first start covers hooks, the MCP server and the tool permission |
| FR-72 | The Claude desktop app is connected with one click and shows Connected only after the host saw it |
| FR-73 | How to work is explained once after setup and can be shown again from the Agents tab |

## 7. Non-Goals

- No push notifications to the iPhone beyond what `prd-2.md` says, and no runner of its own for CI
- No change to approvals: what needs the user's yes stays the list in the decision of 2026-12-19, and a given approval still has no time limit
- No automatic choice of a chef session by guessing which agent is "the main one"
- No second chat session, no other app than the Claude desktop app as chat session
- No change to limits, takeover rules, the group, sync or the iPhone app
- No move of the terminals into the window process; keeper and host stay

**Contradicts earlier texts, replaced by this PRD:**

- US-048 and decision 2026-12-13 (closing on Windows always asks): replaced by US-060 and US-061
- US-053 (Claude desktop app, "Add or Remove" in the general settings): moved and extended by US-071
- Decision 2026-12-18 "the chef never approves … counts only through the Claude desktop app entered as the chat session": the entering is now adding the app's entry (US-066); who may say yes does not change
- Decisions that name "Settings, Chef" or the chat switch in `architecture.md` (Chef mode section): rewritten when US-064 to US-066 are built

## 8. Design Considerations

- Dialogs follow `design-system.md`: title, one or two sentences, at most two action buttons plus Escape.
  The primary button is the one that loses nothing.
- Button names are verbs of what happens: Quit, Cancel, Restart window, Restart everything, Close,
  Keep, Connect, Remove.
- The chef mark is a small crown, matching the quiet icon of started sessions (decision 2026-12-18),
  not a letter in front of the name.
- The Agents tab opens with what needs the user (approvals waiting) and ends with what rarely changes.
- Settings rows have a title and at most one hint; explanations of a whole group are one sentence
  under it.

## 9. Technical Considerations

- **Close and quit:** the `onCloseRequested` hook in `src/main.tsx` and the dialog `close` in
  `src/App.tsx` give way to hiding the window; `quitEverything` and the tray's quit go through one
  function that asks the host for `terminals` and `agents working` (`host.info` has `agents`; add the
  count of terminals and which work).
- **Update:** `installUpdate` in `src/app/updates.ts` calls `relaunch()` straight away; it must ask
  first and decide between replacing window and host only (as `connectHost` already does for a host of
  another version) and also the keeper (`background.quit`, as `offerKeeperRestart` does). Whether the
  keeper is compatible is known from its protocol version in `background.status`.
- **Chef mark:** a field on the terminal in the layout, written by a new `chef.mark` request guarded by
  `is_app` or the desktop check, replacing `settings.chef.on` and `settings.chef.tab`; `chef()` reads
  the mark; `levels`, `Grant` and the stamp "CHEF SESSION" stay; migrate `chef.tab` once.
- **Chat session:** `is_chat()` drops `settings.chef.chat` and asks whether the desktop entry exists
  (`desktop.status`). The process-chain check in `is_desktop` stays the proof; its list of installation
  paths (`WindowsApps\Claude_*`, `Claude.app`, `AnthropicClaude`) is part of the Claude desktop app
  story, as the cause there may be one of these.
- **Sleeping agents:** in `others.rs::control`, the branch for sleeping agents returns the error for
  `close` whenever `may_close_at_once` is false; it should fall through to the question like the
  waking case, and collect requests for the batched question.
- **Other computers:** the `others.rs` check that refuses `start_agent` for a steered caller with a
  computer name is replaced by forwarding the level and a statement of the sender's host; the
  receiving host verifies the peer signature it already uses for group requests. The grant,
  `level_args` and the gate run on the receiving host.
- **Worktree:** `new_worktree` in `others.rs` calls `git worktree add -b <branch> <path>` without a
  start point; give it `origin/<default>` after `git fetch origin`.
- **Settings:** the tabs are in `SettingsDialog.tsx`; `ChefSettings.tsx` becomes `AgentSettings.tsx`,
  `WorkflowSettings.tsx` becomes the one-time screen, rows of `SharingSettings.tsx` for MCP move.
- **Security tests:** the existing tests for `is_app` and `is_desktop` are extended with the cases of
  US-066 and US-067; nothing in them is loosened.

## 10. Success Metrics

- A new user has a working setup after one dialog and no visit to the settings.
- The settings show every setting once; the number of settings rows falls from about 34 to about 26
  and from six tabs to five.
- No dialog in the app has more than two action buttons.
- A chef-started agent on the Mac is steered exactly as one here (test).
- A new worktree is never behind `origin/main` after its start.
- An agent started in a terminal fails every attempt to mark itself chef or say yes (test).
- `control_agent close` on six sleeping agents gives one question and no error.
- The Claude desktop app lists agents after one click on Windows and on macOS.

## 11. Open Questions

1. **Closing the window silently?** Today Windows asks every time. Recommendation: hide without a
   question and show a one-time hint, because hiding loses nothing and the quit has its own question.
   Alternative: keep asking, but with two buttons.
2. **How does a chef arise?** Recommendation: the user marks it (launcher or right-click), and the
   Claude desktop app may start it by voice. Alternative: the first session the desktop app starts
   is the chef without any mark; simpler, but the user never sees the moment it begins.
3. **Tool permission in the consent.** Recommendation: one consent at first start lists the permission
   for the shellrunner tools, so the extra switch goes. It means a user who accepts also lets agents
   use the tools without asking each time; the list says so in plain words.
4. **Update default.** Recommendation: "Restart window" is the primary button, because terminals
   survive. Alternative: "Restart everything" primary when anything on the computer runs an old
   keeper, so no old part stays.
