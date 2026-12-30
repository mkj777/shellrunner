# Design system

shellrunner is a console grown out of its app icon: graphite surfaces, thin lines instead of boxes,
one signal color. It is dense and quiet, and the terminal is the largest thing on screen.

## Brand

| Element | Rule |
| --- | --- |
| Mark | Prompt chevron and lime cursor (`ui/brand/BrandMark.tsx`, app icon `ui/brand/app-icon.svg`) |
| Signal color | Lime. It means "yours, selected, on": primary button, switch, focus ring, cursor bar |
| Cursor bar | A 2 px lime bar marks the selected row or tab (`cursor-bar`), never a filled color |
| Micro labels | Mono, uppercase, spaced, muted (`label-mono`) for section names and column heads |
| Runway | Limits are ten boxes of one size with 2 px between them, one for every 10 %; a wider bar has wider boxes, not more; green below 50 %, amber from 50 %, red from 85 % |
| Voice | Short labels; at most one hint line per setting; no explanations of how it works |

## Tokens

All values live in `src/styles/tokens.css`, in layers that only read the layer above:

| Layer | Holds | Read by |
| --- | --- | --- |
| Primitives | `--graphite-*`, `--lime-*`, `--ansi-*`, … raw colors | the next two layers |
| Brand | `--brand`, `--brand-hover`, `--brand-ink` | semantics |
| Semantics | surfaces, lines, ink, accent, states, `--term-*` | components and `TermView` |
| Tailwind theme | colors, fonts, type sizes, radii, shadow, spacing | utility classes |

A theme overrides the brand and semantic layers; components do not change. The Tailwind theme
removes the default colors, fonts, sizes, radii and shadows, so only these names exist.

| Group | Names |
| --- | --- |
| Surfaces | `canvas` (terminal), `chrome` (bars, sidebar, dialogs), `overlay` (menus, tooltips), `field` (inputs), `hover`, `selected`, `track`, `scrim` |
| Lines | `line`, `line-strong`, `line-hover` |
| Text | `ink`, `ink-secondary`, `ink-muted`, `ink-faint`; `system` for the marks of operating systems |
| States | `accent`, `ok`, `warn`, `danger`, `claude`, `close`; the two sides of a diff `diff-here`, `diff-there`; who does a step `flow-you`, `flow-agents`, `flow-shellrunner`, `flow-github` |
| Type | `micro` 10.5, `xs` 11.5, `sm` 12.5, `base` 13, `lg` 14, `title` 16 px; `font-sans`, `font-mono` |
| Radii | `xs` 2, `sm` 4, `md` 6, `window` 12 px |
| Sizes | `titlebar` 36, `tabbar` 32, `control` 28, `control-sm` 24 px; a pane tab is 200 px and shrinks only in a full pane |
| Layers | `layer-raised`, `-handle`, `-notice`, `-edge`, `-dialog`, `-popup`, `-tooltip` (`styles/index.css`) |

No fonts or images are loaded from the network.

## Components

Interactive behavior comes from [Base UI](https://base-ui.com), styled with Tailwind. Features use
the wrappers in `src/ui`, never Base UI directly.

| Component | Variants and sizes | Built on |
| --- | --- | --- |
| `Button` | `primary` (one per view), `secondary`, `quiet`; `md`, `sm` | Button |
| `IconButton` | `md`, `sm`, `xs`; its label is name and tooltip | Button |
| `Switch` | on, off, disabled | Switch |
| `Checkbox` | on, off, mixed, disabled | Checkbox |
| `Select` | | Select |
| `Dialog`, `DialogBody`, `DialogActions` | | Dialog |
| `Choice` | two or three buttons as one choice; can be undone, `danger`, disabled | Toggle Group |
| `PointMenu` | items with icon, shortcut, check, `danger`, separators | Menu |
| `Tip`, `TooltipProvider` | `top`, `bottom`, `left`, `right` | Tooltip |
| `InfoMark` | explains a row when pointed at or focused; also the description for screen readers | Tooltip |
| `SideTabs` | sections on the left, with `WarningDot` | Tabs |
| `TextField` | with or without a trailing button | Input |
| `RenameInput` | rename in place | Input |
| `SettingRow`, `SectionLabel`, `StatusDot`, `WarningDot`, `Warning`, `Badge`, `Kbd`, `Runway` | presentation only | plain elements |
| `SystemMark` | `macOS`, `Windows`; white at 70 % (`system`), 12 px | SVG |
| `ProviderIcon` | `claude`, `codex`, `opencode`, `antigravity`, `copilot`, `cursor`, `pi`, `hermes`; `plain` in the color of the text | SVG, `hermes` PNG |

States, the same everywhere: hover raises the surface (`hover`), selected is `selected` plus the
cursor bar, keyboard focus is a lime outline (`focus-ring`), disabled is faded and takes no input.

## Layout

- **Launcher:** the plus button lays a centred list over the workspace area: a plain terminal (chosen first), a folder, then recent GitHub projects with the GitHub mark, other projects and folders. What it opens stands at the top of the list, below the pinned ones.
- **Held prompt:** a small raised pill at the top right of the terminal: when the prompt is sent, `Send now` and a quiet `Cancel`; the terminal itself is not covered, so the text in its input stays readable.
- **Switching accounts:** only the switching terminal is covered, fading in: the brand mark with a blinking cursor, the account's name and a thin accent bar running; still with reduced motion.
- **Limits:** a band on the slightly darker `canvas` surface at the sidebar's top, edge to edge, no card. Closed it has one line for every account that is not hidden: mark, name and its use of both limits in two columns, headed `5h` and `7d` in the title line; an account with only a monthly limit shows it as `30d 41%`. Before them, in `danger`, stands only the moment its 7-day limit will be used up (`Thu 07:46`, on a narrow sidebar `Thu`). On hover or keyboard focus the same band grows over the list and each line unfolds one bar per limit with percent and, muted, the time to reset (`in 2h 19m`; without `in` on a narrow sidebar). Where there is no reset it says why: `unused`, `expired`, `loading` or `no data`. At the right of the name, only while open, stands a refresh icon with the time since the last update (`now`, `25 min`, `3 h`); a narrow sidebar leaves out the plan for it. An account with an expired login has dashes instead of its values while closed, and open `token expired` in `warn` under the bars; the reason of any other failed fetch stands there in `ink-faint`. The tooltip is only `Click to refresh` or `Token expired`. Below the accounts, only while open, a thin line and one row: a muted `Installed` and at the right the mark of each agent CLI found on this computer, 12 px and quieter than the limits above at 50 % opacity, Codex and Antigravity in color and the others in white; its tooltip is name and version. Without any the row is missing.
- **Sidebar bar:** at the bottom, settings and the coffee switch together on the left, `md` on every platform; the load on the right.
- **Load:** at the right end of the sidebar bar in mono `micro`, muted: `CPU 34%` and `MEM 61%`, side by side, on a narrow sidebar one over the other. Only the color says that it gets tight: `warn` from 85 % CPU and 80 % memory, `danger` from 95 % and 90 %, each only after 10 seconds in a row and gone again after as long. The tooltip is one table: computer, terminals and, muted, the three workspaces that need the most, then the free space of the projects' drive under a line, `warn` from 30 GB down, `danger` from 10 GB. A value that cannot be read is a dash or missing.
- **Workspace row:** one line of 28 px (`control`, `lg` text): its pull request if it has one, the name and the icons of its agents. It has no close button: only `Close` in its menu (right click) closes it. A pinned row, also of an opened agent, has no mark: pinned ones stand on top of their section, and the tooltip says `Pinned`. Signs, and names behind them, line up with those of the opened agents on the first level. The tooltip has the whole name, who started it, the repositories and the pull request. A detached terminal is one line too, with its repository in the tooltip. After a day the row dims to `opacity-45` and rises to `opacity-80` when pointed at or focused, unless it is selected, working or waiting.
- **Context:** before the icons of its agents a row has the size of its largest context in mono `micro`, only from 120k on in `warn` (`145k`) and from 200k on in `danger`. The tooltip always says it (`Context 84k`), then `Cache cold: next prompt costs more` 55 minutes after the last turn of a Claude, and `Used about 12% of 5h, 3% of 7d`, with the name of the account before it if there are several. What is not known is left out.
- **Working agent:** a thin ring of 18 px turns around the icon of an agent that works, one turn in 1.8 s: a lime light that fades out behind itself on a faint full ring, and the icon mixed with lime (`working`). The background and the name of the row stay calm. Only `transform` moves; with reduced motion the ring stands still. A terminal that works without an agent has the `Terminal` icon while it does.
- **Opened agents:** workspaces another session opened stand under it on the darker `canvas` surface, one 24 px row (`control-sm`, `xs` text) each: the name of its GitHub repository without the owner (the given name without one, or once the user renamed it) and the `ProviderIcon`; the given name and the repositories stand in the tooltip. Before the name stands a column for the pull request, as wide as the longest number in the sidebar, at least four digits, so signs and names of a level line up and nothing moves when a pull request comes. Without one it holds a pale `GitPullRequest` with dashes for the number, `––––` (`ink-faint` at 60 %), which is no button and is called `No pull request`, also in the tooltip of the row. The surface and the smaller text tie them to their session, without a dot or line. Each further level stands as a stair 16 px further in, sign and name together, or 10 px on a sidebar below 270 px; from the fifth level on a step is half as wide, so that names keep their room (`indent` in `domain/families.ts`). The tooltip has the same as that of a workspace row. Dragging a session takes them along; an opened agent moves only among those beside it. A task of the Claude desktop app and an agent whose session is gone have the same row at the first level, but on the surface of the sidebar and in a section of their own.
- **For you:** the first section of the list, over all computers, headed `For you` with a lime count; the heading sticks to the top while the list scrolls. It holds what the user has to do, each once and in one row like that of an opened agent: number, name, then one lime word (`Approve`, `Answer`, `Decide`, `Merge`, `Look`) that acts like the row itself. What stops an agent stands first, then what is finished, the latest first. A task moves here from its section and back; a workspace of the user's own keeps its row and only gets an entry here. A pull request without an agent has `ExternalLink` in place of the icon and opens on GitHub; a held call opens its dialog. Of more than nine rows eight show, then `4 more`. The tooltip adds the reason, since when it waits and the project. While nothing waits the heading is `ink-faint` with `nothing` beside it. If GitHub does not answer, a line in `warn` says so with the time of the last answer, and the rows stay.
- **Sections:** under each computer `Workspaces`, then `Later for you` (tasks that will wait for a look), `Tasks` (agents that build nothing on a branch of their own and have no session) and `Autopilot` (tasks that go on to the merge by themselves), each with a heading in `label-mono`, `ink-faint`, and none where the section is empty. Rows of `Autopilot` are dimmed like stale ones; its heading has the number and folds them away. A task stands in its section also if a session started it, which the tooltip names; agents without a branch of their own stay under their session. A task whose pull request is over and was not on autopilot stands like one of these, as nothing is left to look at. An agent whose account is full says `until 17:40`, on another day `until Mon 17:40`, in `warn` and is not dimmed. One whose merge conflict is solved only after another merge says `after #209` in `ink-muted`; pointing at it names the file both change. Pinned ones stand first in their section; dragging moves a task only among those of its own session.
- **Whose agent it is:** every row of a workspace and of an opened agent carries one `ProviderIcon` for each provider and account in its tabs, Claude too, always as the last thing at the right, so that the icons line up and never move; 12 px, all in the same muted gray unless they work, and at 45 % opacity while they neither work nor wait. One that waits for the user has a 7 px lime dot at its upper right corner, without a number; a terminal without an agent that waits shows its icon for it. Three fit, two on a sidebar below 270 px; of more those that wait come first, then the working ones and `+2` says how many are left. The tooltip has a line for each with the name of its account and how many of its terminals work (`Claude, Work: 1 of 2 working`) or wait (`Codex: waiting for you`). On another computer there is one icon for each provider, as its accounts are not known here. Without an agent the place stays empty.
- **Pull request:** a row whose agent has an open pull request carries icon and number in mono `micro`, before the name. The number is filled up with zeros to the width of the column (`0045`); tooltip and button name say it without them: a draft with the dashed `GitPullRequestDraft`, one ready for review with `GitPullRequest`, and its row does not dim. Its color says where checks and review of the newest commit are: `warn` while anything runs and nothing failed, else muted for a draft, also with a failed check, which its agent takes care of. One ready for review is `danger` once a check failed, muted if one was cancelled and has no other result, and `ok` if it can be merged, also where there are no checks. The tooltip and the name of the button say it in words, with the failed or cancelled checks and, for a draft, that a review is still to come. Skipped checks do not count, of several runs the latest does, and a cancelled run not at all if another one has results. It is a button that opens the pull request. Once it is over and the agent is still there, it is muted with `GitMerge`, or `GitPullRequestClosed` without a merge, and its tooltip says why the agent stays. A workspace of the user's own keeps it for a day after that. In a workspace row nothing stands there without one.
- **Terminals out of reach:** the area of the terminals shows the logo, one line in `font-semibold`, one or two short lines in `ink-muted` and the way out as buttons, centered. While the window connects it stays empty for 1.5 seconds. The sidebar stays usable, and the line of the own computer does not change when nobody answers.
- **Update:** the hint in the sidebar has the version in `font-semibold`, or the progress in its place, then one row for the app and one for the terminals with icon, name and, on the right, what happens: `keeps running` in `ok`, `will end` in `warn`. `Install` fills the width; it is `primary` only if the terminals stay. The dialog repeats both parts, each with a 1 px line below it, also above the buttons, with at most five notes for the app and three for the terminals, then `and 4 more`. Terminals without anything new say `No Changes`. The initial focus is on the button that ends nothing.
- **Dialog buttons:** all in one row, equally wide, together as wide as the text above them; the `primary` one is on the right. Only dialogs with such rows have a line above them. A label has at most three words so that it stays on one line. The text above says in one or two short sentences what happens, with numbers instead of names, and never repeats the title.
- **Closing with subagents:** the question (`w-130`) has one row for the workspace and one for its subagents, with icon, name or number and, on the right, `still working` in `warn` or `not working` muted, each with a 1 px line below it. One sentence below them says that the subagents can stay open. `Close workspace` closes only the workspace, is the `primary` button and has the initial focus; `Close all` stands left of it. The question comes whenever subagents stand under the workspace, also when nothing works. A workspace without subagents keeps the question in one sentence.
- **Held calls:** a workspace with a held call stands in `For you` with `Approve`, which opens a dialog (`w-150`) with one entry per call, separated by lines: `Permission prompt: Bash` or `Blocked by auto mode: Bash` with the workspace, the folder in mono, the reason, what the agent says, the whole call in a `field` block, then `Deny` and `Approve once`. No answer for all at once; the dialog closes with the last one. Focus starts on the dialog, not on a button.
- **Welcome:** one dialog after the first consent: the sentence for Claude in a field, a dot and one line for the Claude desktop app, and one line each for what must be running and for the phone.
- **Computer line:** a bar of 28 px on `overlay` between two `line-strong` lines, with 16 px of room above the bar of every further computer: the `SystemMark` once the system is known, name, chevron and, always visible, its plus. The chevron shows on hover, on focus and while folded. Only a computer that is not connected says so, with `offline`; a narrow sidebar shortens only the name; folded it carries an `unread` dot while anything waits, and the busy dot.
- **Sidebar:** full-width sections (limits, for you, workspaces, other computers, detached, update) separated
  by 1 px lines. No cards. Rows span the whole width.
  Every row is one line.
  Dragging a workspace shows a 2 px accent line where it lands.
- **Settings:** a dialog (`h-160 w-212`) with the tabs General, Accounts & agents, Models, Devices, Keyboard shortcuts,
  Workflow and Advanced on the left. One `SettingRow` of 40 px per setting, rows separated by lines, no cards; a tab with two subjects gives
  each a `SectionLabel`. Values stand muted beside the name, explanations only at the `InfoMark`, warnings always in `warn` under
  the name. Models has one line per task that opens to its reasons, sources and other choices; what does not run on the accounts
  here is dimmed and says why, and what the user changed carries the tag "Yours" in `accent`. A tab that holds a warning carries a `WarningDot`; which do is decided in `domain/settings.ts`.
- **Workflow:** drawn from the one list in `domain/workflow.ts`. The colors `flow-you`, `flow-agents`, `flow-shellrunner` and
  `flow-github` say who does a step, and the name always stands beside it. Dashed lines lead back to an earlier step.
- **Window:** 12 px radius, 1 px border; maximized without either.

## Comparison

A view that compares two things and changes them follows these rules:

- **Grouped by what the user can do**, not by what the things are: decide, take, send, cannot.
- **One line per entry:** icon, name, kind, state. The group already says where it comes from, so the
  line repeats no computer names.
- **A checkbox takes the obvious direction**, the group's checkbox takes the group. An entry without
  an obvious direction has none.
- **One question at a time:** the open entry shows why it differs, its choices in one row and one
  sentence of what the chosen one does. Nothing is explained before it is chosen.
- **Said once:** no help paragraph and no legend; column heads carry the names and counts.
- **Out of sight until asked:** identical entries and what is never synced.

## Icons

[Lucide](https://lucide.dev) through `ui/Icon.tsx`, stroke width in real pixels. The only others are
the BrandMark and the Claude and Codex icons from
[LobeHub Icons](https://github.com/lobehub/lobe-icons) (MIT), Codex in its form without a background, and the Antigravity icon from
[antigravity.google](https://antigravity.google/favicon.svg), without its round background; the marks
belong to Anthropic, OpenAI and Google and only name their accounts and terminals. Claude, Codex and
Antigravity stand in their own colors everywhere but in the rows of the sidebar list. The marks of Apple (from
[Simple Icons](https://simpleicons.org), CC0) and Windows stand only in the line of a computer and name its system.

## iPhone

The iPhone app is the same console on a smaller screen: graphite, thin lines, one lime signal, mono
for everything that is a name, a state or a number. It uses no system list, form or tab bar look;
only alerts, confirmation dialogs, the keyboard and the camera are the system's. Dark only.

Held calls: a `warn` banner under the header opens a sheet with one card per call, the same content and
words as in the window, and `Approve once` above `Deny` over the whole width.
Tokens are `ios/App/Theme.swift` (the semantic layer of `tokens.css`), the marks `Brand.swift`,
the parts `Components.swift`.

### Brand

| Element | Rule |
| --- | --- |
| Mark | Chevron and lime cursor bar, drawn in code (`BrandMark`), the same as `BrandMark.tsx` |
| Wordmark | Mark and "shellrunner" in mono: top of every page, large on the first screen |
| Signal | Lime means yours, selected, waiting for you: primary button, cursor bar, `❯`, waiting dot |
| Fonts | System sans and system mono, as the desktop uses the system's; mono for names, states, numbers |

### Scale

| Token | Value |
| --- | --- |
| Type | micro `caption2`, xs `caption`, sm `footnote`, base `subheadline`, lg `body`, title `title3` (mono); all scale with Dynamic Type |
| Radii | xs 2, sm 4, md 6 |
| Space | 4, 8, 12, 16, 24 |
| Touch | 44 pt is the least a tappable thing measures, also when it looks smaller |
| Bar | 56 pt tab bar, 1 px lines |

### Parts

| Part | Rule |
| --- | --- |
| Tab bar | Thin line on top, mono uppercase labels, a 2 pt lime bar over the selected item; New workspace is the one lime button in it and acts, it is no page |
| Header | Wordmark left, a muted mono count or the page name right, line below |
| Section label | Mono, uppercase, spaced, muted |
| Row | Full width, 44 pt or more, no card; a waiting row has the cursor bar |
| Computer chip | Dot, name, state; the chips share the width; lime outline when one filters the list |
| Limits band | On top of the computers, on `chrome`, once for all of them: closed only accounts at 85 % or more or running out, open one line per limit |
| Computer line | With two or more computers: chevron, dot, name; folds its workspaces and then shows waiting and busy |
| Workspace block | A head on `field` (name, terminals and repository, age, badge, menu), its terminals under it on a guide line, space between blocks |
| Status dot | `ok`, `off`, `unread` (lime), `busy` (clay, pulses), `warn` |
| Button | `primary` (one per view), `secondary` outlined, `quiet`, `danger` outlined in red |
| Key cap | Mono, outlined, on `field`: Esc, Shift+Tab, Ctrl+C, arrows, Enter |
| Field | `field` well, thin line, lime line when focused |
| Notice | A 2 pt bar in the colour of what it says, then one sentence |

### Screens and their stories

| Story | Where it is seen |
| --- | --- |
| US-030 computers | Chips under the header: online, not reachable, update needed; the unreachable and Tailscale sentences are notices; a waiting agent is a lime dot with "waiting" and the cursor bar; limits band, computer lines and workspace blocks |
| US-030 join | First screen: large wordmark, the two steps (Tailscale, then scan), one primary button |
| US-031 chat | Monospaced text on `canvas`; `❯` for the user; tool calls one muted line that opens; code and tables scroll sideways on `field`; working is a pulsing dot; a question is outlined buttons; Esc, Shift+Tab and Ctrl+C are key caps above the input |
| US-032 open and close | New workspace in the bar opens a terminal, on the chosen computer or the one asked for; the workspace menu opens or closes; closing a running agent asks first |
| Settings | Default folder per computer as fields; the group with invite and leave (red) in one row, QR and code under it |

The chat lies over the page with its bar, so the bar slides with the page and never fades.

## Rules for new features

1. Use semantic tokens. A value that does not exist becomes a token first.
2. Use a component from `ui`. A new interactive pattern is a new wrapper around Base UI there.
   Layout and domain views need no Base UI.
3. `ui` knows nothing about features, hosts or accounts.
4. Rules and calculations go to `domain`, as functions without UI.
5. Embedded browsers are native windows above the HTML: whatever floats over a pane must report it
   (`setOccluder`, `suppressBrowsers`).
6. Tests select by role, name or `data-*`, never by styling classes.

## What the rework replaced

The old UI had hand-built menus, selects, tooltips and dialogs, `title` tooltips, long
explanations in the settings, cards in the sidebar and status dots for providers. Kept:
the terminal and browser views as plain DOM, the host protocol and every function.
