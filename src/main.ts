import "@xterm/xterm/css/xterm.css";
import "./styles.css";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
type ResizeDirection = Parameters<ReturnType<typeof getCurrentWindow>["startResizeDragging"]>[0];
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  isPermissionGranted,
  requestPermission,
  sendNotification,
} from "@tauri-apps/plugin-notification";
import { icons } from "./icons";
import { TermView } from "./terminal";
import { type Account, type UsageState, fetchUsage, renderUsageCard } from "./usage";

// ---------- Modell ----------

type PaneNode =
  | { kind: "term"; view: TermView }
  | { kind: "split"; dir: "row" | "col"; ratio: number; a: PaneNode; b: PaneNode };

interface Tab {
  id: number;
  root: PaneNode;
  active: TermView;
  el: HTMLDivElement;
}

interface Workspace {
  id: number;
  customName: string | null;
  accountId: string;
  tabs: Tab[];
  activeTab: Tab;
  unread: number;
  wasBusy: boolean;
  el: HTMLDivElement;
}

interface SavedWorkspace {
  customName: string | null;
  accountId: string;
  cwd: string;
}

const STORE = "wmux.state.v1";
const win = getCurrentWindow();

let accounts: Account[] = [];
const usage = new Map<string, UsageState>();
let home = "C:\\";
const workspaces: Workspace[] = [];
let active: Workspace | null = null;
let history: number[] = [];
let historyPos = -1;
let nextId = 1;
let sidebarHidden = false;
let sidebarWidth = 270;
let renaming: number | null = null;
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
      <button class="ib bell" data-act="bell" title="Zum nächsten ungelesenen Workspace">${icons.bell}<span class="badge"></span></button>
      <span class="plus-group">
        <button class="ib" data-act="new-ws" title="Neuer Workspace (Strg+Umschalt+N)">${icons.plus}</button>
        <button class="ib narrow" data-act="new-menu" title="Weitere Optionen">${icons.chevron}</button>
      </span>
      <button class="ib" data-act="back" title="Zurück">${icons.back}</button>
      <button class="ib" data-act="forward" title="Vor">${icons.forward}</button>
      <div class="grow" data-tauri-drag-region></div>
    </div>
    <div class="usage"></div>
    <div class="ws-list"></div>
    <div class="side-foot">
      <button class="ib" data-act="help" title="Tastenkürzel">${icons.help}</button>
      <button class="ib" data-act="refresh-usage" title="Limits aktualisieren">${icons.refresh}</button>
      <div class="grow"></div>
      <span class="foot-label">wmux</span>
    </div>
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
      <button class="ib add-tab" data-act="new-tab" title="Neuer Tab (Strg+Umschalt+T)">${icons.plus}</button>
      <div class="grow"></div>
      <button class="ib" data-act="new-tab" title="Neues Terminal (Strg+Umschalt+T)">${icons.terminal}</button>
      <button class="ib" data-act="split-right" title="Rechts teilen (Strg+Umschalt+D)">${icons.splitRight}</button>
      <button class="ib" data-act="split-down" title="Unten teilen (Strg+Umschalt+E)">${icons.splitDown}</button>
    </div>
    <div class="stage"></div>
  </main>
  <div class="menu hidden"></div>
  <div class="overlay hidden"></div>
`;

const $ = <T extends HTMLElement = HTMLElement>(sel: string) => app.querySelector<T>(sel)!;
const sidebar = $(".sidebar");
const usageEl = $(".usage");
const wsList = $(".ws-list");
const tabsEl = $(".tabs");
const stage = $(".stage");
const menu = $(".menu");
const overlay = $(".overlay");

// ---------- Hilfen ----------

const esc = (s: string) =>
  s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

function shortPath(p: string): string {
  let s = p.replace(/\//g, "\\");
  if (s.toLowerCase().startsWith(home.toLowerCase())) s = "~" + s.slice(home.length);
  const parts = s.split("\\").filter(Boolean);
  if (parts.length <= 3) return parts.join("/") || s;
  return ".../" + parts.slice(-3).join("/");
}

function leaf(p: string): string {
  const parts = p.replace(/\//g, "\\").split("\\").filter(Boolean);
  if (p.replace(/\\$/, "").toLowerCase() === home.toLowerCase()) return "~";
  return parts[parts.length - 1] ?? p;
}

function views(node: PaneNode): TermView[] {
  return node.kind === "term" ? [node.view] : [...views(node.a), ...views(node.b)];
}

function accountOf(ws: Workspace): Account | undefined {
  return accounts.find((a) => a.id === ws.accountId) ?? accounts[0];
}

function wsCwd(ws: Workspace): string {
  return ws.activeTab.active.cwd;
}

function wsName(ws: Workspace): string {
  if (ws.customName) return ws.customName;
  for (const v of [ws.activeTab.active, ...ws.tabs.flatMap((t) => views(t.root))]) {
    if (v.isClaude && v.title) return v.title;
  }
  return ws.activeTab.active.title || leaf(wsCwd(ws));
}

function tabName(tab: Tab): string {
  return tab.active.title || leaf(tab.active.cwd);
}

// ---------- Workspaces, Tabs, Panes ----------

function newView(ws: Workspace, cwd: string): TermView {
  const acc = accountOf(ws);
  const view: TermView = new TermView({
    cwd,
    configDir: acc && !acc.isDefault ? acc.configDir : null,
    isAppShortcut,
    onChange: () => {
      const busy = ws.tabs.some((t) => views(t.root).some((v) => v.busy));
      if (ws.wasBusy && !busy && (ws !== active || !document.hasFocus())) ws.unread++;
      ws.wasBusy = busy;
      scheduleRender();
      scheduleSave();
    },
    onNotify: (title, body) => notify(ws, title, body),
    onExit: () => closeView(ws, view),
    onFocus: () => {
      const tab = ws.tabs.find((t) => views(t.root).includes(view));
      if (tab && tab.active !== view) {
        tab.active = view;
        markActivePane(tab);
        scheduleRender();
      }
    },
  });
  return view;
}

function newTab(ws: Workspace, cwd: string): Tab {
  const el = document.createElement("div");
  el.className = "tab-stage";
  const tab: Tab = { id: nextId++, root: null!, active: null!, el };
  const view = newView(ws, cwd);
  tab.root = { kind: "term", view };
  tab.active = view;
  ws.el.appendChild(el);
  layoutTab(tab);
  return tab;
}

function createWorkspace(opts: { cwd?: string; accountId?: string; customName?: string | null; activate?: boolean }) {
  const el = document.createElement("div");
  el.className = "ws-stage";
  stage.appendChild(el);
  const ws: Workspace = {
    id: nextId++,
    customName: opts.customName ?? null,
    accountId: opts.accountId ?? active?.accountId ?? accounts[0]?.id ?? "",
    tabs: [],
    activeTab: null!,
    unread: 0,
    wasBusy: false,
    el,
  };
  const tab = newTab(ws, opts.cwd ?? home);
  ws.tabs.push(tab);
  ws.activeTab = tab;
  workspaces.push(ws);
  if (opts.activate !== false) activate(ws);
  scheduleSave();
  return ws;
}

function activate(ws: Workspace, fromHistory = false) {
  if (!fromHistory && active !== ws) {
    history = history.slice(0, historyPos + 1).filter((id) => id !== ws.id);
    history.push(ws.id);
    historyPos = history.length - 1;
  }
  active = ws;
  ws.unread = 0;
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
    if (node.kind === "term") return node.view.el;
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
        const r =
          node.dir === "row" ? (ev.clientX - rect.left) / rect.width : (ev.clientY - rect.top) / rect.height;
        node.ratio = Math.min(0.85, Math.max(0.15, r));
        a.style.flex = `${node.ratio} 1 0`;
        b.style.flex = `${1 - node.ratio} 1 0`;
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
  markActivePane(tab);
}

function markActivePane(tab: Tab) {
  const all = views(tab.root);
  for (const v of all) v.el.classList.toggle("dim", all.length > 1 && v !== tab.active);
}

function split(dir: "row" | "col") {
  const ws = active;
  if (!ws) return;
  const tab = ws.activeTab;
  const target = tab.active;
  const view = newView(ws, target.cwd);
  const replace = (node: PaneNode): PaneNode => {
    if (node.kind === "term")
      return node.view === target
        ? { kind: "split", dir, ratio: 0.5, a: node, b: { kind: "term", view } }
        : node;
    return { ...node, a: replace(node.a), b: replace(node.b) };
  };
  tab.root = replace(tab.root);
  tab.active = view;
  layoutTab(tab);
  showTab(ws, tab);
}

function closeView(ws: Workspace, view: TermView) {
  const tab = ws.tabs.find((t) => views(t.root).includes(view));
  if (!tab) return;
  view.dispose();
  if (tab.root.kind === "term") return closeTab(ws, tab, true);
  const remove = (node: PaneNode): PaneNode => {
    if (node.kind === "term") return node;
    if (node.a.kind === "term" && node.a.view === view) return node.b;
    if (node.b.kind === "term" && node.b.view === view) return node.a;
    return { ...node, a: remove(node.a), b: remove(node.b) };
  };
  tab.root = remove(tab.root);
  tab.active = views(tab.root)[0];
  layoutTab(tab);
  if (ws === active && ws.activeTab === tab) showTab(ws, tab);
  scheduleRender();
}

function closeTab(ws: Workspace, tab: Tab, alreadyDisposed = false) {
  if (!alreadyDisposed) for (const v of views(tab.root)) v.dispose();
  const idx = ws.tabs.indexOf(tab);
  ws.tabs.splice(idx, 1);
  tab.el.remove();
  if (ws.tabs.length === 0) return removeWorkspace(ws);
  if (ws.activeTab === tab) showTab(ws, ws.tabs[Math.min(idx, ws.tabs.length - 1)]);
  scheduleRender();
}

function closeWorkspace(ws: Workspace) {
  const all = ws.tabs.flatMap((t) => views(t.root));
  if (all.some((v) => v.isClaude) && !confirm(`„${wsName(ws)}“ schließen? Claude läuft dort noch.`)) return;
  for (const v of all) v.dispose();
  removeWorkspace(ws);
}

function removeWorkspace(ws: Workspace) {
  const idx = workspaces.indexOf(ws);
  if (idx < 0) return;
  workspaces.splice(idx, 1);
  ws.el.remove();
  history = history.filter((id) => id !== ws.id);
  historyPos = Math.min(historyPos, history.length - 1);
  if (workspaces.length === 0) {
    active = null;
    createWorkspace({ cwd: home });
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

// ---------- Benachrichtigungen ----------

function notify(ws: Workspace, title: string | null, body: string | null) {
  const focused = document.hasFocus();
  if (ws === active && focused) return;
  ws.unread++;
  scheduleRender();
  if (!focused && notifyAllowed) {
    sendNotification({ title: title || wsName(ws), body: body || "Claude wartet auf dich" });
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

  // Limits
  usageEl.innerHTML = accounts.map((a) => renderUsageCard(a, usage.get(a.id))).join("");

  // Workspace-Liste
  const multi = accounts.length > 1;
  wsList.innerHTML = workspaces
    .map((ws) => {
      const busy = ws.tabs.some((t) => views(t.root).some((v) => v.busy));
      const dot = busy ? `<span class="dot busy"></span>` : ws.unread ? `<span class="dot unread"></span>` : "";
      const acc = accountOf(ws);
      const label =
        renaming === ws.id
          ? `<input class="rename" value="${esc(wsName(ws))}" />`
          : `<span class="ws-name">${esc(wsName(ws))}</span>`;
      return `<div class="ws-item${ws === active ? " active" : ""}" data-ws="${ws.id}">
        <div class="ws-line">${dot}${label}
          ${multi && acc ? `<span class="acc">${esc(acc.name.replace("Claude ", "c"))}</span>` : ""}
          <button class="ws-close" data-close-ws="${ws.id}" title="Schließen">${icons.close}</button>
        </div>
        ${shortPath(wsCwd(ws)) !== wsName(ws) ? `<div class="ws-path">${esc(shortPath(wsCwd(ws)))}</div>` : ""}
      </div>`;
    })
    .join("");
  const input = wsList.querySelector<HTMLInputElement>("input.rename");
  if (input && document.activeElement !== input) {
    input.focus();
    input.select();
  }

  const unread = workspaces.reduce((n, w) => n + (w.unread ? 1 : 0), 0);
  const badge = $(".bell .badge");
  badge.textContent = unread ? String(unread) : "";
  badge.classList.toggle("on", unread > 0);
  $<HTMLButtonElement>('[data-act="back"]').disabled = historyPos <= 0;
  $<HTMLButtonElement>('[data-act="forward"]').disabled = historyPos >= history.length - 1;

  if (!active) return;
  $(".ws-title").textContent = wsName(active);
  document.title = `${wsName(active)} – wmux`;

  tabsEl.innerHTML = active.tabs
    .map((t) => {
      const v = t.active;
      const ico = v.isClaude ? `<span class="claude-ico${v.busy ? " spin" : ""}">✳</span>` : `<span class="term-ico">${icons.terminal}</span>`;
      const n = views(t.root).length;
      return `<div class="tab${t === active!.activeTab ? " active" : ""}" data-tab="${t.id}" title="${esc(tabName(t))}">
        ${ico}<span class="tab-name">${esc(tabName(t))}</span>${n > 1 ? `<span class="panes">${n}</span>` : ""}
        <button class="tab-close" data-close-tab="${t.id}">${icons.close}</button>
      </div>`;
    })
    .join("");
}

// ---------- Interaktion ----------

function startRename(ws: Workspace) {
  renaming = ws.id;
  if (sidebarHidden) {
    sidebarHidden = false;
  }
  scheduleRender();
}

function finishRename(value: string | null) {
  const ws = workspaces.find((w) => w.id === renaming);
  renaming = null;
  if (ws && value !== null) {
    const v = value.trim();
    ws.customName = v ? v : null;
    scheduleSave();
  }
  scheduleRender();
  active?.activeTab.active.focus();
}

wsList.addEventListener("focusout", (e) => {
  const t = e.target as HTMLElement;
  if (t.matches("input.rename")) finishRename((t as HTMLInputElement).value);
});
wsList.addEventListener("keydown", (e) => {
  const t = e.target as HTMLInputElement;
  if (!t.matches("input.rename")) return;
  if (e.key === "Enter") t.blur();
  if (e.key === "Escape") {
    renaming = null;
    finishRename(null);
  }
});

wsList.addEventListener("click", (e) => {
  const t = e.target as HTMLElement;
  const close = t.closest<HTMLElement>("[data-close-ws]");
  if (close) {
    const ws = workspaces.find((w) => w.id === Number(close.dataset.closeWs));
    if (ws) closeWorkspace(ws);
    return;
  }
  if (t.matches("input")) return;
  const item = t.closest<HTMLElement>("[data-ws]");
  const ws = item && workspaces.find((w) => w.id === Number(item.dataset.ws));
  if (ws) activate(ws);
});
wsList.addEventListener("dblclick", (e) => {
  const item = (e.target as HTMLElement).closest<HTMLElement>("[data-ws]");
  const ws = item && workspaces.find((w) => w.id === Number(item.dataset.ws));
  if (ws) startRename(ws);
});
wsList.addEventListener("auxclick", (e) => {
  if (e.button !== 1) return;
  const item = (e.target as HTMLElement).closest<HTMLElement>("[data-ws]");
  const ws = item && workspaces.find((w) => w.id === Number(item.dataset.ws));
  if (ws) closeWorkspace(ws);
});
$(".ws-title").addEventListener("dblclick", (e) => {
  e.stopPropagation();
  if (active) startRename(active);
});

tabsEl.addEventListener("click", (e) => {
  if (!active) return;
  const t = e.target as HTMLElement;
  const close = t.closest<HTMLElement>("[data-close-tab]");
  const id = Number((close ?? t.closest<HTMLElement>("[data-tab]"))?.dataset[close ? "closeTab" : "tab"]);
  const tab = active.tabs.find((x) => x.id === id);
  if (!tab) return;
  if (close) closeTab(active, tab);
  else showTab(active, tab);
});
tabsEl.addEventListener("auxclick", (e) => {
  if (e.button !== 1 || !active) return;
  const id = Number((e.target as HTMLElement).closest<HTMLElement>("[data-tab]")?.dataset.tab);
  const tab = active.tabs.find((x) => x.id === id);
  if (tab) closeTab(active, tab);
});

usageEl.addEventListener("click", (e) => {
  const id = (e.target as HTMLElement).closest<HTMLElement>("[data-acc]")?.dataset.acc;
  const acc = accounts.find((a) => a.id === id);
  if (acc) refreshUsage(acc);
});

function openMenu(anchor: HTMLElement) {
  const r = anchor.getBoundingClientRect();
  const items = [
    ...accounts.map(
      (a) => `<button data-menu="ws:${esc(a.id)}">Neuer Workspace · ${esc(a.name)}${a.subscription ? ` <span class="muted">${esc(a.subscription)}</span>` : ""}</button>`,
    ),
    `<div class="sep"></div>`,
    `<button data-menu="folder">Ordner öffnen…</button>`,
    `<button data-menu="tab">Neuer Tab</button>`,
  ];
  menu.innerHTML = items.join("");
  menu.style.left = `${r.left}px`;
  menu.style.top = `${r.bottom + 4}px`;
  menu.classList.remove("hidden");
}

menu.addEventListener("click", async (e) => {
  const cmd = (e.target as HTMLElement).closest<HTMLElement>("[data-menu]")?.dataset.menu;
  menu.classList.add("hidden");
  if (!cmd) return;
  if (cmd.startsWith("ws:")) createWorkspace({ cwd: home, accountId: cmd.slice(3) });
  else if (cmd === "tab") action("new-tab");
  else if (cmd === "folder") pickFolder();
});

async function pickFolder() {
  const dir = await openDialog({ directory: true, multiple: false, title: "Ordner für den Workspace" });
  if (typeof dir === "string") createWorkspace({ cwd: dir });
}

document.addEventListener("pointerdown", (e) => {
  if (!menu.classList.contains("hidden") && !menu.contains(e.target as Node)) menu.classList.add("hidden");
});

overlay.addEventListener("click", () => overlay.classList.add("hidden"));

function showHelp() {
  const rows: [string, string][] = [
    ["Strg+Umschalt+N", "Neuer Workspace"],
    ["Strg+Umschalt+O", "Workspace aus Ordner"],
    ["Strg+Umschalt+T", "Neuer Tab"],
    ["Strg+Umschalt+D", "Rechts teilen"],
    ["Strg+Umschalt+E", "Unten teilen"],
    ["Strg+Umschalt+W", "Bereich / Tab schließen"],
    ["Strg+Tab", "Nächster Tab"],
    ["Strg+1 … 9", "Workspace wechseln"],
    ["Strg+Umschalt+↑ / ↓", "Vorheriger / nächster Workspace"],
    ["Strg+Umschalt+R", "Workspace umbenennen"],
    ["Strg+Umschalt+B", "Seitenleiste ein/aus"],
    ["Strg+Umschalt+C / V", "Kopieren / Einfügen"],
    ["Rechtsklick", "Kopieren (mit Auswahl) / Einfügen"],
    ["Umschalt+Enter", "Neue Zeile in Claude"],
  ];
  overlay.innerHTML = `<div class="help"><h2>Tastenkürzel</h2>${rows
    .map(([k, d]) => `<div class="row"><kbd>${k}</kbd><span>${d}</span></div>`)
    .join("")}<p class="muted">Doppelklick auf einen Workspace benennt ihn um, Mittelklick schließt.</p></div>`;
  overlay.classList.remove("hidden");
}

function action(act: string, el?: HTMLElement) {
  switch (act) {
    case "toggle-sidebar":
      sidebarHidden = !sidebarHidden;
      scheduleRender();
      scheduleSave();
      break;
    case "bell": {
      const ws = workspaces.find((w) => w.unread);
      if (ws) activate(ws);
      break;
    }
    case "new-ws":
      createWorkspace({ cwd: active ? wsCwd(active) : home });
      break;
    case "new-menu":
      if (el) openMenu(el);
      break;
    case "back":
      if (historyPos > 0) {
        historyPos--;
        const ws = workspaces.find((w) => w.id === history[historyPos]);
        if (ws) activate(ws, true);
      }
      break;
    case "forward":
      if (historyPos < history.length - 1) {
        historyPos++;
        const ws = workspaces.find((w) => w.id === history[historyPos]);
        if (ws) activate(ws, true);
      }
      break;
    case "new-tab":
      if (active) {
        const tab = newTab(active, wsCwd(active));
        active.tabs.push(tab);
        showTab(active, tab);
      }
      break;
    case "split-right":
      split("row");
      break;
    case "split-down":
      split("col");
      break;
    case "help":
      showHelp();
      break;
    case "refresh-usage":
      accounts.forEach(refreshUsage);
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

// Fensterränder zum Größe ändern
app.querySelectorAll<HTMLElement>(".resize").forEach((h) =>
  h.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || app.classList.contains("maximized")) return;
    e.preventDefault();
    win.startResizeDragging(h.dataset.dir as ResizeDirection);
  }),
);

// Breite der Seitenleiste ziehen
$(".side-resize").addEventListener("pointerdown", (e) => {
  const h = e.currentTarget as HTMLElement;
  h.setPointerCapture(e.pointerId);
  const move = (ev: PointerEvent) => {
    sidebarWidth = Math.min(480, Math.max(200, ev.clientX - sidebar.getBoundingClientRect().left));
    sidebar.style.width = `${sidebarWidth}px`;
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
      d: () => action("split-right"),
      e: () => action("split-down"),
      w: () => closeActivePane(),
      b: () => action("toggle-sidebar"),
      r: () => active && startRename(active),
      arrowup: () => cycleWorkspace(-1),
      arrowdown: () => cycleWorkspace(1),
      tab: () => cycleTab(-1),
    };
    return map[k] ?? null;
  }
  if (k === "tab") return () => cycleTab(1);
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
      overlay.classList.add("hidden");
      return;
    }
    if ((e.target as HTMLElement).matches?.("input.rename")) return;
    const fn = shortcutFor(e);
    if (fn) {
      e.preventDefault();
      e.stopPropagation();
      fn();
    }
  },
  true,
);

// ---------- Limits ----------

async function refreshUsage(acc: Account) {
  const prev = usage.get(acc.id);
  usage.set(acc.id, { ...prev, loading: true });
  scheduleRender();
  usage.set(acc.id, await fetchUsage(acc, prev));
  scheduleRender();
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
        accountId: w.accountId,
        cwd: wsCwd(w),
      })),
    };
    localStorage.setItem(STORE, JSON.stringify(data));
  }, 400);
}

async function boot() {
  [home, accounts] = await Promise.all([
    invoke<string>("home_dir").catch(() => "C:\\"),
    invoke<Account[]>("list_accounts").catch(() => []),
  ]);

  let saved: { sidebarHidden?: boolean; sidebarWidth?: number; active?: number; workspaces?: SavedWorkspace[] } = {};
  try {
    saved = JSON.parse(localStorage.getItem(STORE) ?? "{}");
  } catch {}
  sidebarHidden = !!saved.sidebarHidden;
  sidebarWidth = saved.sidebarWidth ?? sidebarWidth;

  const list = saved.workspaces?.length ? saved.workspaces : [{ customName: null, accountId: accounts[0]?.id ?? "", cwd: home }];
  for (const w of list) createWorkspace({ ...w, activate: false });
  activate(workspaces[Math.min(saved.active ?? 0, workspaces.length - 1)]);

  accounts.forEach(refreshUsage);
  setInterval(() => accounts.forEach(refreshUsage), 3 * 60_000);
  setInterval(scheduleRender, 30_000);

  window.addEventListener("focus", () => {
    if (active) {
      active.unread = 0;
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
  };
  win.onResized(syncMax);
  syncMax();

  notifyAllowed = await isPermissionGranted().catch(() => false);
  if (!notifyAllowed) notifyAllowed = (await requestPermission().catch(() => "denied")) === "granted";
}

boot();
