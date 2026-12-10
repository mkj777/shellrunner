# Design system

shellrunner looks like a dark macOS window (with Windows window controls on Windows, the system's own on macOS): calm grays, one accent
color, thin 1 px lines instead of boxes. Everything visible builds on three files:

| File | Contents |
| --- | --- |
| `src/styles/tokens.css` | Tokens: colors, spacing, radii, type, sizes, depth, motion, layers |
| `src/styles/components.css` | Reusable components |
| `src/styles.css` | App layout, using only tokens and components |

New values are added as tokens first. The layout contains no hard-coded colors.

## Principles

- **Flat:** panes are separated by 1 px lines, not by gaps or cards. Cards are only used for
  the limits in the sidebar.
- **One accent color:** blue for selection, focus and toggles that are on. Green, yellow and
  red for limits, red also for the number of waiting terminals, orange only for "Claude is
  working".
- **Window:** 12 px radius, 1 px border. Maximized without rounding or border.
- **Icons:** only [Lucide](https://lucide.dev) via `src/icons.ts`. Stroke width is given in
  real pixels so small icons stay sharp. No hand-drawn icons.
- **No native controls:** no `<select>`, no `title` tooltips, no native menus. The app's own
  components replace them.

## Tokens

### Colors

| Token | Value | Use |
| --- | --- | --- |
| `--color-bg-canvas` | `#1e1e1e` | Terminal, main area |
| `--color-bg-sidebar` | `#232325` | Sidebar, active tab, browser bar |
| `--color-bg-raised` | `#2b2b2e` | Cards |
| `--color-bg-overlay` | `#2c2c2f` | Menus, dialogs, tooltips |
| `--color-bg-input` | `#1b1b1d` | Inputs, select fields |
| `--color-bg-hover` | `#2e2e31` | Hover in lists and on buttons |
| `--color-bg-selected` | `#353538` | Active workspace, menu item under the pointer |
| `--color-border-subtle` | `#333336` | Lines between bars |
| `--color-border-overlay` | `#424246` | Borders and separators in menus, dialogs and fields |
| `--color-divider` | `rgba(255,255,255,.1)` | Line between split panes |
| `--color-text` | `#e6e6e8` | Text |
| `--color-text-secondary` | `#b9b9be` | Icons at rest |
| `--color-text-muted` | `#8e8e93` | Paths, times, inactive tabs |
| `--color-text-faint` | `#5a5a5f` | Disabled, shortcuts in menus |
| `--color-accent` | `#3d8bfd` | Selection, focus, unread |
| `--color-accent-ring` | `rgba(61,139,253,.25)` | Focus ring around select fields and input groups |
| `--color-success` / `-warning` / `-danger` | `#3fb950` / `#f0b232` / `#f0605a` | Limits below 50 %, 50–84 %, from 85 %; danger also for close in menus |
| `--color-claude` | `#d97757` | Claude is working (✳, pulsing dot) |

### Spacing, radii, type, sizes

- **Spacing:** 2 px grid, `--space-1` (2 px) to `--space-8` (20 px).
- **Radii:** `--radius-xs` 4 px (counters, key hints), `-sm` 6 px (buttons, inputs, menu
  items, tooltips), `-md` 8 px (list items, menus), `-lg` 10 px (cards), `-window` 12 px.
- **Type:** `--font-ui` Segoe UI Variable, `--font-mono` Cascadia Mono.
  Sizes from `--text-2xs` (10.5 px) to `--text-xl` (15 px), base size `--text-md` 13 px.
- **Sizes:** title bar 36 px, pane tab bar 30 px, icon button 28 px or 24 px small, menu item 28 px,
  fields 28 px.
- **Depth:** only `--shadow-overlay`, for menus, dialogs and tooltips.
- **Motion:** `--duration-fast` 120 ms (menu, tooltip, backdrop), `--duration-base` 200 ms.
- **Layers:** overlay 90, menu 100, tooltip 110.

## Components

| Class | Purpose |
| --- | --- |
| `.ib`, `.ib.sm`, `.ib.narrow` | Icon button without background, hover lightens |
| `.btn`, `.btn.primary`, `.btn.sm` | Text button in dialogs; primary = accent color, at most one per dialog |
| `.dialog-actions` | Button row at the bottom right of a dialog |
| `.xb` | Small close button in lists and tabs |
| `.input` | Input, accent border on focus |
| `.kbd` | Keyboard shortcut |
| `.badge.danger` | Red number on a workspace: this many terminals are done or need an answer |
| `.dot` + `green`/`amber`/`red`/`grey`/`unread`/`busy` | Status dot |
| `.card`, `.card.empty` | Card, only for limits; `empty` with "Add account" when there is no account |
| `.limits`, `.limits-note` | Frame around the account cards; the note on top says whether the weekly limit lasts, amber or red when it runs out before a reset |
| `.menu`, `.menu-item`, `.menu-sep` | Context menu, see below; in select fields the current value is `.selected` (accent color) instead of a check mark |
| `.overlay`, `.dialog`, `.dialog-head` | Dimmed backdrop with dialog and a header with close button |
| `.section-title` | Section heading in a dialog, uppercase, muted |
| `.field` | Row with a label on the left and a control on the right |
| `.select-trigger` | Select: button with value and chevron; the list is the context menu, as wide as the trigger, with a check mark on the current value |
| `.toggle` | Switch (checkbox), on = accent color |
| `.pane-msgs`, `.pane-msg` | Messages from other agents at the top right of a terminal, in the style of menus, until Claude reads them; up to three, each with a close button |
| `.segmented` | Two or three `.btn` as one choice, the chosen one `.primary` (e.g. Claude Code or Codex when adding an account) |
| `.account-row`, `.account-head` | Account in the settings: name input, then one column per toggle (sidebar, takes over) under a muted header |
| `.input-group` | Input with an attached button in one border, e.g. path and "choose folder" |
| `.tooltip` | Tooltip in the style of menus. Elements simply get a `title`; `src/tooltip.ts` shows it after 450 ms below the element (above it when an embedded browser lies below) |
| `.detached` | Detached terminals at the bottom of the sidebar, styled like workspaces |
| `.requirement`, `.changes`, `.qr` | First-start setup: a missing program with its install command, the list of changes; the pairing QR code |
| `.peer-head`, `.peer-new`, `.peer-status` | Another computer above its workspaces in the sidebar: status dot, name, then "new workspace there" or "offline" |
| `.ws-stage.foreign`, `.pane.term.foreign`, `.pane.note` | Another computer's workspace: terminals keep their size and scroll, browser tabs are only named |
| `.field.device`, `.field.computer` | A device that may use this computer, and a paired computer, each with dot and "online" or "last seen" |
| `.sync-note` | One entry that conflicted or was not copied, below the sync switch |
| `.update-bar` | Update notice at the bottom of the sidebar, with `.btn.primary.sm` |

### Context menu

`openMenu(items, { x, y, width? })` from `src/menu.ts`. An item has text, optionally a
Lucide icon (15 px), a hint on the right (shortcut), `enabled` and `danger`. `"-"` is a
separator. The menu stays inside the window, works with arrow keys, Enter and Esc, and
closes on a click outside or when the window loses focus.

Order of items: edit (rename, copy …) → arrange (split, browser) → close. Destructive items
go last and are `danger`.

Embedded browsers are native windows above the HTML. While a menu is open, the browsers it
covers are hidden.
