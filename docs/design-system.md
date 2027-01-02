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
| Runway | A continuous track filled to the percentage used. Green below 50 %, amber from 50 %, red from 85 %. |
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
- **Limits:** a compact band above the sidebar footer. Each visible account has a 24 px row with its colored provider mark, name and aligned 5-hour and 7-day percentages. A monthly-only account names its window. The band opens upwards on hover or keyboard focus and shows bars, reset times, plans where they fit, forecast and age. A missing reading shows a muted 0% and `no data` or `loading` in the details. Each window keeps its last reading until its reset. The band keeps the severity colors and shows the age in the details. Nothing in it says why values could not be fetched: no error text and no expired login, only their age grows. Account rows are read-only.
- **Sidebar bar:** the computer's load sits on the left. A highlighted approval control appears on the right for held calls without a workspace.
- **Title bar:** the coffee switch and settings stand at the right, set off from the window buttons by a short vertical line; on macOS there are no window buttons and no line.
- **Load:** two small lines at the left of the sidebar bar, in two columns with the figures flush right: CPU above GPU, MEM above `DISK` (the space left on the fullest drive of the projects). The tooltip has one line per resource with name, meter and figure, then below a line the CPU and memory of all terminals and of the three workspaces that use the most. GPU is omitted when the driver supplies no reading. CPU and GPU warn at 85% and turn red at 95%. Memory uses 80% and 90%. A color comes with the first reading that reaches it and stays 1 second after the value fell below. Disk warnings use 30 GB and 10 GB.
- **Workspace and task rows:** one line with the given name and provider icons. Provider icons are muted green while they work, grey while they wait for the user and faded while they do nothing. A large context (from 120k, red from 200k) stands before them. A thin ring rotates around each provider that is working. An accent dot marks a wait and the row tooltip gives its reason. A held approval has an icon button. Personal workspaces and repository tasks use the same row. Pinned siblings appear first and are named in the tooltip. Stale rows dim after a day when they have nothing waiting and are neither active nor working.
- **Row details:** hover or keyboard focus reveals the full name, repositories, starter, context size, cold cache, estimated usage, provider and account, and the reason and time for a wait or full limit. It also names the pull request that must merge first when two conflict. What an agent or the desktop app opened stands in the folder of its repository, without one in its starter's; `Workspaces` above holds the rest. No row is indented.
- **Pull request:** the state icon and number form a link right before the name, and the name follows at once; a row without one has a faint icon. Neither has a fixed column, so names start where their number ends. The heading of a GitHub repository starts with the GitHub mark. Hover details give checks, conflict order or why the agent stays after close. Only sessions and tasks have rows.
- **Terminals out of reach:** the area of the terminals shows the logo, one line in `font-semibold`, one or two short lines in `ink-muted` and the way out as buttons, centered. While the window connects it stays empty for 1.5 seconds. The sidebar stays usable, and the line of the own computer does not change when nobody answers.
- **Update:** the hint in the sidebar has the version in `font-semibold`, or the progress in its place, with an `×` that hides it until the next version (Settings keeps offering `Install`), then one row for the app and one for the terminals with icon, name and, on the right, what happens: `keeps running` in `ok`, `will end` in `warn`. `Install` fills the width; it is `primary` only if the terminals stay. The dialog repeats both parts, each with a 1 px line below it, also above the buttons, with at most five notes for the app and three for the terminals, then `and 4 more`. Terminals without anything new say `No Changes`. The initial focus is on the button that ends nothing.
- **Dialog buttons:** all in one row, equally wide, together as wide as the text above them; the `primary` one is on the right. Only dialogs with such rows have a line above them. A label has at most three words so that it stays on one line. The text above says in one or two short sentences what happens, with numbers instead of names, and never repeats the title.
- **Closing with subagents:** the question (`w-130`) has one row for the workspace and one for its subagents, with icon, name or number and, on the right, `still working` in `warn` or `not working` muted, each with a 1 px line below it. One sentence below them says that the subagents can stay open. `Close workspace` closes only the workspace, is the `primary` button and has the initial focus; `Close all` stands left of it. The question comes whenever subagents stand under the workspace, also when nothing works. A workspace without subagents keeps the question in one sentence.
- **Held calls:** a workspace with a held call has a shield icon on its row, which opens a dialog (`w-150`) with one entry per call, separated by lines: `Permission prompt: Bash` or `Blocked by auto mode: Bash` with the workspace, the folder in mono, the reason, what the agent says, the whole call in a `field` block, then `Deny` and `Approve once`. No answer for all at once; the dialog closes with the last one. Focus starts on the dialog, not on a button.
- **Welcome:** one dialog after the first consent: the sentence for Claude in a field, a dot and one line for the Claude desktop app, and one line each for what must be running and for the phone.
- **Computers:** when the rows in a group span more than one computer, each row shows the operating system mark of its computer. The tooltip names the computer. The plus of the sidebar asks which computer gets a new workspace and shows offline ones as unavailable. Settings → Devices opens the screens of a supported online computer.
- **Sidebar:** personal workspaces come first, then repositories in alphabetical order and any tasks without a repository. Each repository brings its rows together across computers. Groups fold and show their hidden attention count. Dragging shows a 2 px accent line at a legal drop among siblings on the same computer with the same pin state. Keyboard shortcuts follow the row order, including folded rows.
- **Settings:** a dialog (`h-160 w-212`) with the tabs General, Accounts & agents, Models, Devices, Keyboard shortcuts, Under Accounts & agents, Agents ends with `Installed`: one line per agent CLI found on this computer with mark, name and version.
  Workflow and Advanced on the left. One `SettingRow` of 40 px per setting, rows separated by lines, no cards; a tab with two subjects gives
  each a `SectionLabel`. Values stand muted beside the name, explanations only at the `InfoMark`, warnings always in `warn` under
  the name. Models has one line per task that opens to its reasons, sources and other choices; what does not run on the accounts
  here is dimmed and says why, and what the user changed carries the tag "Yours" in `accent`. A tab that holds a warning carries a `WarningDot`; which do is decided in `domain/settings.ts`.
- **Workflow:** drawn from the one list in `domain/workflow.ts`. The colors `flow-you`, `flow-agents`, `flow-shellrunner` and
  `flow-github` say who does a step, and the name always stands beside it. Dashed lines lead back to an earlier step.
- **Window:** 12 px radius, 1 px border; maximized without either.

## Chat view

The second view has its own sheet, `styles/chat.css`, taken from the approved prototype
(`docs/drafts/chat-view/index.html`), and overrides the semantic tokens under `:root[data-view="chat"]`.
Settings and other dialogs stay the same components in both views.

- **Frame:** title bar 32 px with the mark alone, dock 62 px, project column, then the canvas. `Since last visit`, the coffee switch and `Settings` stand at the bottom of the dock; limits and load at the bottom of the column. Below 1220 px the column gets narrower; nothing is hidden.
- **Companions:** six shapes in one style (`Figure.tsx`) and six colors. A figure stands once per view: in the dock and as the portrait of the chat, not at messages, pull requests or issues. It floats and blinks a little, stands still with reduced motion and has no ring. Tasks have none.
- **Chat:** the user's messages stand right in a bubble, the agent's without one under its name in its color. Calls fold into one line that says what they did; the lines of an edit show as a small diff. Questions, permissions and notices stand below the last message, next to the composer.
- **Provider marks** stand in the chat's head, the model switch, the quick start, the main companion's sheet and the limits, not in the chats of the column. Effort stands beside the model in the same quiet style.
- **Work:** one state and one color each: `warn` needs an answer or a fix, `accent` is ready for a look, `run` runs or is checked, `merged` is merged. The inspector comes from the right (`Drawer.tsx`) with pictures first and the action last. `Looks good` is the only filled button.
- **Main companion:** its figure never moves from the right corner; the capsule grows to the left while one talks to it. Its sheet is 488 px wide. Another chat one talks to floats as its own capsule above.
- **Keys:** `C` chat, `T` tasks, `P` pull requests, `I` issues, `V` talk to the main companion, `Ctrl+K` open or start; Escape closes what is on top. The full list stands in the settings.
- No middots as separators and no em dashes in texts.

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
