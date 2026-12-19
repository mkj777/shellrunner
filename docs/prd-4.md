# PRD 4: You hand out tasks, agents finish them

## 1. Introduction

This PRD continues [`prd-3.md`](prd-3.md). **`prd.md`, `prd-2.md` and `prd-3.md` are not changed.**
Where this PRD contradicts them, this one holds. Section 3 compares the three PRDs and says for every
open story of PRD 3 what becomes of it; section 4 holds the new rules.

**What shellrunner is for, in one sentence:**

> From anywhere, you talk to Claude and hand out tasks. shellrunner starts one agent per task on your
> computer, and the agent brings it all the way to a reviewed, merged result. When you ask later,
> Claude knows what is done, what is running and where you are needed.

You talk in the Claude app, by voice, on the phone or at the desk. The chat is opened once in the
Claude desktop app on the PC and then used from the phone; it reaches shellrunner through the local
MCP server of the desktop app. This works today and needs no service on the internet.

### The problems this solves

Measured from all Claude Code transcripts on the PC between 2026-12-18 15:01 and 2026-12-19 16:54 UTC
(2,635 steps, weighted by list price; the MacBook is not included):

| # | Problem | Evidence |
| --- | --- | --- |
| P1 | The chef session in the middle costs more than it gives | 41 % of all usage went to chef sessions, 19 % of all usage only to their reactions to messages and notifications |
| P2 | Agents talk too much | 264 `send_message` calls in 26 hours; each one starts a turn that reads the receiver's whole conversation again |
| P3 | Agents live too long | 160,000 tokens of context per step on average, up to 360,000; reading and writing context was 86 % of the usage, answers and code 13 % |
| P4 | "Lite" agents are not light | 59,000 to 61,000 tokens before the first step. `lite` drops foreign MCP servers, but not skills, plugins and built-in tools |
| P5 | The user has to say yes too often | A yes for each merge, on top of the task that asked for exactly that |
| P6 | Results are scattered | What is done stands in transcripts and messages, so a new chat knows nothing |
| P7 | Review rounds | Pull request #62 took four reviews; a short first review finds problems one after the other |
| P8 | Too much of the work went into steering shellrunner itself | Chef roles, rules between chefs and approvals are most of the decisions of 2026-12-18 and 2026-12-19 |

## 2. Goals

- The user talks to one Claude, and that one hands out work, looks things up and answers.
- One task is one agent with one result. The agent ends when the task ends.
- A clear task reaches the default branch without another question.
- Nobody is woken to be told something. Who wants to know asks, and the answer is in one list.
- Waiting for checks and reviews costs no tokens.
- An agent starts with at most 25,000 tokens besides its task.
- The review is good enough that the user does not have to look over the code.
- Someone who opens shellrunner for the first time understands it from the sentence above.

## 3. What changes compared to PRD 2 and PRD 3

| Topic | PRD 2 | PRD 3 (0.6.0) | PRD 4 |
| --- | --- | --- | --- |
| Who steers | An agent may start and steer others (US-037, US-054) | One chef session per computer, chefs talk to each other | The chat with the user. No chef session |
| Who the user talks to | A terminal, or the Claude desktop app with Add and Remove | The desktop app, which talks to the chef | The Claude app, or any session the user opened |
| What is handed out | A session with a prompt | A session with a prompt, a level and a worktree | A **task** with a title, a kind, a project and a definition of done |
| How results come back | Messages and `subscribe` | Messages to the chef, the chef tells the user | One entry in the task list. No message |
| Life of an agent | Until someone closes it | Until the chef closes it, asleep after 4 hours | Until its task is done, then it closes itself |
| The user's yes | Not covered | For every pull request, merge and release | The task is the yes up to the merge. A release is its own task |
| Who merges | The user | The agent, after a yes | shellrunner, once checks and review are clean |
| Waiting for CI | The agent waits or polls | The chef waits or polls | shellrunner waits |
| Start of an agent | Everything the account has | `lite`: fewer MCP servers | Only what the task needs, measured |
| Model and effort | Sonnet, medium, unless told otherwise | Same | By the kind of task, see R9 |
| Review in CI | None | Sonnet first, Haiku after changes | Opus on high first, Sonnet on high after changes |
| A Mac | Any agent may start or message agents there | Only chef to chef | A helper for macOS work of a task |
| Sidebar | Workspaces | Subagents under the chef session | Tasks in their own group |
| Settings, closing, updating | As they grew | Planned clean-up | The same clean-up, minus everything about chefs |

### What becomes of the open stories of PRD 3

PRD 3's clean-up ships together with this PRD in 0.7.0.

| Story | Fate |
| --- | --- |
| US-060 to US-063 Closing, quitting, updating | Built as written |
| US-069 Five settings tabs | Built, without any chef row. "Agents" shows approvals, the record and the Claude desktop app |
| US-070 One consent at first start | Built as written |
| US-071 Desktop app connects by itself | Built as written |
| US-072 How to work is told once | Replaced by US-102, with the new picture: you, Claude app, tasks, agents |
| US-064, US-065, US-074, US-081 Chef mark, no chef switch, chefs of two computers, chef role survives | **Withdrawn**, and what 0.6.0 has of them is removed (US-099, US-100) |
| US-066 Desktop app is the chat session without a switch | Built; the desktop app is the chat as soon as it is connected |
| US-067 A refused `approvals` call explains itself | Built for the two callers that are left |
| US-068 Closing and sleeping agents is uniform | Built without the chef rules; an agent of a finished task closes by itself (US-091) |
| US-073 Asking to close does not wake | Built as written |
| US-075 A worktree starts from the current main | Built as written, it is how every task starts |
| US-076 Decisions cannot get lost in a merge | Built as written |
| US-077 Agents have a name and a title | Replaced by the title of the task (US-084) |
| US-078 to US-080 Subagents under their starter | Replaced by the group "Tasks" (US-101) |

## 4. The rules

These rules are new or replace older ones. Each text that shellrunner gives to an agent or to the
chat follows them, and nothing else repeats or contradicts them.

**R1 One right hand.** The chat with the user clarifies, hands out, looks up and answers. It does not
do the work itself.

**R2 One task, one agent, one result.** An agent gets one task, finishes it, writes one result and
ends. A new wish is a new task with a new agent.

**R3 The task is the yes, up to the merge.** With the task the user allows everything needed in that
one repository: branch, pull request, fixes, and the merge once the checks are green and the review
is clean. The yes counts only if it comes from the user: from the Claude desktop app, or from a
session the user opened, in a turn the user typed. An agent never gives it, not even to a helper.

**R4 A release is its own task.** A task never releases. Releases are handed out separately ("release
shellrunner"), and that task is the yes for version, merge, tag and publishing of that repository.
In a repository where merging to the default branch puts something live, the merge counts as a
release: a normal task ends there with a green pull request. This holds for every repository, so
hubris.gg needs no exception of its own.

**R5 Some things always ask.** Deleting data, money, credentials and rights, mails, applications and
posts, force pushes to branches of others, deleting remote branches, and anything outside the
repository of the task. No task covers them.

**R6 No messages in between.** Agents do not report progress, do not answer each other and wake
nobody. There is no push notification. The state is in the task list.

**R7 Questions come first.** The chat clears up what is vague before it hands out the task. After
that the agent decides small things itself and writes them into its result. It asks only if
different answers lead to clearly different results that are expensive to undo, or if R5 applies.

**R8 Waiting is free.** No Claude waits for checks, reviews or other tasks. shellrunner waits and
wakes an agent only if there is something for it to do.

**R9 Model and effort follow the kind of task.**

| Kind | For | Model | Effort |
| --- | --- | --- | --- |
| `lookup` | Looking something up, research, a question about code | Haiku | default |
| `feature` | A clearly described change | Sonnet | medium to build, high to verify |
| `bug` | Something wrong in existing code | Sonnet | high |
| `hard` | Security, rights, approvals, unclear or tricky problems | Opus | high |

The chat picks the kind. Another model is used only if the user names it. If the review finds
blocking problems twice in a row, Opus takes over. This replaces "agents run on Sonnet, Opus only if
the user asks for it".

**R10 Every pull request gets a real review.** The first review looks at the whole pull request with
Opus on high. After changes Sonnet on high looks at what changed since the last review. A blocking
finding makes the check red. Author and reviewer are never the same session.

**R11 Agents start light.** A task agent gets the tools for working in a repository and nothing else.
A skill or an MCP server is added only if the task names it.

**R12 Measure new things against the goal.** A feature goes into shellrunner only if it serves the
sentence in section 1.

### Why these models and levels

Anthropic's articles ["Spending your effort"](https://claude.dev/blog/spending-your-effort/) and
["Claude model and effort level in Claude Code"](https://claude.com/resources/articles/claude-model-and-effort-level-in-claude-code)
say: with a detailed specification the results of different levels are much alike; more effort mostly
buys verification and edge cases, above all in security and code review; a skipped step asks for more
effort, a wrong answer in spite of full context asks for a larger model. As answers and code are only
13 % of our usage, less effort saves little; a smaller context saves much.

## 5. How a task runs

1. **The user says what they want.** "In redpanda I want to snooze mails."
2. **The chat clears it up**, with at most three short questions: what should come out, in which
   project, how do we see that it works. Then it says the task back in one sentence and hands it out.
3. **shellrunner starts the agent**: the kind decides model and effort, the account with the most room
   is used, a new worktree starts at the remote's current default branch.
4. **The agent builds**, tests locally, opens the pull request and hands it in with its result text.
   Its turn ends.
5. **shellrunner watches the pull request.** Red check, blocking finding or conflict: it wakes the
   agent once with everything that is open. All clean: it merges.
6. **The task is done.** The result is in the list, the agent is closed, its worktree is removed.
7. **The user asks** "what happened?" and hears what is new, what runs and what waits.
8. **Later: "Release redpanda."** That is a task of its own.

### States of a task

| State | Meaning | Who acts next |
| --- | --- | --- |
| `working` | The agent works, or waits for room in an account | Agent |
| `checking` | The pull request is handed in, checks or review run | shellrunner |
| `needs you` | A question, or something from R5 | User |
| `done` | Merged, released, or answered for a `lookup` | Nobody |
| `stopped` | The user stopped it, or it was given up with a reason | User, if they like |

## 6. User stories

Numbering continues after `prd-3.md`. "Checks pass" and "Verified in the app" mean what they mean in
`prd.md`. Milestones are built in this order, and each one needs only earlier ones. The stories of
PRD 3 that stay are in milestone 20.

### Milestone 16: Reviews that can stand alone

#### US-082: Opus reviews first, Sonnet follows up
**Description:** As a user, I want a thorough review of every pull request, so that I do not have to look over the code myself.

**Acceptance Criteria:**
- [ ] `claude-review.yml` uses `claude-opus-5-5` with `--effort high` whenever the whole pull request is reviewed: opened, reopened, ready for review, and after a push when there is no earlier review to start from
- [ ] After a push with an earlier review it uses `claude-sonnet-5-5` with `--effort high` on the changes since that review
- [ ] Haiku is no longer used, and there is no exception for pull requests that change only docs or a version
- [ ] Changes that only came in by merging the default branch into the pull request are not reviewed again
- [ ] Turn limit and job time limit are raised so that an Opus review of the largest pull request so far (#62) finishes
- [ ] The same workflow runs in shellrunner, league-tracker, redpanda, smashcharacter-lab, casecontrol, hubrisgg-desktop and kontaktpage
- [ ] One pull request per repository shows both models in its logs

#### US-083: The review says whether it blocks
**Description:** As shellrunner, I need a clear result of a review, so that I can decide on the merge without reading text.

**Acceptance Criteria:**
- [ ] Each finding has `severity`: `blocker` (wrong behavior, crash, data loss, security, a lost decision) or `minor`
- [ ] The review job fails while a blocker of this or an earlier review is open, and succeeds otherwise
- [ ] A finding is closed when a later review sees it fixed, or agrees with a written answer in its thread
- [ ] A run again on the same commit reads the answers in the threads
- [ ] A review that could not run (no token, limit reached, time limit) fails with that reason and is not mistaken for a finding
- [ ] Tried with one pull request that has a planted bug and one without

### Milestone 17: Tasks

#### US-099: The gate does not depend on a chef
**Description:** As a user, I want every agent that works for me to stop at what only I may decide, with or without a chef.

**Acceptance Criteria:**
- [ ] Every agent started by a task or by another agent has the gate, through restart, update, sleep, resume and account switch
- [ ] If the record of an agent's level is missing, the gate applies
- [ ] The gate is the same for Windows and macOS
- [ ] Sessions the user opened stay as they are
- [ ] Tests cover each way an agent can start or come back
- [ ] Checks pass

#### US-084: shellrunner keeps the task list
**Description:** As a user, I want one list of everything I handed out, so that nothing depends on a chat's memory.

**Acceptance Criteria:**
- [ ] The host stores tasks with: id, title (at most 40 characters), task text, kind, project, computer, state, agent, branch, pull request, question, result, who gave it, times
- [ ] The list survives a restart of window, host and keeper, an update and an account switch
- [ ] Only the host changes a state; an agent changes only its own task, through `finish_task` and `ask_user`
- [ ] The last 200 tasks are kept; open ones are never dropped
- [ ] Reading the list starts no agent
- [ ] Checks pass

#### US-085: The chat hands out a task
**Description:** As a user, I want to say what I need and have it started, so that I can do this from anywhere by voice.

**Needs:** US-084.

**Acceptance Criteria:**
- [ ] `start_task` takes `title`, `task`, `kind`, `project` (name or folder) and optional `computer`, `follows`, `skills`, `mcp`, `model`; it replaces `start_agent` in the chat and in sessions the user opened
- [ ] A project is found by its name among the repositories shellrunner knows; an unknown or ambiguous name gives the candidates and starts nothing
- [ ] The texts for the Claude desktop app tell it to clear up result, project and definition of done with at most three questions, to say the task back in one sentence, and not to do the work itself
- [ ] The answer is one sentence that reads well aloud and has no id, path or link in it
- [ ] With no room in any account the task is in the list as `working`, waits for room and starts by itself
- [ ] Checks pass
- [ ] Verified by voice from the phone with a chat opened on the PC

#### US-086: The task is the yes, up to the merge
**Description:** As a user, I want a task I hand out to count as my yes, so that I am not asked again for what I just ordered.

**Needs:** US-084, US-099.

**Acceptance Criteria:**
- [ ] A task carries the yes only if the host sees that the caller is the Claude desktop app (process chain, as for approvals) or a session the user opened whose turn the user typed (transcript check, as for `approve`)
- [ ] A task started by a task agent never carries it, whatever the call says
- [ ] The yes covers one repository and ends with the task
- [ ] Everything in R5 still waits for the user, also inside a task
- [ ] The record shows which task allowed which merge
- [ ] Tests: an agent's child process, a subagent, a message from another session and a renamed session get no yes
- [ ] Checks pass

#### US-087: An agent hands in or asks
**Description:** As an agent, I want exactly two ways to end my work, so that my result arrives without a message to anyone.

**Needs:** US-084.

**Acceptance Criteria:**
- [ ] `finish_task` takes `summary` (at most five sentences, in the user's language, readable aloud), `decided` (what the agent decided itself), `verified` (how it was checked) and the pull request if there is one
- [ ] `ask_user` takes one question and up to three options; the task becomes `needs you` and the agent's turn ends
- [ ] For a task with changes, `finish_task` is refused without an open pull request of the task's branch
- [ ] The agent's texts contain R5, R6 and R7 and no mention of other agents
- [ ] An agent whose turn ends without either is reminded once; if it happens again, the task is `needs you` with "ended without a result" and the last answer
- [ ] Task agents have no `send_message`, `list_agents`, `subscribe` or `read_agent_transcript`
- [ ] Checks pass

#### US-088: shellrunner watches the pull request and merges
**Description:** As a user, I want nobody to burn tokens on waiting, and clean work to be merged without me.

**Needs:** US-083, US-086, US-087.

**Acceptance Criteria:**
- [ ] The host asks GitHub about each `checking` task at most every 30 seconds, through `gh`, without starting an agent
- [ ] It merges when all checks of the head commit are finished and green, a review of that commit has no open blocker, and there is no conflict; it merges exactly the commit it checked
- [ ] On a red check, a blocker or a conflict it wakes the agent **once** with everything open at that moment, after all running checks have finished
- [ ] A check that stays red after three attempts makes the task `needs you`
- [ ] A repository without any check and without a review does not merge by itself: the task is `needs you` with the link
- [ ] `gh` missing or not signed in gives `needs you` with the reason
- [ ] Minor findings are written into the result, not worked on in another round
- [ ] The agent never runs the merge itself; the gate still stops `gh pr merge` from an agent
- [ ] Tests with a fake `gh`: green, red then green, blocker, conflict, commit changed between check and merge
- [ ] Checks pass

#### US-089: A merge that goes live counts as a release
**Description:** As a user, I want nothing to go live that I did not order, also where merging is enough for that.

**Needs:** US-088.

**Acceptance Criteria:**
- [ ] The host recognizes such a repository: the newest commits of the default branch have a production deployment on GitHub that belongs to the commit and not to a tag
- [ ] There a normal task ends as `done` with "ready, not live" and the green pull request; a release task merges it
- [ ] If GitHub does not answer, the repository is treated as one that goes live
- [ ] Today this is true for kontaktpage and false for the other six repositories (test with recorded answers)
- [ ] No setting is added
- [ ] Checks pass

#### US-090: A release is a task
**Description:** As a user, I want to order a release separately, so that I decide when something new reaches people.

**Needs:** US-086, US-088.

**Acceptance Criteria:**
- [ ] `start_task` takes `release: true`; the chat says project and what is new since the last release back to the user before it hands this out
- [ ] The task allows, in that repository only: version pull request, merge, the version tag, and publishing a drafted release
- [ ] It follows the repository's own way to release and ends only after the new version is seen live (release published, update feed or page answers with it)
- [ ] The result lists what is new in a few sentences
- [ ] Only one release task per repository runs at a time
- [ ] A task without `release` that tries to tag or publish is stopped by the gate as before
- [ ] Checks pass

#### US-091: A finished task closes its agent
**Description:** As a user, I want finished agents to be gone, so that nothing piles up.

**Needs:** US-087.

**Acceptance Criteria:**
- [ ] When a task is `done` or `stopped`, its agent's terminal is closed and its memory is free, without a question
- [ ] The task's worktree is removed only if its branch is merged and nothing in it is uncommitted or unpushed; otherwise it stays and the result says so
- [ ] Remote branches are not deleted
- [ ] The conversation can still be opened from the task and resumed by the user
- [ ] Sessions the user opened are never closed by this
- [ ] Checks pass

#### US-092: "What happened?"
**Description:** As a user, I want to ask and hear what is done, what runs and what needs me.

**Needs:** US-084.

**Acceptance Criteria:**
- [ ] `tasks` answers the Claude desktop app in sentences that read well aloud: first what needs the user, then what finished since the last time it was asked, then what runs
- [ ] It can be narrowed to a project, a state or one task, and one task gives the full result with its link
- [ ] Tasks of the group's other computers are included while these are reachable
- [ ] The answer for ten tasks is at most 1,500 tokens
- [ ] A new chat gives the same answer as an old one
- [ ] Checks pass

#### US-093: Answering a question
**Description:** As a user, I want to answer an agent through the chat, so that it goes on at once.

**Needs:** US-087, US-092.

**Acceptance Criteria:**
- [ ] `answer_task` gives the user's answer to a task that needs it; the agent wakes and goes on, also after hours of sleep
- [ ] The same rule as for the yes decides who may answer (US-086)
- [ ] Approvals for R5 stay approvals: the chat reads them and passes the yes on with `approve`
- [ ] An answer to a task that no longer waits says so and changes nothing
- [ ] Checks pass

#### US-094: A follow-up is a new task
**Description:** As a user, I want to say "and now also …" without filling up an old conversation.

**Needs:** US-085.

**Acceptance Criteria:**
- [ ] `start_task` with `follows` gives the new agent the title, result, decisions and pull request of the earlier task, not its conversation
- [ ] While the earlier task is still `working`, the chat can add a note to it instead; the agent reads it at its next step
- [ ] `stop_task` ends a task at once and leaves branch and worktree
- [ ] Checks pass

#### US-095: The Mac helps
**Description:** As a user, I want macOS and iOS work to happen on the MacBook without thinking about it.

**Needs:** US-087.

**Acceptance Criteria:**
- [ ] A task for `computer` "MacBook" runs there like any other and is in the same list
- [ ] A task agent can start **one** helper at a time on another computer for a part of its task, with the branch to work on; the helper's result wakes the agent once
- [ ] A helper cannot merge, release or start helpers
- [ ] An unreachable computer gives a clear reason; the task goes on without it or becomes `needs you`
- [ ] Checks pass
- [ ] Verified between a Windows PC and a Mac

### Milestone 18: Light agents, the right model

#### US-096: Agents start light
**Description:** As a user, I want an agent to load only what it needs, so that my limits go into the work.

**Acceptance Criteria:**
- [ ] A task agent starts without skills, plugins and foreign MCP servers, and with these built-in tools only: Bash, PowerShell (Windows), Read, Edit, Write, Grep, Glob, WebFetch, WebSearch
- [ ] `skills` and `mcp` of the task add exactly what they name
- [ ] shellrunner's hooks, the user's and the project's CLAUDE.md still apply
- [ ] shellrunner's own tools for task agents take at most 1,500 tokens
- [ ] The first request of an agent has at most 25,000 tokens besides the task text, measured in shellrunner, redpanda and league-tracker on both accounts and written down in `architecture.md`
- [ ] A task agent summarizes its conversation at 150,000 tokens; sessions the user opened keep their own setting
- [ ] The user's own terminals are not changed
- [ ] Checks pass

#### US-097: Model and effort follow the kind
**Description:** As a user, I want each task to run on a fitting model without choosing one.

**Needs:** US-085.

**Acceptance Criteria:**
- [ ] The table in R9 is in one place in the code and in the texts for the chat
- [ ] A `feature` agent that hands in is first set to high and asked to verify: run what it built, look for edge cases, read its own diff; then it hands in again
- [ ] Measured: after the change of effort at least 80 % of the next request is read from the cache; otherwise `feature` runs on high from the start
- [ ] The task list shows model and effort
- [ ] Checks pass

#### US-098: Opus takes over after two failed reviews
**Description:** As a user, I want a stuck task to get a stronger model instead of more rounds.

**Needs:** US-088, US-097.

**Acceptance Criteria:**
- [ ] After the second review in a row with a blocker, shellrunner starts a new agent with Opus on high in the same worktree and closes the old one
- [ ] The new agent gets the task, the pull request and the open findings, not the old conversation
- [ ] If Opus gets two reviews with a blocker as well, the task is `needs you` with a short reason
- [ ] The result says that Opus took over
- [ ] Checks pass

### Milestone 19: No chef session

#### US-100: Chef sessions are removed
**Description:** As a user, I want one way to work and no roles to set up.

**Needs:** US-085, US-092, US-099.

**Acceptance Criteria:**
- [ ] The chef mark, chef mode, the chef setting, the crown, the rules between chefs, `subscribe` and the texts about the chef are gone from the host, the window, the iPhone app and the MCP texts
- [ ] An old `chef` setting is ignored and removed; a former chef session goes on as a normal session with its conversation
- [ ] Running agents of a former chef keep working and keep the gate
- [ ] A computer with 0.6 and one with 0.7 in the same group show each other's agents; a task for the old one says "update shellrunner there"
- [ ] A session the user opened can still list agents, read transcripts, send a message, hand out tasks and pass on the user's typed yes
- [ ] The decisions that only concern chefs are marked `[superseded <date>]`
- [ ] Checks pass

### Milestone 20: The clean-up of PRD 3

Built as listed in section 3: US-060, US-061, US-062, US-063, US-066, US-067, US-068, US-069, US-070,
US-071, US-073, US-075 and US-076, with the acceptance criteria of `prd-3.md`. Criteria that
name a chef session apply to the chat or drop out with US-100. US-075 and US-076 are built with
milestone 17, because every task needs them.

### Milestone 21: What you see

#### US-101: Tasks have their own place in the sidebar
**Description:** As a user at the desk, I want to see my tasks at a glance, apart from the terminals I opened.

**Needs:** US-084.

**Acceptance Criteria:**
- [ ] A group "Tasks" stands above the workspaces; it is hidden while there are none
- [ ] One 24 px row per task: status dot, title, project; order: needs you, working, checking, then one line "N done" that unfolds in place
- [ ] A click on a running task opens its terminal; a click on a done one shows its result with the link and "Open conversation"
- [ ] A task that needs the user shows its question with the options and can be answered there
- [ ] Task agents are no workspaces, have no shortcut number and send no notification; right click offers "Make workspace"
- [ ] Under about 230 px the project disappears; at most eight rows, then "+ N more"
- [ ] Existing tokens and `StatusDot` tones only; no setting is added
- [ ] Checks pass
- [ ] Verified in the app (Chrome DevTools or Playwright), dark, light and with a narrow sidebar

#### US-102: A newcomer understands it
**Description:** As someone who opens shellrunner for the first time, I want to know what it is for and hand out my first task.

**Needs:** US-070, US-071, US-101.

**Acceptance Criteria:**
- [ ] The README starts with the sentence of section 1 in its words, and its picture shows: you, Claude app, tasks, agents, merged result
- [ ] After the consent of the first start one screen says what to say to Claude, with one example sentence, and shows whether the Claude desktop app is connected
- [ ] It says in one line that the computer and the Claude desktop app must be running, and how to open the chat on the phone
- [ ] Without the Claude desktop app, the same works from a session in shellrunner, and the screen says so
- [ ] Checks pass
- [ ] Verified in the app with an empty data folder

## 7. Functional Requirements

| ID | Requirement |
| --- | --- |
| FR-82 | The whole pull request is reviewed by Opus on high, changes after a review by Sonnet on high |
| FR-83 | A review with an open blocker makes its check red |
| FR-84 | The host keeps every task with state, question and result; no agent is needed to read it |
| FR-85 | The chat and sessions the user opened hand out tasks with `start_task` |
| FR-86 | A task carries the user's yes up to the merge in one repository, only if the host sees that it comes from the user |
| FR-87 | A task agent ends its work only with `finish_task` or `ask_user`, and sends no messages |
| FR-88 | The host watches pull requests and merges exactly the commit that is green and reviewed |
| FR-89 | Where a merge goes live, a normal task ends with a green pull request |
| FR-90 | Version, tag and publishing happen only in a release task the user ordered |
| FR-91 | A finished task closes its agent and removes its clean, merged worktree |
| FR-92 | `tasks` tells what needs the user, what is new and what runs, in sentences |
| FR-93 | The user's answer wakes exactly the agent that asked |
| FR-94 | A follow-up starts a new agent with the earlier result, not the earlier conversation |
| FR-95 | A helper on another computer works for one task and cannot merge, release or start others |
| FR-96 | A task agent starts with at most 25,000 tokens besides its task |
| FR-97 | Kind decides model and effort; after two reviews with a blocker Opus takes over with a fresh conversation |
| FR-98 | Every agent that another one or a task started has the gate, also when its record is missing |
| FR-99 | There is no chef session, no chef setting and no rule between chefs |
| FR-100 | The sidebar shows tasks in their own group, apart from workspaces |

## 8. Non-Goals

- No service on the internet and no connector of our own: the phone reaches shellrunner through the chat that was opened on the PC
- No push notifications about tasks
- No release that happens by itself, on a schedule or because all tasks are done
- No VPS or other server as a place for agents; the PC is the workstation, the Mac is for macOS
- No waking of a computer that is off
- No planning agent between the chat and the task agents, also not under another name
- No splitting of a task into several agents by shellrunner; the helper on another computer is the one exception
- No task list in the iPhone app in 0.7.0; the app loses its chef parts and keeps terminals and approvals
- No settings for models, effort, reviews or the number of agents
- No change to limits, account switches, the group and its connection

**Contradicts earlier texts, replaced by this PRD:**

- PRD 2: US-054 (`subscribe`, agents steer each other), the default "Sonnet, medium" of US-056 and the profile `lite` of US-057
- PRD 3: goals about chef sessions, 4.6 point 4, 4.7, 4.9 point 3 as far as it names the chef, 4.12, "a merge needs a real yes of the user" where the task is that yes
- Decision 2026-12-19 "Opening a pull request needs no yes any more; merging does": merging needs no second yes inside a task
- The decisions of 2026-12-18 and 2026-12-19 about the chef session, chefs of other computers and who closes an agent
- CLAUDE.md, project memories: "Opus is the advisor, subagents only Haiku" and "Push, PR, merge and tag still need the user's go"

## 9. Design Considerations

- The group "Tasks" uses the row of PRD 3, 4.12: 24 px (`control-sm`), `xs` text, `StatusDot` tones `unread` (needs you), `busy` (working, pulsing), `off` (checking), `ok` (done). No new token.
- The result view is text in the existing side panel: summary, "Decided", "Verified", link. No new kind of window.
- Words in the app and for the chat are the same five states as in section 5.
- What is read aloud has no ids, paths, hashes or links. The chat gives these only when asked.

## 10. Technical Considerations

- **Task store:** a new file in the data folder next to the record, written like the approvals book
  (`bus::write_json`). The entry points at the tab; the tab no longer holds the task.
- **Gate:** it already hangs on `grant` of the tab and not on the chef (`steered` in `chef.rs`,
  `gate` in `approvals.rs`); only `pass_on` asks for the chef. `chef.rs` keeps the proof of the
  desktop app (`is_desktop`), levels and the record, and loses the rest; it gets a new name.
- **Who is the user:** `is_desktop` for the Claude desktop app, `asked_by_user` for a session the user
  opened. Both exist. Known gap, accepted before: text that such a chat reads can talk it into handing
  out a task. A merge can be undone, and releases and R5 stay apart from it.
- **Merging** is done by the host through `gh pr merge --match-head-commit`, so neither the gate nor
  auto mode stands in the way, and GitHub's auto-merge, which none of the seven repositories has
  switched on, is not needed.
- **Light start**, measured on 2026-12-19 in an empty folder on Claude 2, first request with Sonnet:

  | Switches | Tokens |
  | --- | --- |
  | `lite` as in 0.6.0, without shellrunner's server | 36,467 |
  | plus all plugins off (`enabledPlugins` in `--settings`) | 29,758 |
  | plus `--disable-slash-commands` | 28,829 |
  | plus `--tools` with the working tools only | 10,834 |
  | plus shellrunner's MCP server as it is today | 16,045 |

  The rest up to today's 60,000 comes from the repository's files, hooks and the long task text. The
  level already passes one `--settings` file, so both go into one file.
- **Plugins off** also means that the security review plugin of Claude 1 does not run for task agents.
  The review of the pull request covers it.
- **Compaction at 150,000 tokens:** `CLAUDE_CODE_AUTO_COMPACT_WINDOW`. In the measured transcripts this
  would have saved about 13 %, the light start about 11 %, both together about 20 %.
- **Live repositories:** `GET /repos/{owner}/{repo}/deployments`. kontaktpage has a production
  deployment for every merge commit; the others have none since September, or only for version tags.
- **Waking:** an answer wakes a sleeping agent only with the fix of #65 (0.6.1).
- **Order of building:** milestone 16 first, as everything after it relies on the review; then 17,
  which starts with the gate (US-099), and 18; then 19, so that the chef goes only when its
  replacement works; 20 and 21 last.

## 11. Success Metrics

Measured with the same script over the first 20 tasks with 0.7.0, against section 1:

- First request of a task agent: at most 25,000 tokens besides the task (was about 60,000)
- Average context per step of task agents: at most 100,000 tokens (was 160,000)
- Usage for steering, that is chat, questions and answers: at most 15 % (chef sessions: 41 %)
- Turns started by a message of another agent, apart from a helper's result: 0
- At least 8 of 10 clearly described tasks end in `done` without a question
- At most two reviews per pull request on average (#62: four)
- At most one yes per task, and that is the task itself, unless R5 applies
- After a review without a blocker: no bug fix for that change within two weeks in 9 of 10 cases

## 12. Decisions taken

By the user on 2026-12-19:

1. The chat is the right hand; a session in between is not needed.
2. A task is the yes up to the merge. It may come from the voice chat or from a session the user opened.
3. Tasks do not release. Releases are ordered separately.
4. One task, one agent, one result, then it ends, like Anthropic's subagents. Results are not sent, they are asked for.
5. The PC is the workstation, the MacBook an extension for macOS. No VPS, no push notifications.
6. Opus may be used for hard tasks and after two failed reviews.
7. The whole pull request is reviewed by Opus on high, follow-ups by Sonnet on high, in all seven repositories.
8. The open clean-up of PRD 3 ships together with this PRD in 0.7.0.
9. Saving applies to idle work, not to the quality of the steering: the user's own session stays on Opus.

Chosen while writing, open for a veto:

- shellrunner merges, not the agent (US-088)
- Where a merge goes live it counts as a release; today that is kontaktpage (US-089)
- Task agents summarize at 150,000 tokens (US-096)
- `feature` tasks verify on high before handing in (US-097)
- Clean, merged worktrees of finished tasks are removed (US-091)

## 13. Open Questions

- Does a chat that is started on the phone itself reach shellrunner, or only one opened on the PC? To be tried with US-085; the first-start screen says what is true.
- Does a change of effort in the middle of a task keep the cache with Sonnet? Decided by the measurement in US-097.
