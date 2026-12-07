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
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { type MenuEntry, closeMenu, menuOpen, openMenu } from "./menu";
import { type ShellSpec, TermView } from "./terminal";
import { type Account, type UsageState, fetchUsage, renderLimits, renderNoAccount, renderUsageCard, statuslineUsage, weeklyForecast } from "./usage";

type ResizeDirection = Parameters<ReturnType<typeof getCurrentWindow>["startResizeDragging"]>[0];

// ---------- Model ----------

type Pane = TermView | BrowserView;

type PaneNode =
  | { kind: "leaf"; view: Pane }
  | { kind: "split"; dir: "row" | "col"; ratio: number; a: PaneNode; b: PaneNode };

interface Tab {
  id: number;
  customName: string | null;
  root: PaneNode;
  active: Pane;
  el: HTMLDivElement;
}

interface Workspace {
  id: number;
  customName: string | null;
  /** Automatic name, fixed once the workspace gets a second tab; until then it follows the first tab */
  name: string | null;
  pinned: boolean;
  accountId: string;
  tabs: Tab[];
  activeTab: Tab;
  el: HTMLDivElement;
}

type SavedNode =
  | { kind: "term"; cwd: string; session?: string; shell?: ShellSpec["kind"] }
  | { kind: "browser"; cwd: string; url: string }
  | { kind: "split"; dir: "row" | "col"; ratio: number; a: SavedNode; b: SavedNode };

interface SavedTab {
  customName: string | null;
  root: SavedNode;
  /** Index of the active pane in views(root) */
  active: number;
}

interface SavedWorkspace {
  customName: string | null;
  name?: string | null;
  pinned?: boolean;
  accountId: string;
  cwd: string;
  /** Since 0.1.2: tabs with their panes and tmux sessions */
  tabs?: SavedTab[];
  activeTab?: number;
}

const STORE = "winmux.state.v1";
const USAGE_STORE = "winmux.usage.v1";
/** Visible accounts of the last start, so their cards show before the account list is loaded */
const ACCOUNTS_STORE = "winmux.accounts.v1";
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
/** Shell for new terminals: the one chosen in the settings if available, otherwise WSL2 with bash, Git Bash, PowerShell */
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
let renamingTab: number | null = null;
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
    <div class="tabbar">
      <div class="tabs"></div>
      <button class="ib sm add-tab" data-act="new-tab" title="New tab (Ctrl+Shift+T)">${icons.plus}</button>
      <div class="grow"></div>
      <button class="ib sm" data-act="new-tab" title="New terminal (Ctrl+Shift+T)">${icons.terminal}</button>
      <button class="ib sm" data-act="browser" title="Open browser (Ctrl+Shift+G)">${icons.globe}</button>
      <button class="ib sm" data-act="split-right" title="Split right (Ctrl+Shift+D)">${icons.splitRight}</button>
      <button class="ib sm" data-act="split-down" title="Split down (Ctrl+Shift+E)">${icons.splitDown}</button>
    </div>
    <div class="stage"></div>
  </main>
  <div class="overlay hidden"></div>
`;

const $ = <T extends HTMLElement = HTMLElement>(sel: string) => app.querySelector<T>(sel)!;
const sidebar = $(".sidebar");
const usageEl = $(".usage");
const wsList = $(".ws-list");
const tabsEl = $(".tabs");
const stage = $(".stage");
const overlay = $(".overlay");

// Before anything asynchronous: sidebar width and the last known accounts and limits, so
// nothing shifts while winmux starts (and no terminal starts at a width it is about to lose)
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
  powershell: "Not recommended: old Windows PowerShell; Claude Code works better in WSL2 or PowerShell 7",
  cmd: "Not recommended: Claude Code works better in WSL2 or PowerShell 7",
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

/** Order winmux picks a shell in when nothing (available) is chosen */
function autoShell(): ShellSpec["kind"] {
  return shellsAvailable.wsl ? "wsl" : shellsAvailable.gitbash ? "gitbash" : shellsAvailable.pwsh ? "pwsh" : "powershell";
}

function pickShell() {
  const want = settings.shell;
  shellKind = want !== "auto" && shellsAvailable[want] ? want : autoShell();
  home = (shellKind === "wsl" ? wsl.home : windowsHome) ?? "~";
}


/** Shown when WSL2 is missing or does not start. Users who dismiss it keep working with Git Bash or PowerShell. */
function showWslHint() {
  overlay.innerHTML = `<div class="dialog" role="alertdialog" aria-label="WSL2 missing">
    <div class="dialog-head"><h2>WSL2 recommended</h2><button class="ib sm" data-close-dialog title="Close">${icons.close}</button></div>
    <p>${esc(wsl.problem ?? "WSL2 is not ready.")}</p>
    <p>Claude Code and other agents work most reliably on Linux, so winmux prefers to run terminals in WSL2 with bash.
    Until then winmux uses <strong>${SHELL_NAMES[shellKind]}</strong>.</p>
    ${
      wsl.fix
        ? `<div class="section-title">How to fix</div>
    <p>Open PowerShell as administrator and run:</p>
    <div class="field"><kbd class="kbd">${esc(wsl.fix)}</kbd><button class="ib sm" data-copy-fix title="Copy command">${icons.copy}</button></div>
    <p class="muted">Then restart Windows if asked, and reopen winmux.</p>`
        : ""
    }
    <div class="dialog-actions"><button class="btn" data-dismiss-wsl>Don't show again</button><button class="btn primary" data-close-dialog>Later</button></div>
  </div>`;
  setOverlay(true);
}

overlay.addEventListener("click", (e) => {
  const t = e.target as HTMLElement;
  if (t.closest("[data-copy-fix]") && wsl.fix) writeText(wsl.fix);
  if (t.closest("[data-dismiss-wsl]")) {
    settings.wslHintDismissed = true;
    saveSettings();
    setOverlay(false);
  }
});
function views(node: PaneNode): Pane[] {
  return node.kind === "leaf" ? [node.view] : [...views(node.a), ...views(node.b)];
}

function allViews(ws: Workspace): Pane[] {
  return ws.tabs.flatMap((t) => views(t.root));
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
  return [...allAccounts, ...pendingAccounts].find((a) => a.id === ws.accountId) ?? accounts[0];
}

function wsCwd(ws: Workspace): string {
  return ws.activeTab.active.cwd;
}

/** Never depends on which tab is active: custom name, else the fixed name, else the first tab's */
function wsName(ws: Workspace): string {
  return ws.customName || ws.name || tabName(ws.tabs[0]);
}

function tabName(tab: Tab): string {
  const claude = [tab.active, ...views(tab.root)].find((v) => v.isClaude && v.title);
  return tab.customName || claude?.title || tab.active.title || leaf(tab.active.cwd);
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

// ---------- Workspaces, tabs, panes ----------

function wsChanged(_ws: Workspace) {
  scheduleRender();
  scheduleSave();
}

function focusPane(ws: Workspace, view: Pane) {
  const tab = ws.tabs.find((t) => views(t.root).includes(view));
  if (view.kind === "term") view.clearAttention();
  if (tab && tab.active !== view) {
    tab.active = view;
    markActivePane(tab);
    scheduleRender();
  }
}

function newTerm(ws: Workspace, cwd: string, session?: string, kind: ShellSpec["kind"] = shellKind): TermView {
  const acc = accountOf(ws);
  // A pane with a tmux session is a WSL terminal, whatever the setting says now
  if (session && shellsAvailable.wsl) kind = "wsl";
  if (!shellsAvailable[kind]) kind = shellKind;
  const isWsl = kind === "wsl" && !!wsl.distro;
  const view: TermView = new TermView({
    cwd,
    session: isWsl && persistent ? (session ?? newSessionName()) : undefined,
    // WSL: linuxConfigDir (null = ~/.claude in Linux); Windows shells: default account without CLAUDE_CONFIG_DIR
    configDir: !acc ? null : isWsl ? acc.linuxConfigDir : acc.isDefault ? null : acc.configDir,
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

function newTab(ws: Workspace, cwd: string, saved?: SavedTab): Tab {
  const el = document.createElement("div");
  el.className = "tab-stage";
  const root: PaneNode = saved ? buildNode(ws, saved.root) : { kind: "leaf", view: newTerm(ws, cwd) };
  const all = views(root);
  const tab: Tab = { id: nextId++, customName: saved?.customName ?? null, root, active: all[saved?.active ?? 0] ?? all[0], el };
  ws.el.appendChild(el);
  layoutTab(tab);
  markActivePane(tab);
  return tab;
}

function buildNode(ws: Workspace, n: SavedNode): PaneNode {
  if (n.kind === "split") return { kind: "split", dir: n.dir, ratio: n.ratio, a: buildNode(ws, n.a), b: buildNode(ws, n.b) };
  if (n.kind === "browser") return { kind: "leaf", view: newBrowser(ws, n.url, n.cwd) };
  return { kind: "leaf", view: newTerm(ws, n.cwd, n.session, n.shell) };
}

function saveNode(n: PaneNode): SavedNode {
  if (n.kind === "split") return { kind: "split", dir: n.dir, ratio: n.ratio, a: saveNode(n.a), b: saveNode(n.b) };
  const v = n.view;
  return v.kind === "browser" ? { kind: "browser", cwd: v.cwd, url: v.url } : { kind: "term", cwd: v.cwd, session: v.session, shell: v.shellKind };
}

function createWorkspace(opts: {
  cwd?: string;
  accountId?: string;
  customName?: string | null;
  name?: string | null;
  pinned?: boolean;
  activate?: boolean;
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
    accountId: opts.accountId ?? active?.accountId ?? accounts[0]?.id ?? "",
    tabs: [],
    activeTab: null!,
    el,
  };
  if (opts.tabs?.length) for (const t of opts.tabs) ws.tabs.push(newTab(ws, opts.cwd ?? home, t));
  else ws.tabs.push(newTab(ws, opts.cwd ?? home));
  ws.activeTab = ws.tabs[Math.min(opts.activeTab ?? 0, ws.tabs.length - 1)];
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
  showTab(ws, ws.activeTab);
  scheduleSave();
}

function showTab(ws: Workspace, tab: Tab) {
  ws.activeTab = tab;
  for (const t of ws.tabs) t.el.classList.toggle("visible", t === tab);
  if (ws === active) {
    for (const v of views(tab.root)) v.mount();
    requestAnimationFrame(() => tab.active.focus());
  }
  scheduleRender();
}

function layoutTab(tab: Tab) {
  const build = (node: PaneNode): HTMLElement => {
    if (node.kind === "leaf") return node.view.el;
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
  const rootEl = build(tab.root);
  rootEl.style.flex = "1 1 0";
  tab.el.replaceChildren(rootEl);
  tab.el.classList.toggle("multi", tab.root.kind === "split");
  markActivePane(tab);
}

function markActivePane(tab: Tab) {
  const all = views(tab.root);
  for (const v of all) {
    v.el.classList.toggle("dim", all.length > 1 && v !== tab.active && v.kind === "term");
    v.el.classList.toggle("focused", all.length > 1 && v === tab.active);
  }
}

/** Insert a new pane next to `target` */
function insertPane(ws: Workspace, tab: Tab, target: Pane, view: Pane, dir: "row" | "col") {
  const replace = (node: PaneNode): PaneNode => {
    if (node.kind === "leaf")
      return node.view === target ? { kind: "split", dir, ratio: 0.5, a: node, b: { kind: "leaf", view } } : node;
    return { ...node, a: replace(node.a), b: replace(node.b) };
  };
  tab.root = replace(tab.root);
  tab.active = view;
  layoutTab(tab);
  showTab(ws, tab);
}

function split(dir: "row" | "col", ws = active, target?: Pane) {
  if (!ws) return;
  const tab = ws.activeTab;
  const t = target ?? tab.active;
  insertPane(ws, tab, t, newTerm(ws, t.cwd), dir);
}

function openBrowser(ws = active, url = "about:blank") {
  if (!ws) return;
  const tab = ws.activeTab;
  insertPane(ws, tab, tab.active, newBrowser(ws, url, tab.active.cwd), "row");
}

/** Link from a terminal: open it in the tab's browser pane, otherwise in a new one to the right */
function openLink(ws: Workspace, from: Pane, uri: string) {
  const tab = ws.tabs.find((t) => views(t.root).includes(from)) ?? ws.activeTab;
  const existing = views(tab.root).find((v): v is BrowserView => v.kind === "browser");
  if (existing) {
    existing.navigate(uri);
    return;
  }
  insertPane(ws, tab, from, newBrowser(ws, uri, from.cwd), "row");
}

function closeView(ws: Workspace, view: Pane) {
  const tab = ws.tabs.find((t) => views(t.root).includes(view));
  if (!tab) return;
  view.dispose();
  if (tab.root.kind === "leaf") return closeTab(ws, tab, true);
  const remove = (node: PaneNode): PaneNode => {
    if (node.kind === "leaf") return node;
    if (node.a.kind === "leaf" && node.a.view === view) return node.b;
    if (node.b.kind === "leaf" && node.b.view === view) return node.a;
    return { ...node, a: remove(node.a), b: remove(node.b) };
  };
  tab.root = remove(tab.root);
  tab.active = views(tab.root).find((v) => v.kind === "term") ?? views(tab.root)[0];
  layoutTab(tab);
  if (ws === active && ws.activeTab === tab) showTab(ws, tab);
  scheduleRender();
}

function closeTab(ws: Workspace, tab: Tab, alreadyDisposed = false) {
  if (!alreadyDisposed) for (const v of views(tab.root)) v.dispose();
  const idx = ws.tabs.indexOf(tab);
  if (idx < 0) return;
  if (idx === 0) ws.name ??= tabName(tab); // the name came from this tab; keep it
  ws.tabs.splice(idx, 1);
  tab.el.remove();
  if (ws.tabs.length === 0) return removeWorkspace(ws);
  if (ws.activeTab === tab) showTab(ws, ws.tabs[Math.min(idx, ws.tabs.length - 1)]);
  scheduleRender();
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
  const tab = active.activeTab;
  if (views(tab.root).length > 1) closeView(active, tab.active);
  else if (active.tabs.length > 1) closeTab(active, tab);
  else closeWorkspace(active);
}

function addTab(ws: Workspace) {
  ws.name ??= tabName(ws.tabs[0]);
  const tab = newTab(ws, wsCwd(ws));
  ws.tabs.push(tab);
  showTab(ws, tab);
}

// ---------- Context menus per element ----------

function wsMenu(ws: Workspace) {
  const others = workspaces.filter((w) => w !== ws && !w.pinned);
  popup([
    { text: "Rename", icon: icons.pencil, hint: "Ctrl+⇧+R", action: () => startRenameWs(ws) },
    { text: ws.pinned ? "Unpin" : "Pin", icon: ws.pinned ? icons.pinOff : icons.pinMenu, action: () => togglePin(ws) },
    "-",
    { text: "New tab", icon: icons.plusMenu, action: () => (activate(ws), addTab(ws)) },
    { text: "Show in Explorer", icon: icons.folderOpen, action: () => revealItemInDir(toWindowsPath(wsCwd(ws))).catch(() => {}) },
    ...(accounts.length > 1
      ? [
          "-" as const,
          ...accounts.map<MenuEntry>((a) => ({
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

function tabMenu(ws: Workspace, tab: Tab) {
  const others = ws.tabs.filter((t) => t !== tab);
  popup([
    { text: "Rename", icon: icons.pencil, action: () => startRenameTab(ws, tab) },
    "-",
    { text: "Split right", icon: icons.splitRightMenu, action: () => (showTab(ws, tab), split("row", ws)) },
    { text: "Split down", icon: icons.splitDownMenu, action: () => (showTab(ws, tab), split("col", ws)) },
    { text: "Browser alongside", icon: icons.globeMenu, action: () => (showTab(ws, tab), openBrowser(ws)) },
    "-",
    { text: "Close other tabs", enabled: others.length > 0, action: () => others.forEach((t) => closeTab(ws, t)) },
    { text: "Close tab", icon: icons.closeMenu, danger: true, action: () => closeTab(ws, tab) },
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
    { text: "Browser alongside", icon: icons.globeMenu, hint: "Ctrl+⇧+G", action: () => openBrowser(ws) },
    "-",
    { text: "Close pane", icon: icons.closeMenu, hint: "Ctrl+⇧+W", danger: true, action: () => closeView(ws, v) },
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
  const watching = focused && ws === active && ws.activeTab.active === view;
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
    ? renderLimits(weeklyForecast(accounts.map((a) => usage.get(a.id))), accounts.map((a) => renderUsageCard(a, usage.get(a.id))).join(""))
    : renderNoAccount();
}

function render() {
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
    document.title = `${wsName(active)} – winmux`;

    tabsEl.innerHTML = active.tabs
      .map((t) => {
        const v = t.active;
        const ico =
          v.kind === "browser"
            ? `<span class="term-ico">${icons.globe}</span>`
            : v.isClaude
              ? `<span class="claude-ico${v.busy ? " spin" : ""}">✳</span>`
              : `<span class="term-ico">${icons.terminal}</span>`;
        const n = views(t.root).length;
        const label =
          renamingTab === t.id
            ? `<input class="input rename" value="${esc(tabName(t))}" />`
            : `<span class="tab-name">${esc(tabName(t))}</span>`;
        return `<div class="tab${t === active!.activeTab ? " active" : ""}" data-tab="${t.id}" title="${esc(tabName(t))}">
          ${ico}${label}${n > 1 ? `<span class="count">${n}</span>` : ""}
          <button class="xb tab-close" data-close-tab="${t.id}">${icons.close}</button>
        </div>`;
      })
      .join("");
    focusRenameInput(tabsEl);
  }
  syncBrowsers();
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

function startRenameTab(ws: Workspace, tab: Tab) {
  if (ws !== active) activate(ws);
  renamingTab = tab.id;
  scheduleRender();
}

function finishRename(value: string | null) {
  const v = value?.trim();
  if (renamingWs !== null && value !== null) {
    const ws = findWs(renamingWs);
    if (ws) ws.customName = v || null;
  }
  if (renamingTab !== null && value !== null) {
    const tab = workspaces.flatMap((w) => w.tabs).find((t) => t.id === renamingTab);
    if (tab) tab.customName = v || null;
  }
  renamingWs = renamingTab = null;
  scheduleSave();
  scheduleRender();
  active?.activeTab.active.focus();
}

for (const root of [wsList, tabsEl]) {
  root.addEventListener("focusout", (e) => {
    const t = e.target as HTMLInputElement;
    if (t.matches("input.rename") && (renamingWs !== null || renamingTab !== null)) finishRename(t.value);
  });
  root.addEventListener("keydown", (e) => {
    const t = e.target as HTMLInputElement;
    if (!t.matches("input.rename")) return;
    e.stopPropagation();
    if (e.key === "Enter") t.blur();
    if (e.key === "Escape") finishRename(null);
  });
}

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

function tabFromEvent(e: Event): Tab | undefined {
  const id = Number((e.target as HTMLElement).closest<HTMLElement>("[data-tab]")?.dataset.tab);
  return active?.tabs.find((x) => x.id === id);
}

tabsEl.addEventListener("click", (e) => {
  if (!active || (e.target as HTMLElement).matches("input")) return;
  const tab = tabFromEvent(e);
  if (!tab) return;
  if ((e.target as HTMLElement).closest("[data-close-tab]")) closeTab(active, tab);
  else showTab(active, tab);
});
tabsEl.addEventListener("dblclick", (e) => {
  const tab = tabFromEvent(e);
  if (tab && active) startRenameTab(active, tab);
});
tabsEl.addEventListener("auxclick", (e) => {
  const tab = tabFromEvent(e);
  if (e.button === 1 && tab && active) closeTab(active, tab);
});
tabsEl.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  const tab = tabFromEvent(e);
  if (tab && active) tabMenu(active, tab);
});
$(".tabbar").addEventListener("contextmenu", (e) => e.preventDefault());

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
      ...accounts.map<MenuEntry>((a) => ({
        text: `New workspace · ${a.name}`,
        icon: icons.plusMenu,
        hint: a.subscription ?? undefined,
        action: () => createWorkspace({ cwd: startDir(), accountId: a.id }),
      })),
      "-",
      { text: "Open folder…", icon: icons.folderOpen, hint: "Ctrl+⇧+O", action: () => pickFolder() },
      { text: "New tab", icon: icons.terminalMenu, hint: "Ctrl+⇧+T", action: () => action("new-tab") },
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
  ["Ctrl+Shift+T", "New tab"],
  ["Ctrl+Shift+G", "Browser alongside"],
  ["Ctrl+Shift+D / E", "Split right / down"],
  ["Ctrl+Shift+W", "Close pane / tab"],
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
    <div class="section-title">Claude accounts</div>
    ${accountRows()}
    <div class="field"><span class="muted">Rename an account or hide it from the sidebar</span><button type="button" class="btn" data-add-account>Add account</button></div>
    <div class="section-title">Updates</div>
    <div class="field" data-update-row><span data-update-label>winmux</span><button type="button" class="btn" data-update-btn>Check for updates</button></div>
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
      enabled: shellsAvailable[k],
      action: () => {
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
    case "new-tab":
      if (active) addTab(active);
      break;
    case "browser":
      openBrowser();
      break;
    case "split-right":
      split("row");
      break;
    case "split-down":
      split("col");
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
      t: () => action("new-tab"),
      g: () => openBrowser(),
      d: () => action("split-right"),
      e: () => action("split-down"),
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
  if (!active || active.tabs.length < 2) return;
  const i = active.tabs.indexOf(active.activeTab);
  showTab(active, active.tabs[(i + d + active.tabs.length) % active.tabs.length]);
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

function showAddAccount() {
  overlay.innerHTML = `<div class="dialog" role="dialog" aria-label="Add account">
    <div class="dialog-head"><h2>Add Claude account</h2><button class="ib sm" data-close-dialog title="Close">${icons.close}</button></div>
    <p>winmux opens a workspace for the new account and starts Claude Code there. Log in with
      <kbd class="kbd">/login</kbd> if it does not ask by itself; the limits show up in the sidebar once you are in.</p>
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

async function createAccount() {
  const input = overlay.querySelector<HTMLInputElement>("[data-account-name]");
  const errEl = overlay.querySelector<HTMLElement>("[data-account-error]");
  const name = input?.value.trim() ?? "";
  if (!input || !errEl) return;
  if (!name) return input.focus();
  try {
    const made = await invoke<{ id: string; configDir: string; linuxConfigDir: string | null }>("create_account", {
      name,
      wslUncHome: wsl.uncHome,
      wslHome: wsl.home,
    });
    settings.accountNames[made.id] = name;
    settings.hiddenAccounts = settings.hiddenAccounts.filter((id) => id !== made.id);
    saveSettings();
    if (!pendingAccounts.some((a) => a.id === made.id))
      pendingAccounts.push({ ...made, name, isDefault: false, subscription: null });
    setOverlay(false);
    const ws = createWorkspace({ cwd: startDir(), accountId: made.id, customName: name });
    const view = ws.activeTab.active;
    if (view.kind === "term") view.send(view.shellKind === "wsl" || view.shellKind === "gitbash" ? START_CLAUDE : "claude\r");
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
  if (t.closest("[data-create-account]")) createAccount();
  if (t.closest("[data-add-account]")) showAddAccount();
});
overlay.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && (e.target as HTMLElement).matches("[data-account-name]")) createAccount();
});

function accountRows(): string {
  if (!allAccounts.length) return `<p class="muted">No account yet.</p>`;
  return allAccounts
    .map(
      (a) => `<div class="field account-row"><input class="input" data-account-rename="${esc(a.id)}" spellcheck="false" value="${esc(a.name)}" title="${esc(a.id)}${a.subscription ? ` · ${esc(a.subscription)}` : ""}" />
      <input type="checkbox" class="toggle" data-account-show="${esc(a.id)}" title="Show in the sidebar"${settings.hiddenAccounts.includes(a.id) ? "" : " checked"} /></div>`,
    )
    .join("");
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
      tabs: w.tabs.map<SavedTab>((t) => ({ customName: t.customName, root: saveNode(t.root), active: Math.max(0, views(t.root).indexOf(t.active)) })),
      activeTab: Math.max(0, w.tabs.indexOf(w.activeTab)),
    })),
  };
  localStorage.setItem(STORE, JSON.stringify(data));
}
function scheduleSave() {
  clearTimeout(saveTimer);
  saveTimer = window.setTimeout(saveState, 400);
}

/**
 * Installing an update restarts winmux. Terminals in tmux keep running and get attached again;
 * only ask when Claude runs in a terminal that would end (no tmux, or not WSL).
 */
function confirmRestart(): boolean {
  const claude = workspaces.some((ws) => allViews(ws).some((v) => v.kind === "term" && v.isClaude && !v.session));
  if (claude && !confirm("Installing the update restarts winmux. Claude runs in a terminal that will end (no tmux). Install now?")) return false;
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
  if (!wsl.ok && (settings.shell === "auto" || settings.shell === "wsl") && !settings.wslHintDismissed) showWslHint();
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
    : [{ customName: null, accountId: accounts[0]?.id ?? "", cwd: startDir() }];
  for (const w of list) createWorkspace({ ...w, activate: false });
  // Sessions no saved pane knows (e.g. created right before a crash): show them instead of
  // leaving agents running unseen
  const known = new Set(workspaces.flatMap((w) => allViews(w)).map((v) => (v.kind === "term" ? v.session : undefined)));
  for (const s of tmux?.sessions ?? []) {
    if (known.has(s.name)) continue;
    createWorkspace({ activate: false, cwd: s.path, tabs: [{ customName: null, active: 0, root: { kind: "term", cwd: s.path, session: s.name } }] });
  }
  activate(workspaces[Math.min(saved.active ?? 0, workspaces.length - 1)]);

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
      active.activeTab.active.kind === "term" && active.activeTab.active.clearAttention();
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
