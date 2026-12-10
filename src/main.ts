import "@xterm/xterm/css/xterm.css";
import "./styles.css";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { BrowserView, suppressBrowsers, syncBrowsers } from "./browser";
import { icons } from "./icons";
import { saveSettings, settings } from "./settings";
import { mountUpdateSetting, startUpdateChecks } from "./update";
import { initTooltips } from "./tooltip";
import { isTakingOver, paneState, startAgents } from "./agents";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { type MenuEntry, closeMenu, menuOpen, openMenu } from "./menu";
import { type ShellSpec, TermView } from "./terminal";
import { type Account, type UsageState, fetchUsage, renderLimits, renderNoAccount, renderUsageCard, statuslineUsage, weeklyForecast } from "./usage";

type ResizeDirection = Parameters<ReturnType<typeof getCurrentWindow>["startResizeDragging"]>[0];

// ---------- Model ----------

type Pane = TermView | BrowserView;

type PaneNode =
  | { kind: "leaf"; group: Group }
  | { kind: "split"; dir: "row" | "col"; ratio: number; a: PaneNode; b: PaneNode };

interface Group {
  views: Pane[];
  active: Pane;
  el: HTMLDivElement;
  tabs: HTMLDivElement;
  body: HTMLDivElement;
  html: string;
}

interface Workspace {
  id: number;
  customName: string | null;
  name: string | null;
  pinned: boolean;
  accountId: string;
  root: PaneNode;
  focused: Group;
  el: HTMLDivElement;
}

type SavedView = { customName?: string | null } & (
  | { kind: "term"; cwd: string; session?: string; shell?: ShellSpec["kind"] }
  | { kind: "browser"; cwd: string; url: string }
);

type SavedNode =
  | SavedView
  | { kind: "group"; views: SavedView[]; active: number }
  | { kind: "split"; dir: "row" | "col"; ratio: number; a: SavedNode; b: SavedNode };

interface SavedTab {
  customName: string | null;
  root: SavedNode;
  active: number;
}

interface SavedWorkspace {
  customName: string | null;
  name?: string | null;
  pinned?: boolean;
  accountId: string;
  cwd: string;
  root?: SavedNode;
  focused?: number;
  tabs?: SavedTab[];
  activeTab?: number;
}

const STORE = "shellrunner.state.v1";
const USAGE_STORE = "shellrunner.usage.v1";
/** Visible accounts of the last start, so their cards show before the account list is loaded */
const ACCOUNTS_STORE = "shellrunner.accounts.v1";
const win = getCurrentWindow();

/** Visible accounts (sidebar, menus) */
let accounts: Account[] = [];
/** All accounts, including hidden ones, which workspaces may still use */
let allAccounts: Account[] = [];
/** Accounts being added: folder exists, login still running */
const pendingAccounts: Account[] = [];
const usage = new Map<string, UsageState>();
/** Home folder: Linux home in WSL (e.g. /home/max), otherwise the Windows user folder */
let home = "~";

interface WslInfo {
  ok: boolean;
  distro: string | null;
  home: string | null;
  uncHome: string | null;
  problem: string | null;
  fix: string | null;
}
let wsl: WslInfo = { ok: false, distro: null, home: null, uncHome: null, problem: null, fix: null };
/** Shell for new terminals: the one chosen in the settings if available, otherwise PowerShell 7, Git Bash, PowerShell 5 */
let shellKind: ShellSpec["kind"] = "powershell";
/** What this machine has */
let shellsAvailable: Record<ShellSpec["kind"], boolean> = { wsl: false, gitbash: false, pwsh: false, powershell: true, cmd: true };
let windowsHome = "~";
const workspaces: Workspace[] = [];
let active: Workspace | null = null;
let nextId = 1;
let sidebarHidden = false;
let sidebarWidth = 270;
let renamingWs: number | null = null;
let renamingView: Pane | null = null;
let notifyAllowed = false;
/** WSL terminals run in tmux sessions and survive restarts and updates */
let persistent = false;

const newSessionName = () => `p-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;

// ---------- Skeleton ----------

const app = document.getElementById("app")!;
app.innerHTML = `
  <div class="resize n" data-dir="North"></div><div class="resize s" data-dir="South"></div>
  <div class="resize e" data-dir="East"></div><div class="resize w" data-dir="West"></div>
  <div class="resize nw" data-dir="NorthWest"></div><div class="resize ne" data-dir="NorthEast"></div>
  <div class="resize sw" data-dir="SouthWest"></div><div class="resize se" data-dir="SouthEast"></div>
  <aside class="sidebar">
    <div class="side-top" data-tauri-drag-region>
      <button class="ib" data-act="toggle-sidebar" title="Sidebar (Ctrl+Shift+B)">${icons.sidebar}</button>
      <span class="plus-group">
        <button class="ib" data-act="new-ws" title="New workspace (Ctrl+Shift+N)">${icons.plus}</button>
        <button class="ib narrow" data-act="new-menu" title="More options">${icons.chevron}</button>
      </span>
      <div class="grow" data-tauri-drag-region></div>
      <button class="ib" data-act="settings" title="Settings (Ctrl+,)">${icons.settings}</button>
    </div>
    <div class="usage"></div>
    <div class="ws-list"></div>
    <div class="update-bar" hidden></div>
    <div class="side-resize"></div>
  </aside>
  <main class="main">
    <header class="header" data-tauri-drag-region>
      <button class="ib show-sidebar" data-act="toggle-sidebar" title="Sidebar">${icons.sidebar}</button>
      <div class="title-wrap" data-tauri-drag-region>
        <span class="folder">${icons.folder}</span>
        <span class="ws-title" data-tauri-drag-region></span>
      </div>
      <div class="grow" data-tauri-drag-region></div>
      <div class="winctl">
        <button data-act="min" title="Minimize">${icons.winMin}</button>
        <button data-act="max" class="max" title="Maximize">${icons.winMax}</button>
        <button data-act="close" class="close" title="Close">${icons.winClose}</button>
      </div>
    </header>
    <div class="stage"></div>
  </main>
  <div class="overlay hidden"></div>
`;

const $ = <T extends HTMLElement = HTMLElement>(sel: string) => app.querySelector<T>(sel)!;
const sidebar = $(".sidebar");
const usageEl = $(".usage");
const wsList = $(".ws-list");
const stage = $(".stage");
const overlay = $(".overlay");

// Before anything asynchronous: sidebar width and the last known accounts and limits, so
// nothing shifts while shellrunner starts (and no terminal starts at a width it is about to lose)
(() => {
  try {
    const saved = JSON.parse(localStorage.getItem(STORE) ?? "{}") as { sidebarHidden?: boolean; sidebarWidth?: number };
    sidebarHidden = !!saved.sidebarHidden;
    sidebarWidth = saved.sidebarWidth ?? sidebarWidth;
    accounts = allAccounts = JSON.parse(localStorage.getItem(ACCOUNTS_STORE) ?? "[]") as Account[];
    for (const [id, st] of Object.entries(JSON.parse(localStorage.getItem(USAGE_STORE) ?? "{}") as Record<string, UsageState>)) usage.set(id, st);
  } catch {}
  app.classList.toggle("sidebar-hidden", sidebarHidden);
  sidebar.style.width = `${sidebarWidth}px`;
  renderUsage();
})();

// ---------- Helpers ----------

const esc = (s: string) =>
  s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

/** Path with / as separator and ~ for the home folder */
function tildePath(p: string): string {
  const s = p.replace(/\\/g, "/").replace(/\/+$/, "") || "/";
  const h = home.replace(/\\/g, "/").replace(/\/+$/, "");
  const windows = /^[A-Za-z]:/.test(h);
  const same = (a: string, b: string) => (windows ? a.toLowerCase() === b.toLowerCase() : a === b);
  if (same(s, h)) return "~";
  if (h !== "~" && same(s.slice(0, h.length + 1), h + "/")) return "~" + s.slice(h.length);
  return s;
}

function leaf(p: string): string {
  const s = tildePath(p);
  if (s === "~") return "~";
  const parts = s.split("/").filter(Boolean);
  return parts[parts.length - 1] ?? s;
}

/** Path for Windows Explorer: Linux paths from WSL become \\wsl.localhost\Distro\… */
function toWindowsPath(p: string): string {
  if (p === "~") p = home;
  if (!p.startsWith("/") || !wsl.distro) return p;
  const m = p.match(/^\/mnt\/([a-z])(\/.*)?$/);
  if (m) return `${m[1].toUpperCase()}:${(m[2] ?? "\\").replace(/\//g, "\\")}`;
  return wslRoot() + p.replace(/\//g, "\\");
}

/** UNC root of the distro as reported by wslpath (\\wsl.localhost\… or \\wsl$\… on older systems) */
function wslRoot(): string {
  const tail = (wsl.home ?? "").replace(/\//g, "\\");
  if (wsl.uncHome && tail && wsl.uncHome.toLowerCase().endsWith(tail.toLowerCase())) {
    return wsl.uncHome.slice(0, -tail.length);
  }
  return `\\\\wsl.localhost\\${wsl.distro}`;
}

const SHELL_NAMES: Record<ShellSpec["kind"], string> = {
  wsl: "WSL2 (bash)",
  gitbash: "Git Bash",
  pwsh: "PowerShell 7",
  powershell: "PowerShell 5",
  cmd: "Command Prompt",
};

/** Shells that work but are not recommended: orange warning sign, the reason on hover */
const SHELL_WARNING: Partial<Record<ShellSpec["kind"], string>> = {
  powershell: "Not recommended: old Windows PowerShell; Claude Code works better in PowerShell 7 or Git Bash",
  cmd: "Not recommended: Claude Code works better in PowerShell 7 or Git Bash",
};

/** Green check or orange warning sign in front of a shell name */
function shellMark(kind: ShellSpec["kind"]): string {
  return SHELL_WARNING[kind] ? `<span class="warn-mark">${icons.warn}</span>` : `<span class="ok-mark">${icons.check}</span>`;
}

/** Shell name with its mark, for the select field */
function shellChoice(kind: ShellSpec["kind"]): string {
  const warning = SHELL_WARNING[kind];
  return `<span class="shell-choice"${warning ? ` title="${esc(warning)}"` : ""}>${shellMark(kind)}${esc(SHELL_NAMES[kind])}</span>`;
}

/**
 * Order shellrunner picks a shell in when nothing (available) is chosen: on Windows, PowerShell 7 (with
 * Git Bash installed for Claude Code) works best. WSL2 only when chosen, for sandboxed work.
 */
function autoShell(): ShellSpec["kind"] {
  return shellsAvailable.pwsh ? "pwsh" : shellsAvailable.gitbash ? "gitbash" : "powershell";
}

/** A Windows shell, for things that only run on Windows (Codex) */
function windowsShell(): ShellSpec["kind"] {
  return shellKind !== "wsl" ? shellKind : autoShell();
}

/** Claude accounts only (workspaces run Claude; Codex accounts only show limits and take tasks) */
function claudeAccounts(): Account[] {
  return accounts.filter((a) => a.kind !== "codex");
}

function pickShell() {
  const want = settings.shell;
  shellKind = want !== "auto" && shellsAvailable[want] ? want : autoShell();
  home = (shellKind === "wsl" ? wsl.home : windowsHome) ?? "~";
}


/** Shown when WSL2 is chosen in the settings but missing or not starting */
function showWslHint() {
  overlay.innerHTML = `<div class="dialog" role="alertdialog" aria-label="WSL2 missing">
    <div class="dialog-head"><h2>WSL2 is not ready</h2><button class="ib sm" data-close-dialog title="Close">${icons.close}</button></div>
    <p>${esc(wsl.problem ?? "WSL2 is not ready.")}</p>
    <p>WSL2 is useful for sandboxed work in Linux. Until it works, shellrunner uses <strong>${SHELL_NAMES[shellKind]}</strong>.</p>
    ${
      wsl.fix
        ? `<div class="section-title">How to fix</div>
    <p>Open PowerShell as administrator and run:</p>
    <div class="field"><kbd class="kbd">${esc(wsl.fix)}</kbd><button class="ib sm" data-copy-fix title="Copy command">${icons.copy}</button></div>
    <p class="muted">Then restart Windows if asked, and reopen shellrunner.</p>`
        : ""
    }
    <div class="dialog-actions"><button class="btn primary" data-close-dialog>OK</button></div>
  </div>`;
  setOverlay(true);
}

overlay.addEventListener("click", (e) => {
  const t = e.target as HTMLElement;
  if (t.closest("[data-copy-fix]") && wsl.fix) writeText(wsl.fix);
});
function groups(node: PaneNode): Group[] {
  return node.kind === "leaf" ? [node.group] : [...groups(node.a), ...groups(node.b)];
}

/** The terminal with this agent-bus id, and its workspace */
function termByPane(pane: string): { ws: Workspace; view: TermView } | undefined {
  for (const ws of workspaces)
    for (const v of allViews(ws)) if (v.kind === "term" && v.pane === pane) return { ws, view: v };
  return undefined;
}

function allViews(ws: Workspace): Pane[] {
  return groups(ws.root).flatMap((g) => g.views);
}

function groupOf(ws: Workspace, view: Pane): Group | undefined {
  return groups(ws.root).find((g) => g.views.includes(view));
}

// Files dragged from Explorer onto a terminal: Tauri reports the drop with paths
getCurrentWebview().onDragDropEvent((e) => {
  if (e.payload.type !== "drop" || !active || !e.payload.paths.length) return;
  const x = e.payload.position.x / devicePixelRatio;
  const y = e.payload.position.y / devicePixelRatio;
  const el = document.elementFromPoint(x, y)?.closest(".term");
  const view = allViews(active).find((v): v is TermView => v instanceof TermView && v.el === el);
  view?.dropPaths(e.payload.paths);
});

function accountOf(ws: Workspace): Account | undefined {
  return [...allAccounts, ...pendingAccounts].find((a) => a.id === ws.accountId) ?? claudeAccounts()[0];
}

function wsCwd(ws: Workspace): string {
  return ws.focused.active.cwd;
}

function wsName(ws: Workspace): string {
  return ws.customName || ws.name || autoName(ws);
}

function autoName(ws: Workspace): string {
  const first = groups(ws.root)[0].views;
  const claude = first.find((v) => v.isClaude && v.title);
  return first[0].customName || claude?.title || viewName(first[0]);
}

function viewName(v: Pane): string {
  return v.customName || v.title || leaf(v.cwd);
}

const findWs = (id: unknown) => workspaces.find((w) => w.id === Number(id));

// ---------- Context menus ----------

/** Last pointer position, so menus open where the user clicked */
let pointer = { x: 0, y: 0 };
window.addEventListener("pointerdown", (e) => (pointer = { x: e.clientX, y: e.clientY }), true);
window.addEventListener("contextmenu", (e) => (pointer = { x: e.clientX, y: e.clientY }), true);

function popup(items: MenuEntry[], at?: { x: number; y: number }) {
  openMenu(items, at ?? pointer);
}

// ---------- Workspaces, panes, tabs ----------

function wsChanged(_ws: Workspace) {
  scheduleRender();
  scheduleSave();
}

function focusPane(ws: Workspace, view: Pane) {
  if (view.kind === "term") view.clearAttention();
  const group = groupOf(ws, view);
  if (group && (ws.focused !== group || group.active !== view)) {
    ws.focused = group;
    group.active = view;
    markActive(ws);
    scheduleRender();
  }
}

function newTerm(ws: Workspace, cwd: string, session?: string, kind: ShellSpec["kind"] = shellKind): TermView {
  const acc = accountOf(ws);
  // A pane with a tmux session is a WSL terminal, whatever the setting says now
  if (session && shellsAvailable.wsl) kind = "wsl";
  if (!shellsAvailable[kind]) kind = shellKind;
  const isWsl = kind === "wsl" && !!wsl.distro;
  // A WSL pane's agent id is its tmux session name, so agents running in tmux keep it across restarts
  const tmuxSession = isWsl && persistent ? (session ?? newSessionName()) : undefined;
  const view: TermView = new TermView({
    cwd,
    session: tmuxSession,
    pane: tmuxSession ?? session ?? newSessionName(),
    // WSL: linuxConfigDir (null = ~/.claude in Linux); Windows shells: the Windows default account
    // without CLAUDE_CONFIG_DIR (a Linux-home default account still needs its folder)
    configDir: !acc ? null : isWsl ? acc.linuxConfigDir : acc.isDefault && acc.home !== "wsl" ? null : acc.configDir,
    shell: isWsl ? { kind: "wsl", distro: wsl.distro! } : { kind: kind === "wsl" ? "powershell" : kind },
    fontSize: settings.fontSize,
    isAppShortcut,
    onChange: () => wsChanged(ws),
    onNotify: (kind, title, body) => notify(ws, view, kind, title, body),
    onExit: () => closeView(ws, view),
    onFocus: () => focusPane(ws, view),
    onLink: (uri) => openLink(ws, view, uri),
    onContextMenu: (v) => termMenu(ws, v),
  });
  return view;
}

function newBrowser(ws: Workspace, url: string, cwd: string): BrowserView {
  const view: BrowserView = new BrowserView({
    url,
    cwd,
    onChange: () => scheduleRender(),
    onFocus: () => focusPane(ws, view),
    onClose: () => closeView(ws, view),
  });
  return view;
}

function newGroup(ws: Workspace, list: Pane[], at = 0): Group {
  const el = document.createElement("div");
  el.className = "group";
  el.innerHTML = `
    <div class="tabbar">
      <div class="tabs"></div>
      <div class="grow"></div>
      <button class="ib sm" data-pane="term" title="New terminal (Ctrl+Shift+T)">${icons.terminal}</button>
      <button class="ib sm" data-pane="browser" title="Open browser (Ctrl+Shift+G)">${icons.globe}</button>
      <button class="ib sm" data-pane="row" title="Split right (Ctrl+Shift+D)">${icons.splitRight}</button>
      <button class="ib sm" data-pane="col" title="Split down (Ctrl+Shift+E)">${icons.splitDown}</button>
    </div>
    <div class="group-body"></div>`;
  const group: Group = {
    views: list,
    active: list[at] ?? list[0],
    el,
    tabs: el.querySelector(".tabs")!,
    body: el.querySelector(".group-body")!,
    html: "",
  };
  group.body.append(...list.map((v) => v.el));

  const viewFromEvent = (e: Event): Pane | undefined => {
    const i = (e.target as HTMLElement).closest<HTMLElement>("[data-view]")?.dataset.view;
    return i === undefined ? undefined : group.views[Number(i)];
  };
  el.addEventListener("pointerdown", () => {
    if (ws.focused === group) return;
    ws.focused = group;
    markActive(ws);
    scheduleRender();
  });
  el.addEventListener("click", (e) => {
    const t = e.target as HTMLElement;
    if (t.matches("input")) return;
    const act = t.closest<HTMLElement>("[data-pane]")?.dataset.pane;
    if (act === "term") addTab(ws, group);
    else if (act === "browser") openBrowser(ws, "about:blank", group);
    else if (act === "row" || act === "col") split(act, ws, group.active);
    const view = viewFromEvent(e);
    if (!view) return;
    if (t.closest("[data-close-view]")) closeView(ws, view);
    else showView(ws, view);
  });
  group.tabs.addEventListener("dblclick", (e) => {
    const view = viewFromEvent(e);
    if (view) startRenameView(ws, view);
  });
  group.tabs.addEventListener("auxclick", (e) => {
    const view = viewFromEvent(e);
    if (e.button === 1 && view) closeView(ws, view);
  });
  el.querySelector(".tabbar")!.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    const view = viewFromEvent(e);
    if (view) tabMenu(ws, view);
  });
  wireRename(group.tabs);
  return group;
}

function buildView(ws: Workspace, s: SavedView): Pane {
  const view = s.kind === "browser" ? newBrowser(ws, s.url, s.cwd) : newTerm(ws, s.cwd, s.session, s.shell);
  view.customName = s.customName ?? null;
  return view;
}

function buildNode(ws: Workspace, n: SavedNode): PaneNode {
  if (n.kind === "split") return { kind: "split", dir: n.dir, ratio: n.ratio, a: buildNode(ws, n.a), b: buildNode(ws, n.b) };
  if (n.kind === "group")
    return {
      kind: "leaf",
      group: newGroup(
        ws,
        n.views.map((s) => buildView(ws, s)),
        n.active,
      ),
    };
  return { kind: "leaf", group: newGroup(ws, [buildView(ws, n)]) };
}

function saveView(v: Pane): SavedView {
  return v.kind === "browser"
    ? { kind: "browser", cwd: v.cwd, url: v.url, customName: v.customName }
    : { kind: "term", cwd: v.cwd, session: v.session, shell: v.shellKind, customName: v.customName };
}

function saveNode(n: PaneNode): SavedNode {
  if (n.kind === "split") return { kind: "split", dir: n.dir, ratio: n.ratio, a: saveNode(n.a), b: saveNode(n.b) };
  return { kind: "group", views: n.group.views.map(saveView), active: Math.max(0, n.group.views.indexOf(n.group.active)) };
}

function leaves(n: SavedNode): SavedView[] {
  if (n.kind === "split") return [...leaves(n.a), ...leaves(n.b)];
  return n.kind === "group" ? n.views : [n];
}

function savedLayout(w: Pick<SavedWorkspace, "root" | "focused" | "tabs" | "activeTab">): { root: SavedNode; focused: number; extra: SavedView[] } | null {
  if (w.root) return { root: w.root, focused: w.focused ?? 0, extra: [] };
  if (!w.tabs?.length) return null;
  const at = Math.min(w.activeTab ?? 0, w.tabs.length - 1);
  for (const t of w.tabs) {
    const named = leaves(t.root)[t.active] ?? leaves(t.root)[0];
    named.customName ??= t.customName;
  }
  return { root: w.tabs[at].root, focused: w.tabs[at].active, extra: w.tabs.filter((_, i) => i !== at).flatMap((t) => leaves(t.root)) };
}

function createWorkspace(opts: {
  cwd?: string;
  accountId?: string;
  customName?: string | null;
  name?: string | null;
  pinned?: boolean;
  activate?: boolean;
  root?: SavedNode;
  focused?: number;
  tabs?: SavedTab[];
  activeTab?: number;
}) {
  const el = document.createElement("div");
  el.className = "ws-stage";
  stage.appendChild(el);
  const ws: Workspace = {
    id: nextId++,
    customName: opts.customName ?? null,
    name: opts.name ?? null,
    pinned: !!opts.pinned,
    accountId: opts.accountId ?? active?.accountId ?? claudeAccounts()[0]?.id ?? "",
    root: null!,
    focused: null!,
    el,
  };
  const saved = savedLayout(opts);
  ws.root = saved ? buildNode(ws, saved.root) : { kind: "leaf", group: newGroup(ws, [newTerm(ws, opts.cwd ?? home)]) };
  const first = groups(ws.root)[0];
  for (const s of saved?.extra ?? []) {
    const view = buildView(ws, s);
    first.views.push(view);
    first.body.append(view.el);
  }
  ws.focused = groups(ws.root)[saved?.focused ?? 0] ?? first;
  layout(ws);
  workspaces.push(ws);
  sortPinned();
  if (opts.activate !== false) activate(ws);
  scheduleSave();
  return ws;
}

function sortPinned() {
  const sorted = [...workspaces.filter((w) => w.pinned), ...workspaces.filter((w) => !w.pinned)];
  workspaces.splice(0, workspaces.length, ...sorted);
}

function togglePin(ws: Workspace) {
  ws.pinned = !ws.pinned;
  sortPinned();
  scheduleRender();
  scheduleSave();
}

function activate(ws: Workspace) {
  active = ws;
  for (const w of workspaces) w.el.classList.toggle("visible", w === ws);
  showWorkspace(ws);
  scheduleSave();
}

function showWorkspace(ws: Workspace) {
  if (ws === active) {
    for (const g of groups(ws.root)) g.active.mount();
    requestAnimationFrame(() => ws.focused.active.focus());
  }
  scheduleRender();
}

function showView(ws: Workspace, view: Pane) {
  const group = groupOf(ws, view);
  if (!group) return;
  group.active = view;
  ws.focused = group;
  markActive(ws);
  showWorkspace(ws);
}

function layout(ws: Workspace) {
  const build = (node: PaneNode): HTMLElement => {
    if (node.kind === "leaf") return node.group.el;
    const box = document.createElement("div");
    box.className = `split ${node.dir}`;
    const a = build(node.a);
    const b = build(node.b);
    a.style.flex = `${node.ratio} 1 0`;
    b.style.flex = `${1 - node.ratio} 1 0`;
    const div = document.createElement("div");
    div.className = "divider";
    div.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      div.setPointerCapture(e.pointerId);
      const rect = box.getBoundingClientRect();
      const move = (ev: PointerEvent) => {
        const r = node.dir === "row" ? (ev.clientX - rect.left) / rect.width : (ev.clientY - rect.top) / rect.height;
        node.ratio = Math.min(0.85, Math.max(0.15, r));
        a.style.flex = `${node.ratio} 1 0`;
        b.style.flex = `${1 - node.ratio} 1 0`;
        syncBrowsers();
      };
      const up = () => {
        div.removeEventListener("pointermove", move);
        div.removeEventListener("pointerup", up);
      };
      div.addEventListener("pointermove", move);
      div.addEventListener("pointerup", up);
    });
    box.append(a, div, b);
    return box;
  };
  const rootEl = build(ws.root);
  rootEl.style.flex = "1 1 0";
  ws.el.replaceChildren(rootEl);
  markActive(ws);
}

function markActive(ws: Workspace) {
  const all = groups(ws.root);
  for (const g of all) {
    const focused = all.length > 1 && g === ws.focused;
    const unfocused = all.length > 1 && g !== ws.focused;
    g.el.classList.toggle("unfocused", unfocused);
    for (const v of g.views) {
      v.el.classList.toggle("visible", v === g.active);
      v.el.classList.toggle("dim", unfocused && v.kind === "term");
      v.el.classList.toggle("focused", focused);
    }
  }
}

function insertGroup(ws: Workspace, target: Group, group: Group, dir: "row" | "col") {
  const replace = (node: PaneNode): PaneNode => {
    if (node.kind === "leaf") return node.group === target ? { kind: "split", dir, ratio: 0.5, a: node, b: { kind: "leaf", group } } : node;
    return { ...node, a: replace(node.a), b: replace(node.b) };
  };
  ws.root = replace(ws.root);
  ws.focused = group;
  layout(ws);
  showWorkspace(ws);
}

function addView(ws: Workspace, group: Group, view: Pane) {
  ws.name ??= autoName(ws);
  group.views.push(view);
  group.body.append(view.el);
  showView(ws, view);
}

function addTab(ws: Workspace, group = ws.focused) {
  addView(ws, group, newTerm(ws, group.active.cwd));
}

function split(dir: "row" | "col", ws = active, target?: Pane) {
  if (!ws) return;
  const group = (target && groupOf(ws, target)) || ws.focused;
  insertGroup(ws, group, newGroup(ws, [newTerm(ws, group.active.cwd)]), dir);
}

function openBrowser(ws = active, url = "about:blank", group = ws?.focused) {
  if (!ws || !group) return;
  addView(ws, group, newBrowser(ws, url, group.active.cwd));
}

function openLink(ws: Workspace, from: Pane, uri: string) {
  const existing = allViews(ws).find((v): v is BrowserView => v.kind === "browser");
  if (existing) {
    existing.navigate(uri);
    showView(ws, existing);
    return;
  }
  const group = groupOf(ws, from) ?? ws.focused;
  insertGroup(ws, group, newGroup(ws, [newBrowser(ws, uri, from.cwd)]), "row");
}

function closeView(ws: Workspace, view: Pane) {
  const group = groupOf(ws, view);
  if (!group) return;
  if (allViews(ws)[0] === view) ws.name ??= autoName(ws);
  view.dispose();
  const i = group.views.indexOf(view);
  group.views.splice(i, 1);
  if (group.views.length) {
    if (group.active === view) group.active = group.views[Math.min(i, group.views.length - 1)];
  } else {
    if (ws.root.kind === "leaf") return removeWorkspace(ws);
    const remove = (node: PaneNode): PaneNode => {
      if (node.kind === "leaf") return node;
      if (node.a.kind === "leaf" && node.a.group === group) return node.b;
      if (node.b.kind === "leaf" && node.b.group === group) return node.a;
      return { ...node, a: remove(node.a), b: remove(node.b) };
    };
    ws.root = remove(ws.root);
    if (ws.focused === group) {
      const rest = groups(ws.root);
      ws.focused = rest.find((g) => g.active.kind === "term") ?? rest[0];
    }
  }
  layout(ws);
  showWorkspace(ws);
}

function closeWorkspace(ws: Workspace, ask = true) {
  const all = allViews(ws);
  if (ask && all.some((v) => v.isClaude) && !confirm(`Close "${wsName(ws)}"? Claude is still running there.`)) return;
  for (const v of all) v.dispose();
  removeWorkspace(ws);
}

function removeWorkspace(ws: Workspace) {
  const idx = workspaces.indexOf(ws);
  if (idx < 0) return;
  workspaces.splice(idx, 1);
  ws.el.remove();
  if (workspaces.length === 0) {
    active = null;
    createWorkspace({ cwd: startDir() });
  } else if (active === ws) {
    active = null;
    activate(workspaces[Math.min(idx, workspaces.length - 1)]);
  }
  scheduleRender();
  scheduleSave();
}

function closeActivePane() {
  if (!active) return;
  if (allViews(active).length > 1) closeView(active, active.focused.active);
  else closeWorkspace(active);
}

// ---------- Context menus per element ----------

function wsMenu(ws: Workspace) {
  const others = workspaces.filter((w) => w !== ws && !w.pinned);
  popup([
    { text: "Rename", icon: icons.pencil, hint: "Ctrl+⇧+R", action: () => startRenameWs(ws) },
    { text: ws.pinned ? "Unpin" : "Pin", icon: ws.pinned ? icons.pinOff : icons.pinMenu, action: () => togglePin(ws) },
    "-",
    { text: "Show in Explorer", icon: icons.folderOpen, action: () => revealItemInDir(toWindowsPath(wsCwd(ws))).catch(() => {}) },
    ...(claudeAccounts().length > 1
      ? [
          "-" as const,
          ...claudeAccounts().map<MenuEntry>((a) => ({
            text: `New shells use ${a.name}`,
            icon: a.id === ws.accountId ? icons.check : "",
            action: () => {
              ws.accountId = a.id;
              scheduleRender();
              scheduleSave();
            },
          })),
        ]
      : []),
    "-",
    {
      text: "Close others",
      enabled: others.length > 0,
      action: () => others.forEach((w) => closeWorkspace(w, false)),
    },
    { text: "Close", icon: icons.closeMenu, danger: true, action: () => closeWorkspace(ws) },
  ]);
}

function tabMenu(ws: Workspace, view: Pane) {
  const group = groupOf(ws, view)!;
  const others = group.views.filter((v) => v !== view);
  popup([
    { text: "Rename", icon: icons.pencil, action: () => startRenameView(ws, view) },
    "-",
    { text: "Split right", icon: icons.splitRightMenu, action: () => split("row", ws, view) },
    { text: "Split down", icon: icons.splitDownMenu, action: () => split("col", ws, view) },
    "-",
    { text: "Close other tabs", enabled: others.length > 0, action: () => others.forEach((v) => closeView(ws, v)) },
    { text: "Close tab", icon: icons.closeMenu, danger: true, action: () => closeView(ws, view) },
  ]);
}

function termMenu(ws: Workspace, v: TermView) {
  focusPane(ws, v);
  const sel = v.term.hasSelection();
  popup([
    { text: "Copy", icon: icons.copy, hint: "Ctrl+⇧+C", enabled: sel, action: () => v.copySelection() },
    { text: "Paste", icon: icons.paste, hint: "Ctrl+V", action: () => v.paste() },
    { text: "Select all", icon: icons.selectAll, action: () => v.term.selectAll() },
    { text: "Clear", icon: icons.eraser, action: () => v.term.clear() },
    "-",
    { text: "Split right", icon: icons.splitRightMenu, hint: "Ctrl+⇧+D", action: () => split("row", ws, v) },
    { text: "Split down", icon: icons.splitDownMenu, hint: "Ctrl+⇧+E", action: () => split("col", ws, v) },
    { text: "Open browser", icon: icons.globeMenu, hint: "Ctrl+⇧+G", action: () => openBrowser(ws) },
    "-",
    { text: "Close tab", icon: icons.closeMenu, hint: "Ctrl+⇧+W", danger: true, action: () => closeView(ws, v) },
  ]);
}

// ---------- Notifications ----------

/** Terminals that are done or need an answer; the number in the red badge in the sidebar */
function attentionCount(ws: Workspace): number {
  return allViews(ws).filter((v) => v.kind === "term" && v.attention).length;
}

/** A terminal reports in. Not flagged if the user is looking at it (active pane, window in front). */
function notify(ws: Workspace, view: TermView, kind: "done" | "input", title: string | null, body: string | null) {
  // Claude finished a turn: this account's limits changed
  const acc = accountOf(ws);
  if (kind === "done" && acc) afterTurn(acc);
  const focused = document.hasFocus();
  const watching = focused && ws === active && ws.focused.active === view;
  if (watching) return;
  view.attention = true;
  scheduleRender();
  if (!focused && notifyAllowed && settings.notifications) {
    const fallback = kind === "done" ? "Claude is done" : "Claude needs an answer";
    sendNotification({ title: title || wsName(ws), body: body || fallback });
  }
}

// ---------- Rendering ----------

let renderQueued = false;
function scheduleRender() {
  scheduleSave();
  if (renderQueued) return;
  renderQueued = true;
  requestAnimationFrame(() => {
    renderQueued = false;
    render();
  });
}

function renderUsage() {
  usageEl.innerHTML = accounts.length
    ? renderLimits(weeklyForecast(claudeAccounts().map((a) => usage.get(a.id))), accounts.map((a) => renderUsageCard(a, usage.get(a.id))).join(""))
    : renderNoAccount();
}

/** Tells agents which workspace and tab every pane is in, when that changed */
let sentNames = "";
function syncPaneNames() {
  const names: Record<string, { workspace: string; tab: string; cwd: string }> = {};
  for (const ws of workspaces)
    for (const v of allViews(ws)) if (v.kind === "term") names[v.pane] = { workspace: wsName(ws), tab: viewName(v), cwd: v.cwd };
  const json = JSON.stringify(names);
  if (json === sentNames) return;
  sentNames = json;
  invoke("agents_names", { names }).catch(() => (sentNames = ""));
}

function render() {
  syncPaneNames();
  app.classList.toggle("sidebar-hidden", sidebarHidden);
  sidebar.style.width = `${sidebarWidth}px`;

  renderUsage();

  let html = "";
  workspaces.forEach((ws, i) => {
    if (i > 0 && workspaces[i - 1].pinned && !ws.pinned) html += `<div class="ws-sep"></div>`;
    const busy = allViews(ws).some((v) => v.busy);
    const dot = busy ? `<span class="dot busy"></span>` : "";
    const count = attentionCount(ws);
    const name = wsName(ws);
    const label =
      renamingWs === ws.id
        ? `<input class="input rename" value="${esc(name)}" />`
        : `<span class="ws-name">${esc(name)}</span>`;
    html += `<div class="ws-item${ws === active ? " active" : ""}${ws.pinned ? " pinned" : ""}" data-ws="${ws.id}">
      <div class="ws-line">${dot}${label}
        ${ws.pinned ? `<span class="pin" title="Pinned">${icons.pin}</span>` : ""}
        ${count ? `<span class="badge danger" title="${count} terminal${count > 1 ? "s" : ""} waiting for you">${count}</span>` : ""}
        ${ws.pinned ? "" : `<button class="xb ws-close" data-close-ws="${ws.id}" title="Close">${icons.close}</button>`}
      </div>
    </div>`;
  });
  wsList.innerHTML = html;
  focusRenameInput(wsList);


  if (active) {
    $(".ws-title").textContent = wsName(active);
    document.title = `${wsName(active)} – shellrunner`;

    for (const group of groups(active.root)) renderTabs(group);
  }
  syncBrowsers();
}

function renderTabs(group: Group) {
  const html = group.views
    .map((v, i) => {
      const ico =
        v.kind === "browser"
          ? `<span class="term-ico">${icons.globe}</span>`
          : v.isClaude
            ? `<span class="claude-ico${v.busy ? " spin" : ""}">✳</span>`
            : `<span class="term-ico">${icons.terminal}</span>`;
      const label =
        renamingView === v ? `<input class="input rename" value="${esc(viewName(v))}" />` : `<span class="tab-name">${esc(viewName(v))}</span>`;
      return `<div class="tab${v === group.active ? " active" : ""}" data-view="${i}" title="${esc(viewName(v))}">
        ${ico}${label}
        <button class="xb tab-close" data-close-view>${icons.close}</button>
      </div>`;
    })
    .join("");
  if (group.html !== html) {
    group.html = html;
    group.tabs.innerHTML = html;
  }
  focusRenameInput(group.tabs);
}

function focusRenameInput(root: HTMLElement) {
  const input = root.querySelector<HTMLInputElement>("input.rename");
  if (input && document.activeElement !== input) {
    input.focus();
    input.select();
  }
}

// ---------- Renaming ----------

function startRenameWs(ws: Workspace) {
  renamingWs = ws.id;
  sidebarHidden = false;
  scheduleRender();
}

function startRenameView(ws: Workspace, view: Pane) {
  if (ws !== active) activate(ws);
  renamingView = view;
  scheduleRender();
}

function finishRename(value: string | null) {
  const v = value?.trim();
  if (renamingWs !== null && value !== null) {
    const ws = findWs(renamingWs);
    if (ws) ws.customName = v || null;
  }
  if (renamingView && value !== null) renamingView.customName = v || null;
  renamingWs = renamingView = null;
  scheduleSave();
  scheduleRender();
  active?.focused.active.focus();
}

function wireRename(root: HTMLElement) {
  root.addEventListener("focusout", (e) => {
    const t = e.target as HTMLInputElement;
    if (t.matches("input.rename") && (renamingWs !== null || renamingView)) finishRename(t.value);
  });
  root.addEventListener("keydown", (e) => {
    const t = e.target as HTMLInputElement;
    if (!t.matches("input.rename")) return;
    e.stopPropagation();
    if (e.key === "Enter") t.blur();
    if (e.key === "Escape") finishRename(null);
  });
}
wireRename(wsList);

// ---------- Interaction ----------

wsList.addEventListener("click", (e) => {
  const t = e.target as HTMLElement;
  const close = t.closest<HTMLElement>("[data-close-ws]");
  if (close) {
    const ws = findWs(close.dataset.closeWs);
    if (ws) closeWorkspace(ws);
    return;
  }
  if (t.matches("input")) return;
  const ws = findWs(t.closest<HTMLElement>("[data-ws]")?.dataset.ws);
  if (ws) activate(ws);
});
wsList.addEventListener("dblclick", (e) => {
  const ws = findWs((e.target as HTMLElement).closest<HTMLElement>("[data-ws]")?.dataset.ws);
  if (ws) startRenameWs(ws);
});
wsList.addEventListener("auxclick", (e) => {
  if (e.button !== 1) return;
  const ws = findWs((e.target as HTMLElement).closest<HTMLElement>("[data-ws]")?.dataset.ws);
  if (ws && !ws.pinned) closeWorkspace(ws);
});
wsList.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  const ws = findWs((e.target as HTMLElement).closest<HTMLElement>("[data-ws]")?.dataset.ws);
  if (ws) wsMenu(ws);
  else
    popup([
      { text: "New workspace", action: () => action("new-ws") },
      { text: "Open folder…", action: () => pickFolder() },
    ]);
});

$(".ws-title").addEventListener("dblclick", (e) => {
  e.stopPropagation();
  if (active) startRenameWs(active);
});

usageEl.addEventListener("click", (e) => {
  if ((e.target as HTMLElement).closest("[data-add-account]")) return showAddAccount();
  const acc = accounts.find((a) => a.id === (e.target as HTMLElement).closest<HTMLElement>("[data-acc]")?.dataset.acc);
  if (acc) refreshUsage(acc);
});

// Suppress the WebView's default context menu everywhere else
document.addEventListener("contextmenu", (e) => {
  if (!(e.target as HTMLElement).closest("input")) e.preventDefault();
});

function newMenu(anchor: HTMLElement) {
  const r = anchor.getBoundingClientRect();
  popup(
    [
      ...claudeAccounts().map<MenuEntry>((a) => ({
        text: `New workspace · ${a.name}`,
        icon: icons.plusMenu,
        hint: a.subscription ?? undefined,
        action: () => createWorkspace({ cwd: startDir(), accountId: a.id }),
      })),
      "-",
      { text: "Open folder…", icon: icons.folderOpen, hint: "Ctrl+⇧+O", action: () => pickFolder() },
      { text: "Open browser", icon: icons.globeMenu, hint: "Ctrl+⇧+G", action: () => openBrowser() },
    ],
    { x: r.left, y: r.bottom + 4 },
  );
}

async function pickFolder() {
  const dir = await openDialog({ directory: true, multiple: false, title: "Folder for the workspace" });
  if (typeof dir === "string") createWorkspace({ cwd: dir });
}

function setOverlay(open: boolean) {
  overlay.classList.toggle("hidden", !open);
  suppressBrowsers(open);
}
overlay.addEventListener("click", (e) => {
  const t = e.target as HTMLElement;
  if (t === overlay || t.closest("[data-close-dialog]")) setOverlay(false);
});

const SHORTCUTS: [string, string][] = [
  ["Ctrl+Shift+N", "New workspace"],
  ["Ctrl+Shift+O", "Workspace from folder"],
  ["Ctrl+Shift+T", "New terminal tab"],
  ["Ctrl+Shift+G", "New browser tab"],
  ["Ctrl+Shift+D / E", "Split right / down"],
  ["Ctrl+Shift+W", "Close tab"],
  ["Ctrl+Tab", "Next tab"],
  ["Ctrl+1 … 9", "Switch workspace"],
  ["Ctrl+Shift+↑ / ↓", "Previous / next workspace"],
  ["Ctrl+Shift+R", "Rename workspace"],
  ["Ctrl+Shift+B", "Toggle sidebar"],
  ["Ctrl+,", "Settings"],
  ["Ctrl+Shift+C / V", "Copy / paste"],
  ["Ctrl+click on link", "Open in default browser"],
  ["Shift+Enter", "New line in Claude"],
];

/** Start folder for new workspaces from the settings, otherwise the home folder */
function startDir(): string {
  return settings.startDir.trim() || home;
}

function showSettings() {
  overlay.innerHTML = `<div class="dialog settings" role="dialog" aria-label="Settings">
    <div class="dialog-head"><h2>Settings</h2><button class="ib sm" data-close-dialog title="Close">${icons.close}</button></div>
    <div class="section-title">Terminal</div>
    <div class="field"><span>Shell for new terminals</span>
      <button type="button" class="select-trigger" data-pick-shell aria-haspopup="menu" aria-label="Shell for new terminals">${shellChoice(shellKind)}${icons.chevronDown}</button></div>
    <div class="field"><span>Font size</span>
      <button type="button" class="select-trigger" data-pick-font aria-haspopup="menu" aria-label="Font size"><span>${settings.fontSize} px</span>${icons.chevronDown}</button></div>
    <div class="field"><span title="New workspaces start here; empty = home folder">Start folder</span>
      <span class="input-group"><input data-setting="startDir" spellcheck="false" aria-label="Start folder" placeholder="${esc(home)}" value="${esc(settings.startDir)}" />
      <button type="button" data-pick-start title="Choose folder">${icons.folderOpen}</button></span></div>
    <div class="section-title">Notifications</div>
    <div class="field"><span>Windows notification when a terminal is done or needs an answer</span>
      <input type="checkbox" class="toggle" data-setting="notifications" aria-label="Windows notifications"${settings.notifications ? " checked" : ""} /></div>
    <div class="section-title">Accounts</div>
    ${accountRows()}
    <p class="muted">When an account reaches its limit, its session continues on the account with the most room among those with "Takes over".</p>
    <div class="field"><span class="muted">Rename an account or hide it from the sidebar</span><button type="button" class="btn" data-add-account>Add account</button></div>
    <div class="section-title">Updates</div>
    <div class="field" data-update-row><span data-update-label>shellrunner</span><button type="button" class="btn" data-update-btn>Check for updates</button></div>
    <div class="section-title">Keyboard shortcuts</div>
    <div class="shortcuts">${SHORTCUTS.map(([k, d]) => `<div class="row"><kbd class="kbd">${k}</kbd><span>${d}</span></div>`).join("")}</div>
  </div>`;
  setOverlay(true);
  mountUpdateSetting($("[data-update-row]"));
}

const FONT_SIZES = [12, 13, 14, 15, 16, 17, 18, 20];

function setFontSize(px: number) {
  settings.fontSize = px;
  saveSettings();
  for (const ws of workspaces) for (const v of allViews(ws)) if (v.kind === "term") v.setFontSize(px);
}

overlay.addEventListener("click", (e) => {
  const trigger = (e.target as HTMLElement).closest<HTMLElement>("[data-pick-font]");
  if (!trigger) return;
  e.preventDefault();
  const r = trigger.getBoundingClientRect();
  openMenu(
    FONT_SIZES.map<MenuEntry>((n) => ({
      text: `${n} px`,
      selected: n === settings.fontSize,
      action: () => {
        setFontSize(n);
        trigger.querySelector("span")!.textContent = `${n} px`;
      },
    })),
    { x: r.left, y: r.bottom + 4, width: r.width },
  );
});

overlay.addEventListener("click", (e) => {
  const trigger = (e.target as HTMLElement).closest<HTMLElement>("[data-pick-shell]");
  if (!trigger) return;
  e.preventDefault();
  const r = trigger.getBoundingClientRect();
  const kinds: ShellSpec["kind"][] = ["wsl", "gitbash", "pwsh", "powershell", "cmd"];
  openMenu(
    kinds.map<MenuEntry>((k) => ({
      // Missing shells stay in the list, greyed out, so it is clear they exist as a choice
      text: shellsAvailable[k] ? SHELL_NAMES[k] : `${SHELL_NAMES[k]} (not installed)`,
      icon: shellsAvailable[k] ? shellMark(k) : "",
      tip: shellsAvailable[k] ? SHELL_WARNING[k] : undefined,
      selected: k === shellKind,
      // Missing WSL2 explains how to set it up
      enabled: shellsAvailable[k] || k === "wsl",
      action: () => {
        if (!shellsAvailable[k]) return showWslHint();
        settings.shell = k;
        saveSettings();
        pickShell();
        trigger.querySelector(".shell-choice")!.outerHTML = shellChoice(shellKind);
      },
    })),
    { x: r.left, y: r.bottom + 4, width: r.width },
  );
});

overlay.addEventListener("click", async (e) => {
  if (!(e.target as HTMLElement).closest("[data-pick-start]")) return;
  e.preventDefault();
  const dir = await openDialog({ directory: true, multiple: false, title: "Start folder for new workspaces" });
  if (typeof dir !== "string") return;
  settings.startDir = dir;
  saveSettings();
  const input = overlay.querySelector<HTMLInputElement>('[data-setting="startDir"]');
  if (input) input.value = dir;
});

overlay.addEventListener("change", (e) => {
  const el = e.target as HTMLInputElement | HTMLSelectElement;
  switch (el.dataset.setting) {
    case "notifications":
      settings.notifications = (el as HTMLInputElement).checked;
      break;
    default:
      return;
  }
  saveSettings();
});

// Start folder is saved while typing: Escape closes the dialog without a change event
overlay.addEventListener("input", (e) => {
  const el = e.target as HTMLInputElement;
  if (el.dataset.setting !== "startDir") return;
  settings.startDir = el.value.trim();
  saveSettings();
});
function action(act: string, el?: HTMLElement) {
  switch (act) {
    case "toggle-sidebar":
      sidebarHidden = !sidebarHidden;
      scheduleRender();
      scheduleSave();
      break;
    case "new-ws":
      createWorkspace({ cwd: startDir() });
      break;
    case "new-menu":
      if (el) newMenu(el);
      break;
    case "settings":
      showSettings();
      break;
    case "min":
      win.minimize();
      break;
    case "max":
      win.toggleMaximize();
      break;
    case "close":
      win.close();
      break;
  }
}

app.addEventListener("click", (e) => {
  const btn = (e.target as HTMLElement).closest<HTMLElement>("[data-act]");
  if (btn) action(btn.dataset.act!, btn);
});

app.querySelectorAll<HTMLElement>(".resize").forEach((h) =>
  h.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || app.classList.contains("maximized")) return;
    e.preventDefault();
    win.startResizeDragging(h.dataset.dir as ResizeDirection);
  }),
);

$(".side-resize").addEventListener("pointerdown", (e) => {
  const h = e.currentTarget as HTMLElement;
  h.setPointerCapture(e.pointerId);
  const move = (ev: PointerEvent) => {
    sidebarWidth = Math.min(480, Math.max(200, ev.clientX - sidebar.getBoundingClientRect().left));
    sidebar.style.width = `${sidebarWidth}px`;
    syncBrowsers();
  };
  const up = () => {
    h.removeEventListener("pointermove", move);
    h.removeEventListener("pointerup", up);
    scheduleSave();
  };
  h.addEventListener("pointermove", move);
  h.addEventListener("pointerup", up);
});

// ---------- Keyboard shortcuts ----------

function shortcutFor(e: KeyboardEvent): (() => void) | null {
  if (e.altKey || e.metaKey || !e.ctrlKey) return null;
  const k = e.key.toLowerCase();
  if (e.shiftKey) {
    const map: Record<string, () => void> = {
      n: () => action("new-ws"),
      o: () => pickFolder(),
      t: () => active && addTab(active),
      g: () => openBrowser(),
      d: () => split("row"),
      e: () => split("col"),
      w: () => closeActivePane(),
      b: () => action("toggle-sidebar"),
      r: () => active && startRenameWs(active),
      arrowup: () => cycleWorkspace(-1),
      arrowdown: () => cycleWorkspace(1),
      tab: () => cycleTab(-1),
    };
    return map[k] ?? null;
  }
  if (k === "tab") return () => cycleTab(1);
  if (k === ",") return () => showSettings();
  if (/^[1-9]$/.test(e.key)) {
    const ws = workspaces[Number(e.key) - 1];
    return ws ? () => activate(ws) : null;
  }
  return null;
}

function isAppShortcut(e: KeyboardEvent): boolean {
  return shortcutFor(e) !== null;
}

function cycleWorkspace(d: number) {
  if (!active || workspaces.length < 2) return;
  const i = workspaces.indexOf(active);
  activate(workspaces[(i + d + workspaces.length) % workspaces.length]);
}

function cycleTab(d: number) {
  if (!active || active.focused.views.length < 2) return;
  const { views, active: current } = active.focused;
  showView(active, views[(views.indexOf(current) + d + views.length) % views.length]);
}

window.addEventListener(
  "keydown",
  (e) => {
    // With a menu open (e.g. the font size list), Escape only closes the menu
    if (e.key === "Escape" && !overlay.classList.contains("hidden") && !menuOpen()) {
      setOverlay(false);
      return;
    }
    if ((e.target as HTMLElement).matches?.("input")) return;
    const fn = shortcutFor(e);
    if (fn) {
      e.preventDefault();
      e.stopPropagation();
      closeMenu();
      fn();
    }
  },
  true,
);

// ---------- Usage limits ----------

async function refreshUsage(acc: Account) {
  const prev = usage.get(acc.id);
  // After a 429, pause for ten minutes; every further request would extend the block
  if (prev?.limitedAt && Date.now() - prev.limitedAt < 10 * 60_000) return;
  usage.set(acc.id, { ...prev, loading: true });
  scheduleRender();
  usage.set(acc.id, await fetchUsage(acc, prev));
  scheduleRender();
  storeUsage();
}

/** Reads the limits the statusline wrote; true if they were newer than what is shown */
async function readStatusline(acc: Account): Promise<boolean> {
  if (acc.kind === "codex") return false;
  const got = statuslineUsage(await invoke("read_statusline_limits", { configDir: acc.configDir }).catch(() => null));
  const prev = usage.get(acc.id);
  if (!got || (prev?.fetchedAt && prev.fetchedAt >= got.fetchedAt)) return false;
  usage.set(acc.id, { ...got, limitedAt: prev?.limitedAt });
  scheduleRender();
  storeUsage();
  return true;
}

/**
 * After a Claude turn: take the limits from the statusline file (no API request). Without a
 * statusline that writes them, ask the API instead, at most once a minute per account.
 */
async function afterTurn(acc: Account) {
  // the statusline runs right after the turn; give it a moment
  await new Promise((r) => setTimeout(r, 1500));
  if (await readStatusline(acc)) return;
  const u = usage.get(acc.id);
  if (!u?.loading && (!u?.fetchedAt || Date.now() - u.fetchedAt > 60_000)) refreshUsage(acc);
}

function storeUsage() {
  const ok = Object.fromEntries([...usage].filter(([, s]) => s.data).map(([id, s]) => [id, { data: s.data, fetchedAt: s.fetchedAt }]));
  localStorage.setItem(USAGE_STORE, JSON.stringify(ok));
}

// ---------- Accounts ----------

async function loadAccounts() {
  const list = await invoke<Account[]>("list_accounts", { wslUncHome: wsl.uncHome, wslHome: wsl.home }).catch(() => []);
  allAccounts = list.map((a) => ({ ...a, name: settings.accountNames[a.id] || a.name }));
  accounts = allAccounts.filter((a) => !settings.hiddenAccounts.includes(a.id));
  localStorage.setItem(ACCOUNTS_STORE, JSON.stringify(accounts));
  for (let i = pendingAccounts.length - 1; i >= 0; i--) if (allAccounts.some((a) => a.id === pendingAccounts[i].id)) pendingAccounts.splice(i, 1);
  scheduleRender();
}

let addKind: "claude" | "codex" = "claude";

function showAddAccount(kind: "claude" | "codex" = "claude") {
  addKind = kind;
  const codex = kind === "codex";
  overlay.innerHTML = `<div class="dialog" role="dialog" aria-label="Add account">
    <div class="dialog-head"><h2>Add account</h2><button class="ib sm" data-close-dialog title="Close">${icons.close}</button></div>
    <div class="field"><span>Type</span><span class="segmented">
      <button type="button" class="btn${codex ? "" : " primary"}" data-account-kind="claude">Claude Code</button>
      <button type="button" class="btn${codex ? " primary" : ""}" data-account-kind="codex">Codex</button></span></div>
    <p>${
      codex
        ? `shellrunner opens a workspace and runs <kbd class="kbd">codex login</kbd> for the new account. Codex shows its limits in the sidebar
      and takes tasks from Claude (for example images); it takes over a session only when an agent asks for it by name.`
        : `shellrunner opens a workspace for the new account and starts Claude Code there. Log in with
      <kbd class="kbd">/login</kbd> if it does not ask by itself; the limits show up in the sidebar once you are in.`
    }</p>
    <div class="field"><span>Name</span><input class="input" data-account-name spellcheck="false" aria-label="Account name" placeholder="Work" /></div>
    <p class="muted" data-account-error hidden></p>
    <div class="dialog-actions"><button class="btn" data-close-dialog>Cancel</button><button class="btn primary" data-create-account>Add and log in</button></div>
  </div>`;
  setOverlay(true);
  overlay.querySelector<HTMLInputElement>("[data-account-name]")!.focus();
}

/** Bash: install Claude Code first if it is missing (asks), then start it */
const START_CLAUDE =
  "clear; command -v claude >/dev/null 2>&1 || { printf '\\nClaude Code is not installed yet. Install it now (curl -fsSL https://claude.ai/install.sh | bash)? [y/N] '; read a; [ \"$a\" = y ] && curl -fsSL https://claude.ai/install.sh | bash && export PATH=\"$HOME/.local/bin:$PATH\"; }; claude\r";

/** `codex login` for a CODEX_HOME, in the pane's shell */
function codexLogin(kind: ShellSpec["kind"], dir: string): string {
  if (kind === "pwsh" || kind === "powershell") return `$env:CODEX_HOME = '${dir.replace(/'/g, "''")}'; codex login\r`;
  if (kind === "cmd") return `set "CODEX_HOME=${dir}" && codex login\r`;
  return `CODEX_HOME='${dir.replace(/'/g, "'\\''")}' codex login\r`;
}

async function createAccount() {
  const input = overlay.querySelector<HTMLInputElement>("[data-account-name]");
  const errEl = overlay.querySelector<HTMLElement>("[data-account-error]");
  const name = input?.value.trim() ?? "";
  if (!input || !errEl) return;
  if (!name) return input.focus();
  const kind = addKind;
  try {
    const made = await invoke<{ id: string; configDir: string; linuxConfigDir: string | null }>("create_account", {
      name,
      kind,
      wslHome: wsl.home,
    });
    settings.accountNames[made.id] = name;
    settings.hiddenAccounts = settings.hiddenAccounts.filter((id) => id !== made.id);
    saveSettings();
    setOverlay(false);
    if (kind === "codex") {
      // Codex runs on Windows: the workspace gets a Windows shell, whatever the setting says
      const shell = windowsShell();
      const cwd = startDir();
      const ws = createWorkspace({ cwd, customName: `${name} login`, root: { kind: "term", cwd, shell } });
      const view = ws.focused.active;
      if (view.kind === "term") view.send(codexLogin(view.shellKind, made.configDir));
    } else {
      if (!pendingAccounts.some((a) => a.id === made.id))
        pendingAccounts.push({ ...made, name, kind: "claude", home: "windows", isDefault: false, subscription: null });
      const ws = createWorkspace({ cwd: startDir(), accountId: made.id, customName: name });
      const view = ws.focused.active;
      if (view.kind === "term") view.send(view.shellKind === "wsl" || view.shellKind === "gitbash" ? START_CLAUDE : "claude\r");
    }
    waitForLogin(made.id);
  } catch (e) {
    errEl.textContent = String(e);
    errEl.hidden = false;
  }
}

/** Looks for the new account's credentials every few seconds until the login is done */
function waitForLogin(id: string) {
  const started = Date.now();
  const timer = setInterval(async () => {
    await loadAccounts();
    const acc = allAccounts.find((a) => a.id === id);
    if (acc) {
      clearInterval(timer);
      refreshUsage(acc);
    } else if (Date.now() - started > 30 * 60_000) clearInterval(timer);
  }, 3000);
}

overlay.addEventListener("click", (e) => {
  const t = e.target as HTMLElement;
  const kindBtn = t.closest<HTMLElement>("[data-account-kind]");
  if (kindBtn) {
    const name = overlay.querySelector<HTMLInputElement>("[data-account-name]")?.value ?? "";
    showAddAccount(kindBtn.dataset.accountKind === "codex" ? "codex" : "claude");
    overlay.querySelector<HTMLInputElement>("[data-account-name]")!.value = name;
  }
  if (t.closest("[data-create-account]")) createAccount();
  if (t.closest("[data-add-account]")) showAddAccount();
});
overlay.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && (e.target as HTMLElement).matches("[data-account-name]")) createAccount();
});

/** Whether an account may take over by itself when another reaches its limit (Codex: off by default) */
function autoHandover(a: Account): boolean {
  return settings.autoHandover[a.id] ?? a.kind !== "codex";
}

function accountRows(): string {
  if (!allAccounts.length) return `<p class="muted">No account yet.</p>`;
  const head = `<div class="account-row account-head"><span></span><span>Sidebar</span><span>Takes over</span></div>`;
  return (
    head +
    allAccounts
      .map((a) => {
        const tip = `${a.id}${a.kind === "codex" ? " · Codex" : ""}${a.subscription ? ` · ${a.subscription}` : ""}`;
        return `<div class="account-row"><input class="input" data-account-rename="${esc(a.id)}" spellcheck="false" value="${esc(a.name)}" title="${esc(tip)}" />
      <span><input type="checkbox" class="toggle" data-account-show="${esc(a.id)}" title="Show in the sidebar"${settings.hiddenAccounts.includes(a.id) ? "" : " checked"} /></span>
      <span><input type="checkbox" class="toggle" data-account-auto="${esc(a.id)}" title="Continues sessions by itself when another account reaches its limit"${autoHandover(a) ? " checked" : ""} /></span></div>`;
      })
      .join("")
  );
}

overlay.addEventListener("input", (e) => {
  const el = e.target as HTMLInputElement;
  const id = el.dataset.accountRename;
  if (!id) return;
  const name = el.value.trim();
  if (name) settings.accountNames[id] = name;
  else delete settings.accountNames[id];
  saveSettings();
  loadAccounts();
});
overlay.addEventListener("change", (e) => {
  const el = e.target as HTMLInputElement;
  const auto = el.dataset.accountAuto;
  if (auto) {
    settings.autoHandover[auto] = el.checked;
    saveSettings();
    return;
  }
  const id = el.dataset.accountShow;
  if (!id) return;
  settings.hiddenAccounts = el.checked ? settings.hiddenAccounts.filter((x) => x !== id) : [...settings.hiddenAccounts, id];
  saveSettings();
  loadAccounts();
});

// ---------- Save / load ----------

let saveTimer = 0;
function saveState() {
  clearTimeout(saveTimer);
  const data = {
    sidebarHidden,
    sidebarWidth,
    active: active ? workspaces.indexOf(active) : 0,
    workspaces: workspaces.map<SavedWorkspace>((w) => ({
      customName: w.customName,
      name: w.name,
      pinned: w.pinned,
      accountId: w.accountId,
      cwd: wsCwd(w),
      root: saveNode(w.root),
      focused: Math.max(0, groups(w.root).indexOf(w.focused)),
    })),
  };
  localStorage.setItem(STORE, JSON.stringify(data));
}
function scheduleSave() {
  clearTimeout(saveTimer);
  saveTimer = window.setTimeout(saveState, 400);
}

/**
 * Installing an update restarts shellrunner. Terminals in tmux keep running and get attached again;
 * only ask when Claude runs in a terminal that would end (no tmux, or not WSL).
 */
function confirmRestart(): boolean {
  const claude = workspaces.some((ws) => allViews(ws).some((v) => v.kind === "term" && v.isClaude && !v.session));
  if (claude && !confirm("Installing the update restarts shellrunner. Claude runs in a terminal that will end (no tmux). Install now?")) return false;
  saveState();
  return true;
}

async function boot() {
  await Promise.all([invoke("browser_close_all"), invoke("pty_kill_all")]).catch(() => {});
  const env = await invoke<{ wsl: WslInfo; gitBash: boolean; pwsh: boolean; windowsHome: string }>("shell_env").catch(() => null);
  if (env) wsl = env.wsl;
  shellsAvailable = { wsl: wsl.ok && !!wsl.distro, gitbash: !!env?.gitBash, pwsh: !!env?.pwsh, powershell: true, cmd: true };
  windowsHome = env?.windowsHome ?? "~";
  pickShell();
  await loadAccounts();
  // WSL2 was chosen but does not work (any more)
  if (!wsl.ok && settings.shell === "wsl") showWslHint();
  initTooltips();
  startUpdateChecks($(".update-bar"), confirmRestart);

  let saved: { sidebarHidden?: boolean; sidebarWidth?: number; active?: number; workspaces?: SavedWorkspace[] } = {};
  try {
    saved = JSON.parse(localStorage.getItem(STORE) ?? "{}");
  } catch {}
  // Terminals that kept running in tmux (after an update, a restart or a reload)
  const tmux =
    shellsAvailable.wsl
      ? await invoke<{ available: boolean; sessions: { name: string; path: string }[] }>("tmux_sessions", { distro: wsl.distro }).catch(() => null)
      : null;
  persistent = !!tmux?.available;
  window.addEventListener("beforeunload", saveState);
  const list = saved.workspaces?.length
    ? saved.workspaces
    : [{ customName: null, accountId: claudeAccounts()[0]?.id ?? "", cwd: startDir() }];
  for (const w of list) createWorkspace({ ...w, activate: false });
  // Sessions no saved pane knows (e.g. created right before a crash): show them instead of
  // leaving agents running unseen
  const known = new Set(workspaces.flatMap((w) => allViews(w)).map((v) => (v.kind === "term" ? v.session : undefined)));
  for (const s of tmux?.sessions ?? []) {
    if (known.has(s.name)) continue;
    createWorkspace({ activate: false, cwd: s.path, root: { kind: "term", cwd: s.path, session: s.name } });
  }
  activate(workspaces[Math.min(saved.active ?? 0, workspaces.length - 1)]);
  // Agents in shellrunner's terminals talk to each other and hand over between accounts
  startAgents(shellsAvailable.wsl && wsl.distro && wsl.uncHome && wsl.home ? { distro: wsl.distro, uncHome: wsl.uncHome, home: wsl.home } : null, {
      accounts: () => accounts,
      allAccounts: () => allAccounts,
      hasDraft: (pane) => termByPane(pane)?.view.hasDraft ?? false,
      afterTakeover: (pane) => termByPane(pane)?.view.confirmSessionCopy() ?? Promise.resolve(),
      usage: (id) => usage.get(id),
      autoAllowed: autoHandover,
      onMessage: (m) => {
        const to = termByPane(m.pane);
        if (!to) return;
        // The sender by its workspace's name, not its pane id
        const sender = termByPane(m.from);
        const ws = sender ? wsName(sender.ws) : m.fromName;
        const name = m.from === "codex" ? "Codex" : ws ? `${ws} (${m.fromAccount})` : m.fromAccount || m.from;
        if (m.kind === "codex") {
          // Codex has no hooks: the message itself is typed into its pane
          // Typed only while Codex still runs there: never into the shell after it quit
          to.view.typeLine(`[shellrunner] Message from ${name}: ${m.text} (answer with the shellrunner send_message tool, to: "${m.from}")`, async () => {
            const st = await paneState(m.pane);
            return st?.kind === "codex" && st.status !== "ended";
          });
          notify(to.ws, to.view, "input", `Message for Codex from ${name}`, m.text.slice(0, 200));
          return;
        }
        // Claude: its hooks hand the message over. An idle Claude (status from its hooks) is woken
        // with a short line, unless the user has a draft there or typed since it became idle, or
        // a takeover runs in the pane (a Claude at its limit is not woken).
        const wake = m.status === "idle" && !isTakingOver(m.pane) && to.view.canWake(m.since);
        const hint = m.status === "working" ? "Claude gets it at the end of its turn" : wake ? "Delivered to Claude" : "Claude gets it with your next prompt";
        to.view.showMessage(`From ${name}`, m.text, hint);
        if (wake) to.view.typeLine(
            `[shellrunner] New message from ${name}.`,
            async () => !isTakingOver(m.pane) && (await paneState(m.pane))?.status === "idle",
            true,
          );
        notify(to.ws, to.view, "input", `Message from ${name}`, m.text.slice(0, 200));
      },
      onDelivered: (pane) => termByPane(pane)?.view.clearMessages(),
      notify: (title, body) => {
        if (notifyAllowed && settings.notifications) sendNotification({ title, body });
      },
    });

  // Limits load once on start. Show the last known ones right away and only refetch when they
  // are older than a minute: fetching on every reload quickly leads to 429 (too many requests).
  try {
    for (const [id, st] of Object.entries(JSON.parse(localStorage.getItem(USAGE_STORE) ?? "{}") as Record<string, UsageState>)) usage.set(id, st);
  } catch {}
  // The statusline file costs no request: prefer it, ask the API only when it is missing or old
  for (const a of accounts) {
    await readStatusline(a);
    const u = usage.get(a.id);
    if (!u?.fetchedAt || Date.now() - u.fetchedAt > 60_000) refreshUsage(a);
  }
  // While Claude runs, the statusline keeps the file fresh; reading it is free
  setInterval(() => accounts.forEach(readStatusline), 15_000);
  // Every 5 minutes every account is brought up to date: from its statusline file if that is
  // fresh, otherwise from the API (accounts nobody uses right now)
  setInterval(async () => {
    for (const a of accounts) {
      await readStatusline(a);
      const u = usage.get(a.id);
      if (!u?.loading && (!u?.fetchedAt || Date.now() - u.fetchedAt > 4 * 60_000)) refreshUsage(a);
    }
  }, 5 * 60_000);
  setInterval(scheduleRender, 30_000);

  window.addEventListener("focus", () => {
    accounts.forEach(readStatusline);
    if (active) {
      active.focused.active.kind === "term" && active.focused.active.clearAttention();
      scheduleRender();
    }
  });

  const syncMax = async () => {
    const max = await win.isMaximized();
    app.classList.toggle("maximized", max);
    $('[data-act="max"]').innerHTML = max ? icons.winRestore : icons.winMax;
    syncBrowsers();
  };
  win.onResized(syncMax);
  syncMax();

  notifyAllowed = await isPermissionGranted().catch(() => false);
  if (!notifyAllowed) notifyAllowed = (await requestPermission().catch(() => "denied")) === "granted";
}

boot();

// Dev builds only: lets a test script drive panes over the WebView's debug port
if (import.meta.env.DEV)
  Object.assign(window, {
    __shellrunnerTest: {
      accounts: () => allAccounts.map((a) => ({ id: a.id, name: a.name, kind: a.kind, home: a.home })),
      open(accountId: string, cwd: string, name: string): string {
        const ws = createWorkspace({ accountId, cwd, customName: name });
        return (allViews(ws)[0] as TermView).pane;
      },
      panes: () =>
        workspaces.flatMap((ws) =>
          allViews(ws)
            .filter((v): v is TermView => v.kind === "term")
            .map((v) => ({ ws: wsName(ws), pane: v.pane, busy: v.busy, claude: v.isClaude, draft: v.hasDraft, title: v.title })),
        ),
      /** Types like a user: through xterm's input, so draft tracking sees it */
      type: (pane: string, text: string) => termByPane(pane)?.view.term.input(text, true),
      screen(pane: string, lines = 40): string {
        const t = termByPane(pane)?.view.term;
        if (!t) return "";
        const b = t.buffer.active;
        const out: string[] = [];
        for (let i = Math.max(0, b.baseY + b.cursorY - lines + 1); i <= b.baseY + b.cursorY; i++) out.push(b.getLine(i)?.translateToString(true) ?? "");
        return out.join("\n");
      },
      confirm: (pane: string) => termByPane(pane)?.view.confirmSessionCopy(15_000).then(() => "done"),
      browsers: () =>
        workspaces
          .flatMap(allViews)
          .filter((v): v is BrowserView => v.kind === "browser")
          .map((v) => ({ url: v.url, shown: v["shown"], created: v["created"], rect: v["lastRect"] })),
      show(pane: string) {
        const t = termByPane(pane);
        if (t) activate(t.ws);
      },
      close(pane: string) {
        const t = termByPane(pane);
        if (t) closeView(t.ws, t.view);
      },
    },
  });
