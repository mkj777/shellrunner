import "@xterm/xterm/css/xterm.css";
import "./styles.css";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { BrowserView, suppressBrowsers, syncBrowsers } from "./browser";
import { icons } from "./icons";
import { saveSettings, settings } from "./settings";
import { startUpdateChecks } from "./update";
import { initTooltips } from "./tooltip";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { type MenuEntry, closeMenu, openMenu } from "./menu";
import { type ShellSpec, TermView } from "./terminal";
import { type Account, type UsageState, fetchUsage, renderUsageCard } from "./usage";

type ResizeDirection = Parameters<ReturnType<typeof getCurrentWindow>["startResizeDragging"]>[0];

// ---------- Modell ----------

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
  pinned: boolean;
  accountId: string;
  tabs: Tab[];
  activeTab: Tab;
  el: HTMLDivElement;
}

interface SavedWorkspace {
  customName: string | null;
  pinned?: boolean;
  accountId: string;
  cwd: string;
}

const STORE = "wmux.state.v1";
const USAGE_STORE = "wmux.usage.v1";
const win = getCurrentWindow();

let accounts: Account[] = [];
const usage = new Map<string, UsageState>();
/** Linux-Home in WSL, z. B. /home/max */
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
/** WSL2 mit bash, sonst Git Bash, sonst PowerShell */
let shellKind: ShellSpec["kind"] = "powershell";
const workspaces: Workspace[] = [];
let active: Workspace | null = null;
let nextId = 1;
let sidebarHidden = false;
let sidebarWidth = 270;
let renamingWs: number | null = null;
let renamingTab: number | null = null;
let notifyAllowed = false;

// ---------- Grundgerüst ----------

const app = document.getElementById("app")!;
app.innerHTML = `
  <div class="resize n" data-dir="North"></div><div class="resize s" data-dir="South"></div>
  <div class="resize e" data-dir="East"></div><div class="resize w" data-dir="West"></div>
  <div class="resize nw" data-dir="NorthWest"></div><div class="resize ne" data-dir="NorthEast"></div>
  <div class="resize sw" data-dir="SouthWest"></div><div class="resize se" data-dir="SouthEast"></div>
  <aside class="sidebar">
    <div class="side-top" data-tauri-drag-region>
      <button class="ib" data-act="toggle-sidebar" title="Seitenleiste (Strg+Umschalt+B)">${icons.sidebar}</button>
      <span class="plus-group">
        <button class="ib" data-act="new-ws" title="Neuer Workspace (Strg+Umschalt+N)">${icons.plus}</button>
        <button class="ib narrow" data-act="new-menu" title="Weitere Optionen">${icons.chevron}</button>
      </span>
      <div class="grow" data-tauri-drag-region></div>
      <button class="ib" data-act="settings" title="Einstellungen (Strg+,)">${icons.settings}</button>
    </div>
    <div class="usage"></div>
    <div class="ws-list"></div>
    <div class="update-bar" hidden></div>
    <div class="side-resize"></div>
  </aside>
  <main class="main">
    <header class="header" data-tauri-drag-region>
      <button class="ib show-sidebar" data-act="toggle-sidebar" title="Seitenleiste">${icons.sidebar}</button>
      <div class="title-wrap" data-tauri-drag-region>
        <span class="folder">${icons.folder}</span>
        <span class="ws-title" data-tauri-drag-region></span>
      </div>
      <div class="grow" data-tauri-drag-region></div>
      <div class="winctl">
        <button data-act="min" title="Minimieren">${icons.winMin}</button>
        <button data-act="max" class="max" title="Maximieren">${icons.winMax}</button>
        <button data-act="close" class="close" title="Schließen">${icons.winClose}</button>
      </div>
    </header>
    <div class="tabbar">
      <div class="tabs"></div>
      <button class="ib sm add-tab" data-act="new-tab" title="Neuer Tab (Strg+Umschalt+T)">${icons.plus}</button>
      <div class="grow"></div>
      <button class="ib sm" data-act="new-tab" title="Neues Terminal (Strg+Umschalt+T)">${icons.terminal}</button>
      <button class="ib sm" data-act="browser" title="Browser öffnen (Strg+Umschalt+G)">${icons.globe}</button>
      <button class="ib sm" data-act="split-right" title="Rechts teilen (Strg+Umschalt+D)">${icons.splitRight}</button>
      <button class="ib sm" data-act="split-down" title="Unten teilen (Strg+Umschalt+E)">${icons.splitDown}</button>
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

// ---------- Hilfen ----------

const esc = (s: string) =>
  s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

/** Pfad mit / als Trenner und ~ für das Home (Linux-Home in WSL, sonst Windows-Benutzerordner) */
function tildePath(p: string): string {
  const s = p.replace(/\\/g, "/").replace(/\/+$/, "") || "/";
  const h = home.replace(/\\/g, "/").replace(/\/+$/, "");
  const windows = /^[A-Za-z]:/.test(h);
  const same = (a: string, b: string) => (windows ? a.toLowerCase() === b.toLowerCase() : a === b);
  if (same(s, h)) return "~";
  if (h !== "~" && same(s.slice(0, h.length + 1), h + "/")) return "~" + s.slice(h.length);
  return s;
}

function shortPath(p: string): string {
  const s = tildePath(p);
  const parts = s.split("/").filter(Boolean);
  if (parts.length <= 3) return s;
  return ".../" + parts.slice(-3).join("/");
}

function leaf(p: string): string {
  const s = tildePath(p);
  if (s === "~") return "~";
  const parts = s.split("/").filter(Boolean);
  return parts[parts.length - 1] ?? s;
}

/** Pfad für den Windows-Explorer: Linux-Pfade aus WSL werden zu \\wsl.localhost\Distro\… */
function toWindowsPath(p: string): string {
  if (p === "~") p = home;
  if (!p.startsWith("/") || !wsl.distro) return p;
  const m = p.match(/^\/mnt\/([a-z])(\/.*)?$/);
  if (m) return `${m[1].toUpperCase()}:${(m[2] ?? "\\").replace(/\//g, "\\")}`;
  return wslRoot() + p.replace(/\//g, "\\");
}

/** UNC-Wurzel der Distribution, wie wslpath sie liefert (\\wsl.localhost\… oder auf älteren Systemen \\wsl$\…) */
function wslRoot(): string {
  const tail = (wsl.home ?? "").replace(/\//g, "\\");
  if (wsl.uncHome && tail && wsl.uncHome.toLowerCase().endsWith(tail.toLowerCase())) {
    return wsl.uncHome.slice(0, -tail.length);
  }
  return `\\\\wsl.localhost\\${wsl.distro}`;
}

const SHELL_NAMES: Record<ShellSpec["kind"], string> = { wsl: "WSL2", gitbash: "Git Bash", powershell: "PowerShell" };

/** Hinweis, wenn WSL2 fehlt oder nicht startet. Wer ihn ignoriert, arbeitet mit Git Bash oder PowerShell weiter. */
function showWslHint() {
  overlay.innerHTML = `<div class="dialog" role="alertdialog" aria-label="WSL2 fehlt">
    <div class="dialog-head"><h2>WSL2 empfohlen</h2><button class="ib sm" data-close-dialog title="Schließen">${icons.close}</button></div>
    <p>${esc(wsl.problem ?? "WSL2 ist nicht bereit.")}</p>
    <p>Claude Code und andere Agenten arbeiten unter Linux am zuverlässigsten, deshalb startet wmux Terminals am liebsten in WSL2 mit bash.
    Bis dahin nutzt wmux <strong>${SHELL_NAMES[shellKind]}</strong>.</p>
    ${
      wsl.fix
        ? `<div class="section-title">So geht's</div>
    <p>PowerShell als Administrator öffnen und ausführen:</p>
    <div class="field"><kbd class="kbd">${esc(wsl.fix)}</kbd><button class="ib sm" data-copy-fix title="Befehl kopieren">${icons.copy}</button></div>
    <p class="muted">Danach Windows neu starten, falls verlangt, und wmux neu öffnen.</p>`
        : ""
    }
    <div class="dialog-actions"><button class="btn" data-dismiss-wsl>Ignorieren</button><button class="btn primary" data-close-dialog>Später</button></div>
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

function accountOf(ws: Workspace): Account | undefined {
  return accounts.find((a) => a.id === ws.accountId) ?? accounts[0];
}

function wsCwd(ws: Workspace): string {
  return ws.activeTab.active.cwd;
}

function wsName(ws: Workspace): string {
  if (ws.customName) return ws.customName;
  for (const v of [ws.activeTab.active, ...allViews(ws)]) {
    if (v.isClaude && v.title) return v.title;
  }
  const a = ws.activeTab.active;
  return (a.kind === "term" && a.title) || leaf(wsCwd(ws));
}

function tabName(tab: Tab): string {
  const claude = [tab.active, ...views(tab.root)].find((v) => v.isClaude && v.title);
  return tab.customName || claude?.title || tab.active.title || leaf(tab.active.cwd);
}

const findWs = (id: unknown) => workspaces.find((w) => w.id === Number(id));

// ---------- Kontextmenüs ----------

/** Letzte Zeigerposition, damit Menüs dort aufgehen, wo geklickt wurde */
let pointer = { x: 0, y: 0 };
window.addEventListener("pointerdown", (e) => (pointer = { x: e.clientX, y: e.clientY }), true);
window.addEventListener("contextmenu", (e) => (pointer = { x: e.clientX, y: e.clientY }), true);

function popup(items: MenuEntry[], at?: { x: number; y: number }) {
  openMenu(items, at ?? pointer);
}

// ---------- Workspaces, Tabs, Bereiche ----------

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

function newTerm(ws: Workspace, cwd: string): TermView {
  const acc = accountOf(ws);
  const view: TermView = new TermView({
    cwd,
    // WSL: linuxConfigDir (null = ~/.claude in Linux); Windows-Shells: Standard-Account ohne CLAUDE_CONFIG_DIR
    configDir: !acc ? null : shellKind === "wsl" ? acc.linuxConfigDir : acc.isDefault ? null : acc.configDir,
    shell: shellKind === "wsl" && wsl.distro ? { kind: "wsl", distro: wsl.distro } : { kind: shellKind === "wsl" ? "powershell" : shellKind },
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

function newTab(ws: Workspace, cwd: string): Tab {
  const el = document.createElement("div");
  el.className = "tab-stage";
  const view = newTerm(ws, cwd);
  const tab: Tab = { id: nextId++, customName: null, root: { kind: "leaf", view }, active: view, el };
  ws.el.appendChild(el);
  layoutTab(tab);
  return tab;
}

function createWorkspace(opts: {
  cwd?: string;
  accountId?: string;
  customName?: string | null;
  pinned?: boolean;
  activate?: boolean;
}) {
  const el = document.createElement("div");
  el.className = "ws-stage";
  stage.appendChild(el);
  const ws: Workspace = {
    id: nextId++,
    customName: opts.customName ?? null,
    pinned: !!opts.pinned,
    accountId: opts.accountId ?? active?.accountId ?? accounts[0]?.id ?? "",
    tabs: [],
    activeTab: null!,
    el,
  };
  const tab = newTab(ws, opts.cwd ?? home);
  ws.tabs.push(tab);
  ws.activeTab = tab;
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

/** Neuen Bereich neben `target` einsetzen */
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

/** Link aus einem Terminal: im Browser-Bereich desselben Tabs öffnen, sonst rechts daneben */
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
  ws.tabs.splice(idx, 1);
  tab.el.remove();
  if (ws.tabs.length === 0) return removeWorkspace(ws);
  if (ws.activeTab === tab) showTab(ws, ws.tabs[Math.min(idx, ws.tabs.length - 1)]);
  scheduleRender();
}

function closeWorkspace(ws: Workspace, ask = true) {
  const all = allViews(ws);
  if (ask && all.some((v) => v.isClaude) && !confirm(`„${wsName(ws)}“ schließen? Claude läuft dort noch.`)) return;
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
  const tab = newTab(ws, wsCwd(ws));
  ws.tabs.push(tab);
  showTab(ws, tab);
}

// ---------- Kontextmenüs der einzelnen Elemente ----------

function wsMenu(ws: Workspace) {
  const others = workspaces.filter((w) => w !== ws && !w.pinned);
  popup([
    { text: "Umbenennen", icon: icons.pencil, hint: "Strg+⇧+R", action: () => startRenameWs(ws) },
    { text: ws.pinned ? "Lösen" : "Anheften", icon: ws.pinned ? icons.pinOff : icons.pinMenu, action: () => togglePin(ws) },
    "-",
    { text: "Neuer Tab", icon: icons.plusMenu, action: () => (activate(ws), addTab(ws)) },
    { text: "Im Explorer zeigen", icon: icons.folderOpen, action: () => revealItemInDir(toWindowsPath(wsCwd(ws))).catch(() => {}) },
    ...(accounts.length > 1
      ? [
          "-" as const,
          ...accounts.map<MenuEntry>((a) => ({
            text: `Neue Shells mit ${a.name}`,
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
      text: "Andere schließen",
      enabled: others.length > 0,
      action: () => others.forEach((w) => closeWorkspace(w, false)),
    },
    { text: "Schließen", icon: icons.closeMenu, danger: true, action: () => closeWorkspace(ws) },
  ]);
}

function tabMenu(ws: Workspace, tab: Tab) {
  const others = ws.tabs.filter((t) => t !== tab);
  popup([
    { text: "Umbenennen", icon: icons.pencil, action: () => startRenameTab(ws, tab) },
    "-",
    { text: "Rechts teilen", icon: icons.splitRightMenu, action: () => (showTab(ws, tab), split("row", ws)) },
    { text: "Unten teilen", icon: icons.splitDownMenu, action: () => (showTab(ws, tab), split("col", ws)) },
    { text: "Browser daneben", icon: icons.globeMenu, action: () => (showTab(ws, tab), openBrowser(ws)) },
    "-",
    { text: "Andere Tabs schließen", enabled: others.length > 0, action: () => others.forEach((t) => closeTab(ws, t)) },
    { text: "Tab schließen", icon: icons.closeMenu, danger: true, action: () => closeTab(ws, tab) },
  ]);
}

function termMenu(ws: Workspace, v: TermView) {
  focusPane(ws, v);
  const sel = v.term.hasSelection();
  popup([
    { text: "Kopieren", icon: icons.copy, hint: "Strg+⇧+C", enabled: sel, action: () => v.copySelection() },
    { text: "Einfügen", icon: icons.paste, hint: "Strg+V", action: () => v.paste() },
    { text: "Alles auswählen", icon: icons.selectAll, action: () => v.term.selectAll() },
    { text: "Leeren", icon: icons.eraser, action: () => v.term.clear() },
    "-",
    { text: "Rechts teilen", icon: icons.splitRightMenu, hint: "Strg+⇧+D", action: () => split("row", ws, v) },
    { text: "Unten teilen", icon: icons.splitDownMenu, hint: "Strg+⇧+E", action: () => split("col", ws, v) },
    { text: "Browser daneben", icon: icons.globeMenu, hint: "Strg+⇧+G", action: () => openBrowser(ws) },
    "-",
    { text: "Bereich schließen", icon: icons.closeMenu, hint: "Strg+⇧+W", danger: true, action: () => closeView(ws, v) },
  ]);
}

// ---------- Benachrichtigungen ----------

/** Terminals, die fertig sind oder eine Antwort brauchen; Zahl im roten Kreis in der Seitenleiste */
function attentionCount(ws: Workspace): number {
  return allViews(ws).filter((v) => v.kind === "term" && v.attention).length;
}

/** Ein Terminal meldet sich. Wer gerade hinsieht (aktiver Bereich, Fenster im Vordergrund), wird nicht markiert. */
function notify(ws: Workspace, view: TermView, kind: "done" | "input", title: string | null, body: string | null) {
  const focused = document.hasFocus();
  const watching = focused && ws === active && ws.activeTab.active === view;
  if (watching) return;
  view.attention = true;
  scheduleRender();
  if (!focused && notifyAllowed && settings.notifications) {
    const fallback = kind === "done" ? "Claude ist fertig" : "Claude braucht eine Antwort";
    sendNotification({ title: title || wsName(ws), body: body || fallback });
  }
}

// ---------- Rendering ----------

let renderQueued = false;
function scheduleRender() {
  if (renderQueued) return;
  renderQueued = true;
  requestAnimationFrame(() => {
    renderQueued = false;
    render();
  });
}

function render() {
  app.classList.toggle("sidebar-hidden", sidebarHidden);
  sidebar.style.width = `${sidebarWidth}px`;

  usageEl.innerHTML = accounts.map((a) => renderUsageCard(a, usage.get(a.id))).join("");

  const multi = accounts.length > 1;
  let html = "";
  workspaces.forEach((ws, i) => {
    if (i > 0 && workspaces[i - 1].pinned && !ws.pinned) html += `<div class="ws-sep"></div>`;
    const busy = allViews(ws).some((v) => v.busy);
    const dot = busy ? `<span class="dot busy"></span>` : "";
    const count = attentionCount(ws);
    const acc = accountOf(ws);
    const name = wsName(ws);
    const path = shortPath(wsCwd(ws));
    const label =
      renamingWs === ws.id
        ? `<input class="input rename" value="${esc(name)}" />`
        : `<span class="ws-name">${esc(name)}</span>`;
    html += `<div class="ws-item${ws === active ? " active" : ""}${ws.pinned ? " pinned" : ""}" data-ws="${ws.id}">
      <div class="ws-line">${dot}${label}
        ${ws.pinned ? `<span class="pin" title="Angeheftet">${icons.pin}</span>` : ""}
        ${multi && acc ? `<span class="acc">${esc(acc.name.replace("Claude ", "c"))}</span>` : ""}
        ${count ? `<span class="badge danger" title="${count} Terminal${count > 1 ? "s" : ""} warten auf dich">${count}</span>` : ""}
        ${ws.pinned ? "" : `<button class="xb ws-close" data-close-ws="${ws.id}" title="Schließen">${icons.close}</button>`}
      </div>
      ${path !== name ? `<div class="ws-path">${esc(path)}</div>` : ""}
    </div>`;
  });
  wsList.innerHTML = html;
  focusRenameInput(wsList);


  if (active) {
    $(".ws-title").textContent = wsName(active);
    document.title = `${wsName(active)} – wmux`;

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

// ---------- Umbenennen ----------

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

// ---------- Interaktion ----------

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
      { text: "Neuer Workspace", action: () => action("new-ws") },
      { text: "Ordner öffnen…", action: () => pickFolder() },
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
  const acc = accounts.find((a) => a.id === (e.target as HTMLElement).closest<HTMLElement>("[data-acc]")?.dataset.acc);
  if (acc) refreshUsage(acc);
});

// Standard-Kontextmenü des WebViews überall sonst unterdrücken
document.addEventListener("contextmenu", (e) => {
  if (!(e.target as HTMLElement).closest("input")) e.preventDefault();
});

function newMenu(anchor: HTMLElement) {
  const r = anchor.getBoundingClientRect();
  popup(
    [
      ...accounts.map<MenuEntry>((a) => ({
        text: `Neuer Workspace · ${a.name}`,
        icon: icons.plusMenu,
        hint: a.subscription ?? undefined,
        action: () => createWorkspace({ cwd: startDir(), accountId: a.id }),
      })),
      "-",
      { text: "Ordner öffnen…", icon: icons.folderOpen, hint: "Strg+⇧+O", action: () => pickFolder() },
      { text: "Neuer Tab", icon: icons.terminalMenu, hint: "Strg+⇧+T", action: () => action("new-tab") },
      { text: "Browser öffnen", icon: icons.globeMenu, hint: "Strg+⇧+G", action: () => openBrowser() },
    ],
    { x: r.left, y: r.bottom + 4 },
  );
}

async function pickFolder() {
  const dir = await openDialog({ directory: true, multiple: false, title: "Ordner für den Workspace" });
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
  ["Strg+Umschalt+N", "Neuer Workspace"],
  ["Strg+Umschalt+O", "Workspace aus Ordner"],
  ["Strg+Umschalt+T", "Neuer Tab"],
  ["Strg+Umschalt+G", "Browser daneben"],
  ["Strg+Umschalt+D / E", "Rechts / unten teilen"],
  ["Strg+Umschalt+W", "Bereich / Tab schließen"],
  ["Strg+Tab", "Nächster Tab"],
  ["Strg+1 … 9", "Workspace wechseln"],
  ["Strg+Umschalt+↑ / ↓", "Vorheriger / nächster Workspace"],
  ["Strg+Umschalt+R", "Workspace umbenennen"],
  ["Strg+Umschalt+B", "Seitenleiste ein/aus"],
  ["Strg+,", "Einstellungen"],
  ["Strg+Umschalt+C / V", "Kopieren / Einfügen"],
  ["Strg+Klick auf Link", "Im Standardbrowser öffnen"],
  ["Umschalt+Enter", "Neue Zeile in Claude"],
];

/** Startordner neuer Workspaces aus den Einstellungen, sonst das Home */
function startDir(): string {
  return settings.startDir.trim() || home;
}

function showSettings() {
  overlay.innerHTML = `<div class="dialog settings" role="dialog" aria-label="Einstellungen">
    <div class="dialog-head"><h2>Einstellungen</h2><button class="ib sm" data-close-dialog title="Schließen">${icons.close}</button></div>
    <div class="section-title">Terminal</div>
    <label class="field"><span>Schriftgröße</span>
      <button type="button" class="select-trigger" data-pick-font aria-haspopup="menu"><span>${settings.fontSize} px</span>${icons.chevronDown}</button></label>
    <label class="field" title="Neue Workspaces starten hier; leer = Home"><span>Startordner</span>
      <span class="input-group"><input data-setting="startDir" spellcheck="false" placeholder="${esc(home)}" value="${esc(settings.startDir)}" />
      <button type="button" data-pick-start title="Ordner wählen">${icons.folderOpen}</button></span></label>
    <div class="section-title">Benachrichtigungen</div>
    <label class="field"><span>Windows-Benachrichtigung, wenn ein Terminal fertig ist oder eine Antwort braucht</span>
      <input type="checkbox" class="toggle" data-setting="notifications"${settings.notifications ? " checked" : ""} /></label>
    <div class="section-title">Tastenkürzel</div>
    <div class="shortcuts">${SHORTCUTS.map(([k, d]) => `<div class="row"><kbd class="kbd">${k}</kbd><span>${d}</span></div>`).join("")}</div>
  </div>`;
  setOverlay(true);
}

const FONT_SIZES = [11, 12, 13, 14, 15, 16, 18];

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
      icon: n === settings.fontSize ? icons.check : "",
      action: () => {
        setFontSize(n);
        trigger.querySelector("span")!.textContent = `${n} px`;
      },
    })),
    { x: r.left, y: r.bottom + 4, width: r.width },
  );
});

overlay.addEventListener("click", async (e) => {
  if (!(e.target as HTMLElement).closest("[data-pick-start]")) return;
  e.preventDefault();
  const dir = await openDialog({ directory: true, multiple: false, title: "Startordner für neue Workspaces" });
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
    case "startDir":
      settings.startDir = el.value.trim();
      break;
    default:
      return;
  }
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

// ---------- Tastenkürzel ----------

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
    if (e.key === "Escape" && !overlay.classList.contains("hidden")) {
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

// ---------- Limits ----------

async function refreshUsage(acc: Account) {
  const prev = usage.get(acc.id);
  // Nach 429 zehn Minuten Pause, sonst verlängert jede weitere Abfrage die Sperre
  if (prev?.limitedAt && Date.now() - prev.limitedAt < 10 * 60_000) return;
  usage.set(acc.id, { ...prev, loading: true });
  scheduleRender();
  usage.set(acc.id, await fetchUsage(acc, prev));
  scheduleRender();
  const ok = Object.fromEntries([...usage].filter(([, s]) => s.data).map(([id, s]) => [id, { data: s.data, fetchedAt: s.fetchedAt }]));
  localStorage.setItem(USAGE_STORE, JSON.stringify(ok));
}

// ---------- Speichern / Laden ----------

let saveTimer = 0;
function scheduleSave() {
  clearTimeout(saveTimer);
  saveTimer = window.setTimeout(() => {
    const data = {
      sidebarHidden,
      sidebarWidth,
      active: active ? workspaces.indexOf(active) : 0,
      workspaces: workspaces.map<SavedWorkspace>((w) => ({
        customName: w.customName,
        pinned: w.pinned,
        accountId: w.accountId,
        cwd: wsCwd(w),
      })),
    };
    localStorage.setItem(STORE, JSON.stringify(data));
  }, 400);
}

async function boot() {
  await Promise.all([invoke("browser_close_all"), invoke("pty_kill_all")]).catch(() => {});
  const env = await invoke<{ wsl: WslInfo; gitBash: boolean; windowsHome: string }>("shell_env").catch(() => null);
  if (env) wsl = env.wsl;
  shellKind = wsl.ok ? "wsl" : env?.gitBash ? "gitbash" : "powershell";
  home = (shellKind === "wsl" ? wsl.home : env?.windowsHome) ?? "~";
  accounts = await invoke<Account[]>("list_accounts", { wslUncHome: wsl.uncHome, wslHome: wsl.home }).catch(() => []);
  if (!wsl.ok && !settings.wslHintDismissed) showWslHint();
  initTooltips();
  startUpdateChecks($(".update-bar"));

  let saved: { sidebarHidden?: boolean; sidebarWidth?: number; active?: number; workspaces?: SavedWorkspace[] } = {};
  try {
    saved = JSON.parse(localStorage.getItem(STORE) ?? "{}");
  } catch {}
  sidebarHidden = !!saved.sidebarHidden;
  sidebarWidth = saved.sidebarWidth ?? sidebarWidth;

  const list = saved.workspaces?.length
    ? saved.workspaces
    : [{ customName: null, accountId: accounts[0]?.id ?? "", cwd: startDir() }];
  for (const w of list) createWorkspace({ ...w, activate: false });
  activate(workspaces[Math.min(saved.active ?? 0, workspaces.length - 1)]);

  // Letzte Limits sofort zeigen und nur neu abfragen, wenn sie älter als eine Minute sind:
  // jedes Neuladen sofort abzufragen führt sonst schnell zu 429 (Zu viele Abfragen).
  try {
    for (const [id, st] of Object.entries(JSON.parse(localStorage.getItem(USAGE_STORE) ?? "{}") as Record<string, UsageState>)) usage.set(id, st);
  } catch {}
  for (const a of accounts) {
    const u = usage.get(a.id);
    if (!u?.fetchedAt || Date.now() - u.fetchedAt > 60_000) refreshUsage(a);
  }
  setInterval(() => accounts.forEach(refreshUsage), 3 * 60_000);
  setInterval(scheduleRender, 30_000);

  window.addEventListener("focus", () => {
    if (active) {
      active.activeTab.active.kind === "term" && active.activeTab.active.clearAttention();
      scheduleRender();
    }
    for (const a of accounts) {
      const u = usage.get(a.id);
      if (!u?.fetchedAt || Date.now() - u.fetchedAt > 60_000) refreshUsage(a);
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
