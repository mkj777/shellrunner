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
- The Claude desktop app is connected by itself, the user can see that it works and can disconnect it for good.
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
| "Allow the shellrunner tools" switch | Setup dialog | Adds the tools to the accounts' allowed list | **Merged** into the one consent at first start (decision 3, section 11) |
| Claude desktop app: Add / Remove | General | Writes shellrunner's MCP server into the app's settings | **Moves** to Agents, shown as a status, connected by itself, with Disconnect (US-071) |
| Version / Check for updates | General | Update check and install | Stays in General; installing follows US-062 |
| Background processes: Session host, Restart | General | Restarts the host, terminals stay | Stays, moves under "Advanced" at the bottom of General |
| Background processes: Terminal keeper, "Quit everything" | General | Ends keeper, host and window | **Renamed** "Restart everything", does what the name says (US-063) |
| Account name, Sidebar, Takes over | Accounts | Per account | Stay in Accounts |
| Main account, Reserve | Accounts | Used last, keeps a share of the limits | Stay in Accounts |
| Add account | Accounts | Opens the add dialog | Stays in Accounts |
| Chef mode switch | Chef | Turns chef mode on; without it `chef()` is none and the chef tools refuse | **Goes**: chef mode is on while a chef session exists (US-065) |
| Chef session select | Chef | Names the one terminal that is the chef | **Replaced** by marking a workspace as chef session (US-064) |
| Chat session switch | Chef | See below | **Goes** (US-066, with the consent of US-070) |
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
on the user's yes or no. **How it goes:** the user already decides about the Claude desktop app in
the consent at first start and with Disconnect (US-071); the host treats the desktop app as chat
session while it is connected, not disconnected by the user, and the connection's process chain
proves it is the app, so the switch only repeated that decision.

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
   shows its state (flow 4.8); it was connected by the same consent.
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
3. The app then asks once: "shellrunner 0.6.0 is installed. Restart now?" with two buttons; closing
   the question with X or Escape means later:
   - **Restart window** keeps every terminal and agent running. The window and the session host
     start again in their new version; the keeper stays. Offered only if the keeper of the new
     version is compatible with the running one.
   - **Restart everything** also replaces the keeper. Every terminal ends; agents that were open
     are resumed. The text says how many terminals and working agents end.
4. When the keeper is not compatible, **Restart window** is not offered; the two buttons are
   **Restart everything** and **Later**, and the text says why.
5. Later (the button, X or Escape) leaves the old version running; the question returns at the next
   start and in General.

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
4. The chef session closes finished agents that a chef session started, without asking, on any
   computer of the group. The host remembers who started each agent (and on which computer) with the
   tab, through restart, update, resume, account takeover and a new chef. The close happens only while
   the agent is idle or asleep with no unsent input, no waiting message and no handover; folder, branch
   and uncommitted files are never touched. Agents the user opened themselves are closed only by the
   user, so the question comes; agents of unknown origin ask too, in one question.

   **How shellrunner knows who started an agent and who the chef is:** the host decides from the
   process chain of the caller at the moment of `start_agent` and of the chef mark, never from an
   argument or a text. For an agent on another computer the starter and the chef come in a message
   signed by the key of a member of the group. The record is written by the host itself. For agents
   from before this update the host fills the starter in once, only from a start record the host wrote
   itself; where none exists the origin stays unknown and the user is asked.
5. When an agent closes several others in a row, the user gets **one** question listing them
   ("Close 6 agents?" with **Close** and **Keep**), not one per agent.

### 4.7 A chef session arises and works, for the whole group

There is **one chef session for the whole group of computers**, not one per computer (decided,
see `decisions.md`). It starts, steers and closes agents on every computer of the group, and the
list of approvals is the group's.

1. The user opens the launcher and picks **Chef session**, or right-clicks any agent workspace and
   picks "Make chef session". Both are actions in shellrunner's own window or a paired phone, on any
   computer of the group. The host of that computer marks the terminal and tells the group.
2. The workspace is named CHEF SESSION and shows a crown mark in the sidebar of its own computer;
   every other computer shows who the chef is ("Chef: CHEF SESSION on MacBook") in its computer line.
3. From then on chef mode is on in the whole group: agents the chef starts anywhere ask before they
   publish, messages from it show as "CHEF SESSION", the chef may list the group's approvals and
   start, message, stop, rename and close agents on any computer. There is nothing to switch on
   and nothing to choose in Settings.
4. The Claude desktop app, once connected (4.8), can start the chef session itself by voice
   (`start_agent` with `chef`), because it speaks for the user; no other agent can.
5. Closing the chef session ends chef mode for the group. A sleeping chef stays the chef and wakes on
   a message.

**Approvals on the other computer.** The gate runs on the computer where the agent runs, so a pull
request, tag or release on the MacBook waits for the user's yes there, whoever started the agent and
whether the chef is reachable or not. The open approval is shown in every window of the group and on
the phone. A yes given in any of them is signed by that device and sent to the computer that holds
the agent; it holds for exactly the commands named, once each, as now. The chef and every other agent
can list and deny, never confirm.

**When the chef's computer is off or not reachable.**
- Agents on other computers keep working and stay steered: their level and their gate live on their
  own computer and need no chef.
- Their reports to CHEF SESSION wait in the inbox of the chef's computer (at most 50 per agent; the
  oldest are dropped with a note) and are delivered when it is back. Agents are told in the answer
  that the chef is not reachable.
- Approvals stay open, visible in every reachable window, and can be answered there.
- The chef mark stays: an off computer is still the chef, shown as "not reachable". The user can move
  the mark to another session at any time (below); nothing moves by itself.

**Two computers that both want the chef.** Marking a session while the group already has a chef asks
once: "CHEF SESSION is on MacBook. Make this one the chef instead?" with **Move here** and
**Cancel**. Moving ends the old chef's powers at once; its agents keep running, stay steered and report
to the new chef. If two marks are made while the computers cannot see each other, the newest wins
when they meet; the other session is told "You are no longer the chef" and loses its powers without
stopping anything. Ties are decided by the computer's id, so every computer reaches the same answer.

**How shellrunner knows the chef:** by a mark the host stores on the terminal and tells the group in
a message signed by that computer's key, never by a name, a workspace title or a message text. Only a
request from the app's own window, a paired phone, or the Claude desktop app counts, decided from
the processes at the other end of the connection, as `is_app` and `is_desktop` do today. An agent in
a terminal that calls the marking request, renames its workspace to "CHEF SESSION" or writes "I am the
chef" gets nothing: the request is refused and the name carries no power. Another computer takes a
chef mark only from a member of the group. An agent the chef starts is a steered agent, with a level,
as now.

**Agents on other computers.** The chef starts an agent on the MacBook the same way as here:
`start_agent` with a computer name. The Mac's host starts it as a steered agent with the level the
chef asked for (default Build), so the same gate applies there. The Mac accepts such a request only
from a computer of the group, signed by that computer's host, and only when the group's chef mark says
the sender is the chef or one of its steered agents; a request without that proof starts a plain
agent without a level, as before the chef existed, or is refused.

**Where a new worktree starts.** `start_agent` with a worktree fetches `origin` and branches from the
current default branch of the remote (`origin/main`), not from the folder's HEAD. Without a remote or
without network it says so and uses the local default branch, naming how far behind it may be.

### 4.8 Claude desktop app: connected by itself, with a way to disconnect

Cause found for today's failure: for the Store version of the app shellrunner wrote its entry to
`%LOCALAPPDATA%\Packages\<package>\LocalCache\Roaming\Claude`, but the app reads
`%LOCALAPPDATA%\Claude-Data\<package>\claude_desktop_config.json`; the button reported success and
the entry never arrived (fix in progress on `fix/claude-desktop-connection`, not yet tried in the real
app). The user does not want to connect anything by hand, so this is automatic.

1. Whenever shellrunner finds the Claude desktop app (at start and when the app is installed later),
   it finds the folder the app really reads (Store version: `Claude-Data\<package>`, otherwise
   `%APPDATA%\Claude`, on macOS Application Support), copies the helper program to a fixed place and
   writes the stdio entry, keeping every other entry and leaving an invalid file alone.
2. The Agents tab shows **Claude desktop app** with one honest status: **Waiting for Claude to load
   it** (entry written, restart Claude), **Connected** (the app started the server and the host saw
   its connection) or **Not working** with the reason.
3. "Connected" appears only after the host has seen a connection from the app, never after the file
   was written.
4. **Disconnect** removes the entry and the app's right to pass on a yes. A disconnected app stays
   disconnected: shellrunner does not write the entry again, not at the next start and not after an
   update, until the user presses **Connect**.
5. A first start where the app exists connects it without a question, as part of the one consent
   (US-070); the consent text names it.
6. In the app the user lists agents, reads transcripts, messages agents, starts sessions, and when a
   chef exists talks to it. Approvals can be listed and passed on by the app without a switch
   (flow 4.9).

### 4.9 An approval for a pull request or release

1. An agent hits the gate or calls `request_approval`. The entry waits, as now.
2. The user sees it in the window (Agents tab, top, and a red line in the sidebar), on the phone, or
   hears it from the Claude desktop app.
3. Yes only from: the window, a paired phone, or the Claude desktop app while it is connected and
   not disconnected by the user and the host proves its connection. The chef and every other agent can list and deny, never
   confirm. The app says yes on the user's spoken or written word without a click, by id and the
   check of the listed entry; a changed command or branch refuses it.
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
The chef session is one for the group (flow 4.7): every computer shows who it is and the group's
approvals, and the user says yes in any window or on the phone.

### 4.12 Subagents are shown small, under the chef session

Decided: subagents stand compactly **under the chef session** that started them, not in the
workspace list. Only what the user opened is a workspace; what runs in the background is a subagent.

1. **What is a subagent:** an agent another agent started with `start_agent` (`started_by` set by the
   host, see 4.6), not yet promoted by the user. Everything else is a workspace as today.
2. **Where:** directly under the row of the session that started it, indented on a thin guide line.
   When that is the chef session, agents on other computers stand there too, with a small computer
   hint. Their computer's own line shows only the user's workspaces there.
3. **One row each, 24 px:** status dot, short name, and what it works on, cut off at the end. No
   repository line, account, path or limits; the tooltip shows task, account, computer, model and for
   how long it has worked, and a click opens the terminal.
4. **Order and folding:** first what needs the user (approval, question, limit, error, marked with
   its word in mono), then working agents, then finished and sleeping ones as one line "3 done", with their names shown faintly after it (left out in a narrow sidebar), that
   unfolds in place. The group has a head row "Agents" with counts; folded it shows only the
   numbers (for example "1 waiting, 2 working, 3 done"). The folded state is remembered like a
   computer's fold, and a group never folds by itself while something needs the user.
5. **Name and task:** `start_agent` takes a short `title` (at most 40 characters); the starter, the chef
   and the agent itself can change it when the work changes. The name is the workspace name.
6. **Promote and demote:** a right click on a subagent offers "Make workspace"; a right click on a
   workspace that was started by an agent offers "Make subagent". The quiet "started by" icon stays on a
   promoted workspace.
7. **Notices:** a subagent has no shortcut number, adds nothing to the workspace count, and does not
   notify when it is done; it notifies and adds to the chef row's badge only when it needs the user.
8. **When the starter closes:** its subagents keep running and move under the chef session, or, with no
   chef session, become workspaces; their tooltip still names the starter.
9. **Narrow sidebar:** under about 230 px the task disappears and the name is cut; dot, state word and
   computer hint stay. The sidebar's least width stays 200 px.
10. **Many agents:** at most eight rows show; the rest is one line "+ 12 more" that unfolds in place,
    needing-the-user rows always show. Nothing leaves the group by itself: a finished agent stays
    in "N done" until the user closes it, or a chef session closes it when a chef session started it (US-068).
11. **Settings:** none. The grouping is automatic.
12. **iPhone, target only:** the workspace block of the chef session lists its subagents the same way:
    one line each, needs-the-user first, the rest as counts; a tap opens the chat.

### 4.13 Permission prompts and auto mode blocks are answered from the list (built 2026-12-19)

For every Claude Code session in a shellrunner terminal, chef mode or not. Codex and OpenCode are
not covered.

**A permission prompt in the terminal.** The prompt shows in the terminal as before, and the same
call appears on the list as "Permission: <tool>" with the exact input. Whoever answers first decides.
A yes in the window, on the phone or by voice closes the prompt and the tool runs. A no closes it and
the agent reads "the user said no" with the note.

**Auto mode blocks a call.** No prompt shows: the agent gets the refusal and goes on with what works
without it. The call appears on the list as "Blocked by auto mode (<rule>): <tool>". After a yes,
Claude Code wakes the agent, the agent makes the same call again, and shellrunner lets exactly that
call through once. A changed command or another folder is checked by auto mode anew. "Approve all" leaves
blocks out; each is approved by itself. A yes that was given for the exact
command before (`request_approval`) covers the block without a second question.

**On the iPhone.** The banner counts the entry, the sheet shows the exact input, Approve or Deny.

**By voice.** The Claude desktop app lists the entry and reads its sentence (which names the rule and
says when the command is longer than what was read), and `approve` takes the id with its check, as
for every approval.

**Denial.** The entry is done; the same blocked call does not ask a second time in that session.

**Time limit.** A prompt can be answered from the list for 24 hours; after that the entry goes and
the terminal keeps asking. A blocked call has no time limit and ends when the agent is closed.

**Answered in the terminal.** A yes, a no or Escape there removes the entry within seconds.

**Not covered.** Questions with choices and plan approval (their answer is not a yes or no); the
network prompt of a sandboxed command and the trust question of a folder (Claude Code runs no hook
for them); blocks by the rule "Data Exfiltration" and denials without a verdict (not offered).

## 5. User stories

Numbering continues after `prd-2.md`. "Checks pass" and "Verified in the app" mean what they mean in
`prd.md`. Stories are ordered as they appear below, and each needs only earlier ones; the story numbers are ids and do not follow that order. Where a story depends on an earlier one that is not its neighbour, a "Needs" line says so.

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
- [ ] After installing, the app asks once with exactly two buttons, "Restart window" and "Restart everything"; X and Escape mean later
- [ ] "Restart window" keeps every terminal and agent; the host is replaced, the keeper is not
- [ ] "Restart everything" also replaces the keeper and says how many terminals end and which agents resume
- [ ] If the keeper of the new version is not compatible, the buttons are "Restart everything" and "Later" and the text says why
- [ ] Later (X, Escape or the button) leaves the old version running and the question returns at the next start and in General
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

### Milestone 12: Fewer settings and an automatic connection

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

#### US-071: The Claude desktop app is connected by itself and says whether it works
**Description:** As a user, I want the Claude desktop app connected without doing anything, with a way to disconnect that stays.

**Needs:** US-069.

**Acceptance Criteria:**
- [ ] When shellrunner finds the app, it writes the entry into the folder the app really reads (Store version `Claude-Data\<package>`, else `%APPDATA%\Claude`, on macOS Application Support), keeps every other entry and leaves an invalid file alone
- [ ] The helper program is copied to a fixed place the entry points to
- [ ] The row in the Agents tab shows Waiting for Claude to load it, Connected or Not working with a reason
- [ ] "Connected" appears only after the host has seen the app's connection
- [ ] Disconnect removes the entry and the app's right to pass on a yes (US-066); the app stays disconnected after restarts and updates until the user presses Connect
- [ ] A test writes the entry for a Store layout and a plain layout in temporary folders and finds it where the app reads
- [ ] Checks pass
- [ ] Verified with the real Claude desktop app on Windows (Store version) and on macOS

#### US-070: One consent at first start
**Description:** As a new user, I want to agree to the changes once and not hunt for it later.

**Needs:** US-071.

**Acceptance Criteria:**
- [ ] The first-start dialog covers hooks, the MCP server, permission for the shellrunner tools and, where found, the connection of the Claude desktop app in one list and one "Apply changes"
- [ ] The list says in plain words that the Claude desktop app is connected and may pass on the user's yes to approvals, and that the user can disconnect it at any time
- [ ] An existing installation where the chat-session switch was off is asked once, after the update, with the same words; until the user says yes the app is connected but may not list or pass on approvals, so the right never arises silently from the update
- [ ] An existing installation where the switch was on keeps the right and is told once that the switch is gone
- [ ] The separate "Allow the shellrunner tools" switch is gone; the permission is part of the list and is shown there in plain words
- [ ] After consent, General has no "Agent tools" row; the Agents tab shows a "Set up again" button only when a hook or entry is missing
- [ ] "Not now" changes nothing and the Agents tab says agents cannot report yet, with a "Set up" button
- [ ] Removing the setup stays possible from the Agents tab, with one question
- [ ] Checks pass
- [ ] Verified in the app

#### US-072: How to work is told once
**Description:** As a user, I want to understand the chain You, Claude app, chef, agents without a settings tab for it.

**Needs:** US-070.

**Acceptance Criteria:**
- [ ] The Workflow tab is gone
- [ ] After the first consent a screen shows the chain once, with one sentence per step and "Got it"
- [ ] The Agents tab keeps one sentence and a link "Show how to work" that opens the same screen
- [ ] Checks pass
- [ ] Verified in the app

### Milestone 13: A chef session without switches

#### US-064: A workspace is marked as chef session for the group
**Description:** As a user, I want to make a session the chef of all my computers with one action, so there is nothing to switch on or bind.

**Acceptance Criteria:**
- [ ] The launcher offers "Chef session" while the group has none; it opens a Claude workspace named CHEF SESSION
- [ ] The context menu of an agent workspace offers "Make chef session"
- [ ] The host stores the mark on the terminal and tells every computer of the group in a signed message; the mark survives a restart, a resume and an account takeover
- [ ] Every computer's line shows who the chef is and on which computer; the marked workspace shows a mark in its sidebar
- [ ] Marking while a chef exists asks once with "Move here" and "Cancel"; moving ends the old chef's powers at once and leaves its agents running and steered
- [ ] Two marks made while the computers cannot see each other: the newest wins when they meet, ties go to the lower computer id, the loser is told and stops nothing
- [ ] A chef mark from a device outside the group, or from a terminal, is refused
- [ ] Closing the chef ends chef mode; a sleeping chef stays the chef
- [ ] Messages from it show as CHEF SESSION and every other agent's MCP text names it, as now
- [ ] Checks pass
- [ ] Verified in the app on two computers

#### US-065: No chef mode switch and no chef selection
**Description:** As a user, I want chef mode to be on whenever a chef session exists.

**Needs:** US-064.

**Acceptance Criteria:**
- [ ] "Chef mode" and "Chef session" rows are gone from the settings
- [ ] `chef()` is true exactly when a marked terminal runs an agent
- [ ] An existing `chef.tab` setting is read once and turned into the mark; `chef.on` is ignored
- [ ] A session in a workspace named CHEF SESSION that nobody marked has no chef powers and its `approvals` error says how to mark it
- [ ] Checks pass

#### US-066: The Claude desktop app is the chat session without a switch
**Description:** As a user, I want the app I added to be allowed to pass on my yes without another switch.

**Needs:** US-071, US-070 and US-065.

**Acceptance Criteria:**
- [ ] The "Chat session" row is gone
- [ ] The Claude desktop app lists approvals and passes on a yes or no only while it is connected and not disconnected by the user and the host proves from the connection's processes that the caller is the app
- [ ] Disconnecting ends that right at once; a connection that has not been confirmed in the consent (US-070) has no right to approvals
- [ ] A connection from a terminal, from an agent's child process or from any other program claiming to be the app is refused for `approve`, `chef.set`, the chef mark and `approvals.decide`
- [ ] A test starts an agent that tries each of these and gets a refusal for all
- [ ] Checks pass

#### US-067: A refused `approvals` call explains itself
**Description:** As an agent, I want to know why I may not list approvals.

**Needs:** US-064 and US-066.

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
- [ ] A chef session closes a finished agent that a chef session started, on any computer of the group, without a question; "finished" means idle or asleep, with no unsent input, no waiting message and no handover
- [ ] Closing only removes the terminal and the tab: the folder, the branch, uncommitted files and unpushed commits are never touched
- [ ] Who started an agent (`started_by`, with the computer) is stored with the tab by the host, from the caller's process chain (on another computer from a message signed by a group member), never from an argument or a text, and survives a restart, an update, a resume, an account takeover and a change of the chef session
- [ ] For agents started before this update the starter is filled in once, only from a record the host wrote itself; with none, the origin stays unknown and the user is asked
- [ ] A test: an agent that passes another session's name as `started_by`, or renames itself, is not taken as started by a chef session and its close asks
- [ ] An agent the user opened themselves is closed only by the user: a close request for it asks, as before
- [ ] An agent whose origin is unknown asks too, in one question for all of them
- [ ] A working agent, or one with unsent input or a waiting message, is never closed without a question, whoever started it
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

#### US-074: The chef steers agents on every computer of the group
**Description:** As a user, I want the chef to start, steer and close agents on the MacBook as on this computer, and a pull request there still to need my yes.

**Needs:** US-064.

**Acceptance Criteria:**
- [ ] `start_agent`, `send_message`, `control_agent` and `read_agent_transcript` work from the chef for agents on any computer of the group; the refusal "start agents on this computer only, so far" is gone
- [ ] The receiving computer starts the agent with the requested level (default Build) and the gate; a pull request, tag or release there creates an approval on that computer
- [ ] That approval shows in the windows of every computer of the group and on the phone, and a yes from any of them reaches the computer that holds the agent and covers exactly those commands
- [ ] The receiving host accepts the request only from a group member whose chef mark it knows; without that no level is raised and no chef right is given
- [ ] With the chef's computer off, the agents on the other computer keep working and stay steered, their approvals stay open and answerable, and their reports reach the chef after it is back
- [ ] The new agent is listed with its computer name and `started_by`, which the other computer stores with the tab and keeps for good (US-068)
- [ ] The chef closes finished agents that a chef session started on the other computer without a question, under the rules of US-068
- [ ] A test with two hosts: a steered agent on the second host runs a gated command and waits for a yes; stopping the chef host changes nothing about that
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

### Milestone 14: Decisions are not lost

#### US-076: Pull requests carry their decisions and merging cannot lose them
**Description:** As a maintainer, I want every decision recorded and no entry lost when pull requests merge.

**Acceptance Criteria:**
- [ ] A pull request that sets behavior, a limit or architecture adds a dated line with the reason to `docs/decisions.md`, also for a deliberate restriction
- [ ] An outdated decision is not deleted or reworded: its line stays and gets the prefix `[superseded YYYY-MM-DD]`, and the new line says what replaced it
- [ ] The existing fast check fails when the pull request's merge result with `main` no longer contains a line of `main`'s `decisions.md`, apart from the prefix `[superseded YYYY-MM-DD]`
- [ ] The same check fails, with a message naming the missing lines, after a hand-resolved conflict that dropped a line
- [ ] The check adds no new job and no new file beyond one short script; it runs only when `decisions.md` differs from `main`
- [ ] The pull request template (or `CLAUDE.md` line) asks "Decision recorded?" and the check warns, without failing, when `src` or `src-tauri` changed and `decisions.md` did not
- [ ] A test of the script covers a kept line, a reworded line, a deleted line and a superseded line
- [ ] Checks pass

### Milestone 15: Subagents under the chef session

#### US-077: Agents have a name and a task title
**Description:** As a user, I want every started agent to carry a short name and what it works on.

**Acceptance Criteria:**
- [ ] `start_agent` takes a `title` of at most 40 characters; without one the first words of the task are used
- [ ] The starter, the chef and the agent itself can change the title (a tool call), also on other computers
- [ ] The title is shown in the sidebar row, in `list_agents` and on the iPhone
- [ ] Checks pass

#### US-078: Subagents stand under their starter
**Description:** As a user, I want background agents compact under the chef session, so my workspace list shows only what I opened.

**Needs:** US-077 and US-064.

**Acceptance Criteria:**
- [ ] An agent started by another agent is not a row of the workspace list but a 24 px row under its starter, indented on a guide line
- [ ] The row has a status dot, the name and the cut-off title; no repository, account, path or limits; the tooltip has task, account, computer, model and working time
- [ ] Agents on other computers stand under the same chef session with a small computer hint and are not in their computer's list
- [ ] A click opens the terminal as before
- [ ] When the starter closes, its subagents move under the chef session, or become workspaces when none exists
- [ ] Checks pass
- [ ] Verified in the app, dark and with a narrow sidebar

#### US-079: Needs-you first, the rest counted, the group folds
**Description:** As a user, I want to see at once what needs me and to hide the rest.

**Needs:** US-078.

**Acceptance Criteria:**
- [ ] Order: needs the user (approval, question, limit, error, each with its word), working, then one line "N done" for finished and sleeping, which unfolds in place and shows their names faintly (not in a narrow sidebar)
- [ ] The dots are the existing `StatusDot` tones `unread`, `busy` and `ok`; no token is added
- [ ] No agent leaves the group by itself, however long it has been finished
- [ ] The head row "Agents" folds the whole group to numbers; a group with something that needs the user does not stay folded
- [ ] The fold state is kept across restarts, in the same place as the computers' fold
- [ ] More than eight rows: the rest is "+ N more"; rows that need the user always show
- [ ] Under about 230 px the title disappears, the name is cut, dot, word and computer hint stay
- [ ] Checks pass
- [ ] Verified in the app

#### US-080: Subagents and workspaces can be swapped, and are quiet
**Description:** As a user, I want to promote an agent I care about and keep the others from disturbing me.

**Needs:** US-078.

**Acceptance Criteria:**
- [ ] A right click on a subagent offers "Make workspace", on an agent-started workspace "Make subagent"; the choice survives restarts
- [ ] A subagent has no shortcut number and is not counted in the workspace count
- [ ] A subagent that finishes does not notify; one that needs the user does, and adds to the chef row's badge
- [ ] The quiet "started by" icon stays on a promoted workspace
- [ ] No setting is added
- [ ] Checks pass
- [ ] Verified in the app

## 6. Functional Requirements

| ID | Requirement |
| --- | --- |
| FR-60 | Closing the window hides it and never asks |
| FR-61 | Quit asks only if a terminal process runs or an agent works, with the buttons Quit and Cancel, and says what ends |
| FR-62 | After an update the user chooses between Restart window (terminals stay) and Restart everything (terminals end, agents resume) |
| FR-63 | "Restart everything" is the name of the keeper's button; "Quit everything" does not exist |
| FR-64 | There is one chef session for the whole group: a terminal its host marked on a request from the window, a paired phone or the Claude desktop app, and told the group in a signed message |
| FR-65 | Chef mode is on exactly while a marked terminal runs an agent; there is no switch |
| FR-66 | The Claude desktop app may list approvals and pass on a yes while it is connected and not disconnected by the user and its connection proves it is the app; there is no switch |
| FR-67 | No agent in a terminal can mark a chef, enter itself as chat session, rename its way to powers or confirm an approval |
| FR-68 | A refusal of the approvals tool names the reason and the remedy |
| FR-69 | `close` and `sleep` treat sleeping agents like waking ones; several close requests become one question |
| FR-74 | The chef starts and steers agents on any computer of the group; the gate and the approval run where the agent runs and show in every window of the group |
| FR-77 | An unreachable chef computer stops nothing: agents stay steered, approvals stay answerable, reports wait for it; the newest chef mark wins |
| FR-78 | A pull request records its decisions in `decisions.md`; superseded ones are marked, not removed; the PR check fails when a line is lost |
| FR-80 | Agents started by agents are subagents: shown in one 24 px row under the chef session, needs-you first, the rest counted and foldable, without a setting |
| FR-81 | A subagent has a short title that its starter, the chef and the agent can change; it takes no shortcut number and notifies only when it needs the user |
| FR-79 | A chef session closes finished agents that a chef session started, on any computer of the group, without a question; the starter is stored and survives restart, update, resume, takeover and a new chef; the user's own sessions and agents of unknown origin ask. Starter and chef are known from the caller's process chain, on other computers from a signed group message, never from an argument or text; the record of an old agent comes only from an entry the host wrote itself |
| FR-75 | Asking to close an agent never wakes it |
| FR-76 | A new worktree starts at the remote's current default branch |
| FR-70 | The settings have five tabs and every setting exists once |
| FR-71 | One consent at first start covers hooks, the MCP server and the tool permission |
| FR-72 | The Claude desktop app is connected by itself, in the folder it really reads, can be disconnected for good, and shows Connected only after the host saw it |
| FR-73 | How to work is explained once after setup and can be shown again from the Agents tab |

## 7. Non-Goals

- No push notifications to the iPhone beyond what `prd-2.md` says, and no runner of its own for CI
- No change to approvals: what needs the user's yes stays the list in the decision of 2026-12-19, and a given approval still has no time limit
- No automatic choice of a chef session by guessing which agent is "the main one"
- No second chat session, no other app than the Claude desktop app as chat session
- No chef session per computer and no second chef at the same time in one group
- No chef that moves by itself when its computer is off
- No change to limits, takeover rules, the group, sync or the iPhone app
- No move of the terminals into the window process; keeper and host stay

**Contradicts earlier texts, replaced by this PRD:**

- Decision 2026-12-16 "an agent can stop, rename and ask to close another one, but only the user closes" and decision 2026-12-18 "an agent closes another one at once only if it started it or is the Claude desktop app, … everyone else asks the user": replaced by US-068 (a chef session closes finished agents a chef session started; the user's own sessions still ask)
- US-048 and decision 2026-12-13 (closing on Windows always asks): replaced by US-060 and US-061
- US-053 (Claude desktop app, "Add or Remove" in the general settings): moved and extended by US-071
- Decision 2026-12-18 "the chef never approves … counts only through the Claude desktop app entered as the chat session": the entering is now the app being connected and not disconnected (US-066); who may say yes does not change
- Decisions that name "Settings, Chef" or the chat switch in `architecture.md` (Chef mode section): rewritten when US-064 to US-066 are built

## 8. Design Considerations

- Dialogs follow `design-system.md`: title, one or two sentences, at most two action buttons plus Escape.
  The primary button is the one that loses nothing.
- Button names are verbs of what happens: Quit, Cancel, Restart window, Restart everything, Close,
  Keep, Connect, Remove.
- The chef mark is a small crown, matching the quiet icon of started sessions (decision 2026-12-18),
  not a letter in front of the name.
- Subagents use the quiet scale of the sidebar: `xs` text, 24 px rows (`control-sm`), a thin `line` guide, the existing `StatusDot` tones (`unread` for needs the user, `busy` for working and pulsing, `ok` for done; no new token), the computer hint in mono `micro`. Mockups: not committed.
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
- **Chef mark:** a group record `{computer, tab, markedAt}` signed by the marking computer's key and replicated like the member list (newest `markedAt` wins, ties by computer id), plus a field on the terminal in the layout, written by a new `chef.mark` request guarded by
  `is_app` or the desktop check, replacing `settings.chef.on` and `settings.chef.tab`; `chef()` reads
  the mark; `levels`, `Grant` and the stamp "CHEF SESSION" stay; migrate `chef.tab` once.
- **Chat session:** `is_chat()` drops `settings.chef.chat` and asks whether the desktop entry exists
  (`desktop.status`). The process-chain check in `is_desktop` stays the proof; its list of installation
  paths (`WindowsApps\Claude_*`, `Claude.app`, `AnthropicClaude`) is part of the Claude desktop app
  story, as the cause there may be one of these.
- **Sleeping agents:** in `others.rs::control`, the branch for sleeping agents returns the error for
  `close` whenever `may_close_at_once` is false; it should fall through to the question like the
  waking case, and collect requests for the batched question.
- **Decisions merge:** options compared. (1) `merge=union` in `.gitattributes`: no conflict for two
  appended lines, but GitHub's merge button ignores merge drivers, a line edited on both sides comes
  out twice, and a lost line is not noticed. (2) One file per decision in `docs/decisions/`: no
  conflicts at all, but it contradicts the rule of four docs files and needs an index. (3) A check in
  the existing fast check that every line of `main`'s `decisions.md` is still in the merge result:
  conflicts stay (resolved by hand, as now), but a dropped line fails the PR. **Recommendation: (3)**,
  with `[superseded YYYY-MM-DD]` as the only way to retire a line. It is one script in `ci.yml`, no new
  job, and it tests the merge result GitHub builds for the pull request.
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

- With six subagents the workspace list still shows the user's own workspaces without scrolling; subagents take at most one line each.
- A new user has a working setup after one dialog and no visit to the settings.
- The settings show every setting once; the number of settings rows falls from about 34 to about 26
  and from six tabs to five.
- No dialog in the app has more than two action buttons.
- With the chef's computer off, agents and approvals on the other computer keep working (test).
- No decision line is lost in a merge (check).
- A chef-started agent on the Mac is steered exactly as one here (test).
- A new worktree is never behind `origin/main` after its start.
- An agent started in a terminal fails every attempt to mark itself chef or say yes (test).
- `control_agent close` on six sleeping agents gives one question and no error.
- The Claude desktop app lists agents without any action by the user on Windows and on macOS.

## 11. Decisions taken

The user agreed to all four recommendations on 2026-12-19. They are planned, not built, and are in
`decisions.md`.

1. **Closing the window hides it without a question**, with a one-time hint (US-060). Quitting has its
   own question (US-061). Replaces "On Windows closing the window always asks" of 2026-12-13.
2. **The user marks the chef session** (launcher or right-click); the Claude desktop app may start it by
   voice (US-064). No session becomes the chef by itself.
3. **One consent at setup includes the tool permission** and the connection of the Claude desktop app
   (US-070). The separate "Allow the shellrunner tools" switch goes.
4. **"Restart window" is the main button after an update** (US-062), because terminals survive it.
