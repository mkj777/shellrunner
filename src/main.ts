import "@xterm/xterm/css/xterm.css";
import "./styles.css";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { BrowserView, syncBrowsers } from "./browser";
import { ask, closeDialog, dialogOpen, initDialogs, isMac, refreshDialog, type SetupStatus, showAddAccount, showError, showSettings, showSetup, when } from "./dialogs";
import { call, connect, type Node, type Pane, panes, PROTOCOL, type State, type Workspace } from "./host";
import { icons } from "./icons";
import { type MenuEntry, closeMenu, menuOpen, openMenu } from "./menu";
import { migrate } from "./migrate";
import { saveSettings, settings } from "./settings";
import { TermView } from "./terminal";
import { initTooltips } from "./tooltip";
import { startUpdateChecks } from "./update";
import { renderLimits } from "./usage";

type ResizeDirection = Parameters<ReturnType<typeof getCurrentWindow>["startResizeDragging"]>[0];
type View = TermView | BrowserView | NoteView;

interface Group {
  el: HTMLDivElement;
  tabs: HTMLDivElement;
  body: HTMLDivElement;
  html: string;
}

/** Stands where another computer shows a browser. */
interface NoteView {
  kind: "note";
  el: HTMLDivElement;
  mount(): void;
  focus(): void;
  dispose(): void;
}

const UI = "shellrunner.ui.v1";
const SKIPPED = "shellrunner.setup.skipped";
const win = getCurrentWindow();

let state: State | null = null;
let activeId = "";
let sidebarHidden = false;
let sidebarWidth = 270;
let notifyAllowed = false;
let dragging = false;
let renaming: { kind: "ws" | "tab"; id: string; value: string } | null = null;
let wanted: { tab?: string; workspace?: string } | null = null;
let shownFocus = "";
let reportedFocus: string | null | undefined;
let starting = true;

const focusedPanes: Record<string, string> = {};
const views = new Map<string, View>();
const groups = new Map<string, Group>();
const stages = new Map<string, { el: HTMLDivElement; shape: string }>();
const messages = new Map<string, { from: string; text: string; hint: string }[]>();
const browserUrls = new Map<string, string>();
/** The tab shown per pane of another computer, which this window picks for itself. */
const shownThere = new Map<string, string>();

try {
  const saved = JSON.parse(localStorage.getItem(UI) ?? "{}");
  sidebarHidden = !!saved.sidebarHidden;
  sidebarWidth = saved.sidebarWidth ?? sidebarWidth;
  activeId = saved.active ?? "";
  Object.assign(focusedPanes, saved.focused);
} catch {}

function saveUi() {
  localStorage.setItem(UI, JSON.stringify({ sidebarHidden, sidebarWidth, active: activeId, focused: focusedPanes }));
}

const app = document.getElementById("app")!;
app.classList.toggle("mac", isMac);
app.innerHTML = `
  <div class="resize n" data-dir="North"></div><div class="resize s" data-dir="South"></div>
  <div class="resize e" data-dir="East"></div><div class="resize w" data-dir="West"></div>
  <div class="resize nw" data-dir="NorthWest"></div><div class="resize ne" data-dir="NorthEast"></div>
  <div class="resize sw" data-dir="SouthWest"></div><div class="resize se" data-dir="SouthEast"></div>
  <aside class="sidebar">
    <div class="side-top" data-tauri-drag-region>
      <button class="ib" data-act="toggle-sidebar" title="Sidebar">${icons.sidebar}</button>
      <span class="plus-group">
        <button class="ib" data-act="new-ws" title="New workspace">${icons.plus}</button>
        <button class="ib narrow" data-act="new-menu" title="More options">${icons.chevron}</button>
      </span>
      <div class="grow" data-tauri-drag-region></div>
      <button class="ib" data-act="settings" title="Settings">${icons.settings}</button>
    </div>
    <div class="usage"></div>
    <div class="ws-list"></div>
    <div class="detached"></div>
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
const detachedEl = $(".detached");
const stage = $(".stage");

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

const rendered = new WeakMap<HTMLElement, string>();
function setHtml(el: HTMLElement, value: string) {
  if (rendered.get(el) === value) return;
  rendered.set(el, value);
  el.innerHTML = value;
}

const activeWs = (): Workspace | undefined => state?.workspaces.find((w) => w.id === activeId);
const findWs = (id?: string) => state?.workspaces.find((w) => w.id === id);
const peerOf = (id?: string) => state?.peers.find((p) => p.id === id);
const ownWorkspaces = () => state?.workspaces.filter((w) => !w.peer) ?? [];

/** The state as drawn: other computers' workspaces behind the own ones. */
function adopt(next: State): State {
  const there = next.peers.flatMap((p) => p.workspaces.map((w) => ({ ...w, peer: p.id, pinned: false })));
  for (const ws of there)
    for (const pane of panes(ws.root)) {
      const shown = shownThere.get(pane.id);
      if (shown && pane.tabs.includes(shown)) pane.active = shown;
    }
  return { ...next, workspaces: [...next.workspaces, ...there] };
}

function focusedPane(ws: Workspace): Pane {
  const all = panes(ws.root);
  return all.find((p) => p.id === focusedPanes[ws.id]) ?? all[0];
}

function focusedTab(): string | null {
  const ws = activeWs();
  return ws ? focusedPane(ws).active : null;
}

function placeOf(tab: string): { ws: Workspace; pane: Pane } | undefined {
  for (const ws of state?.workspaces ?? []) {
    const pane = panes(ws.root).find((p) => p.tabs.includes(tab));
    if (pane) return { ws, pane };
  }
}

async function request<T = any>(method: string, params: object = {}): Promise<T | undefined> {
  try {
    return await call<T>(method, params);
  } catch (e) {
    showError(String(e));
  }
}

/** Closes something, asking first if an agent runs there. */
async function close(method: "tab.close" | "workspace.close", params: object, what: string) {
  try {
    await call(method, params);
  } catch (e) {
    if (!String(e).startsWith("agent_running")) return showError(String(e));
    if (await ask(`Close ${what}?`, "An agent is still running there. Closing ends it.", "Close")) await request(method, { ...params, force: true });
  }
}

const closeTab = (tab: string) => close("tab.close", { tab }, `"${state?.tabs[tab]?.label ?? "tab"}"`);
const closeWorkspace = (ws: Workspace) => close("workspace.close", { workspace: ws.id }, `"${ws.name}"`);

function activate(id: string) {
  if (activeId !== id) closeMenu();
  activeId = id;
  shownFocus = "";
  saveUi();
  render();
}

function reveal(made?: { tab?: string; workspace?: string }) {
  if (!made) return;
  wanted = made;
  applyWanted();
  render();
}

function applyWanted() {
  if (!wanted || !state) return;
  const place = wanted.tab ? placeOf(wanted.tab) : undefined;
  const ws = place?.ws ?? findWs(wanted.workspace);
  if (!ws || (wanted.tab && !place)) return;
  activeId = ws.id;
  if (place) focusedPanes[ws.id] = place.pane.id;
  if (place && wanted.tab && ws.peer) {
    shownThere.set(place.pane.id, wanted.tab);
    place.pane.active = wanted.tab;
  }
  wanted = null;
  shownFocus = "";
  saveUi();
}

async function newWorkspace(params: { cwd?: string; account?: string } = {}) {
  const account = params.account ?? (activeWs()?.peer ? undefined : activeWs()?.account);
  reveal(await request("workspace.create", { ...params, account: account || undefined }));
}

async function newTab(ws: Workspace, pane: Pane, kind: "term" | "browser" = "term") {
  reveal(await request("tab.new", { workspace: ws.id, pane: pane.id, kind }));
}

async function split(dir: "row" | "col", tab = focusedTab()) {
  if (tab) reveal(await request("tab.split", { tab, dir }));
}

function selectTab(ws: Workspace, pane: Pane, tab: string) {
  focusedPanes[ws.id] = pane.id;
  shownFocus = "";
  saveUi();
  if (pane.active === tab) return render();
  pane.active = tab;
  if (ws.peer) shownThere.set(pane.id, tab);
  render();
  if (!ws.peer) request("tab.select", { tab });
}

function reportFocus() {
  const tab = document.hasFocus() && !dialogOpen() ? focusedTab() : null;
  const waiting = !!tab && !!state?.tabs[tab]?.waiting;
  if (tab === reportedFocus && !waiting) return;
  reportedFocus = tab;
  call("focus", { tab }).catch(() => (reportedFocus = undefined));
}

function viewFor(tab: string): View {
  const existing = views.get(tab);
  if (existing) return existing;
  const t = state!.tabs[tab];
  let view: View;
  if (t.kind === "browser" && t.peer) {
    const el = document.createElement("div");
    el.className = "pane note";
    el.textContent = `This browser tab is on ${peerOf(t.peer)?.name ?? "the other computer"}: ${t.url}`;
    view = { kind: "note", el, mount() {}, focus() {}, dispose: () => el.remove() };
  } else if (t.kind === "browser") {
    browserUrls.set(tab, t.url);
    const browser: BrowserView = new BrowserView({
      url: t.url,
      onChange: () => {
        call("tab.url", { tab, url: browser.url, title: browser.title }).catch(() => {});
      },
      onFocus: () => focusView(tab),
      onClose: () => closeTab(tab),
    });
    view = browser;
  } else {
    const term: TermView = new TermView({
      tab,
      windows: !state!.home.startsWith("/"),
      conpty: peerOf(t.peer)?.windows ?? !state!.home.startsWith("/"),
      fixedSize: t.peer ? () => state?.tabs[tab]?.size ?? null : undefined,
      fontSize: settings.fontSize,
      isAppShortcut: (e) => shortcutFor(e) !== null,
      onFocus: () => focusView(tab),
      onLink: async (url) => (t.peer ? void openUrl(url) : reveal(await request("tab.link", { tab, url }))),
      onContextMenu: (v) => termMenu(v),
    });
    for (const m of messages.get(tab) ?? []) term.showMessage(m.from, m.text, m.hint);
    view = term;
  }
  views.set(tab, view);
  return view;
}

function focusView(tab: string) {
  const place = placeOf(tab);
  if (!place || focusedPanes[place.ws.id] === place.pane.id) return reportFocus();
  focusedPanes[place.ws.id] = place.pane.id;
  shownFocus = `${place.ws.id}/${tab}`;
  saveUi();
  render();
}

function makeGroup(ws: string, id: string): Group {
  const el = document.createElement("div");
  el.className = "group";
  el.dataset.pane = id;
  el.innerHTML = `
    <div class="tabbar">
      <div class="tabs"></div>
      <div class="grow"></div>
      <button class="ib sm" data-new="term" title="New terminal">${icons.terminal}</button>
      <button class="ib sm" data-new="browser" title="Open browser">${icons.globe}</button>
      <button class="ib sm" data-new="row" title="Split right">${icons.splitRight}</button>
      <button class="ib sm" data-new="col" title="Split down">${icons.splitDown}</button>
    </div>
    <div class="group-body"></div>`;
  const group: Group = { el, tabs: el.querySelector(".tabs")!, body: el.querySelector(".group-body")!, html: "" };

  const here = () => {
    const w = findWs(ws);
    const pane = w && panes(w.root).find((p) => p.id === id);
    return w && pane ? { w, pane } : null;
  };
  const tabOf = (e: Event) => (e.target as HTMLElement).closest<HTMLElement>("[data-tab-id]")?.dataset.tabId;
  el.addEventListener("pointerdown", () => {
    if (focusedPanes[ws] === id) return;
    focusedPanes[ws] = id;
    saveUi();
    requestRender();
  });
  el.addEventListener("click", (e) => {
    const t = e.target as HTMLElement;
    const at = here();
    if (!at || t.matches("input")) return;
    const act = t.closest<HTMLElement>("[data-new]")?.dataset.new;
    if (act === "term" || act === "browser") return void newTab(at.w, at.pane, act);
    if (act === "row" || act === "col") return void split(act, at.pane.active);
    const tab = tabOf(e);
    if (!tab) return;
    if (t.closest("[data-close-tab]")) closeTab(tab);
    else selectTab(at.w, at.pane, tab);
  });
  group.tabs.addEventListener("dblclick", (e) => {
    const tab = tabOf(e);
    if (tab) startRename("tab", tab);
  });
  group.tabs.addEventListener("auxclick", (e) => {
    const tab = tabOf(e);
    if (e.button === 1 && tab) closeTab(tab);
  });
  el.querySelector(".tabbar")!.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    const tab = tabOf(e);
    if (tab) tabMenu(tab);
  });
  wireRename(group.tabs);
  return group;
}

const shapeOf = (n: Node): string => (n.type === "pane" ? n.id : `${n.id}:${n.dir}(${shapeOf(n.a)},${shapeOf(n.b)})`);

function setRatio(box: HTMLElement, ratio: number) {
  (box.firstElementChild as HTMLElement).style.flex = `${ratio} 1 0`;
  (box.lastElementChild as HTMLElement).style.flex = `${1 - ratio} 1 0`;
}

function divider(ws: string, id: string, dir: "row" | "col", box: HTMLElement): HTMLElement {
  const div = document.createElement("div");
  div.className = "divider";
  div.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    div.setPointerCapture(e.pointerId);
    dragging = true;
    const rect = box.getBoundingClientRect();
    let ratio: number | null = null;
    const move = (ev: PointerEvent) => {
      const r = dir === "row" ? (ev.clientX - rect.left) / rect.width : (ev.clientY - rect.top) / rect.height;
      ratio = Math.min(0.85, Math.max(0.15, r));
      setRatio(box, ratio);
      syncBrowsers();
    };
    const up = () => {
      dragging = false;
      div.removeEventListener("pointermove", move);
      div.removeEventListener("pointerup", up);
      if (ratio !== null) request("split.ratio", { workspace: ws, split: id, ratio });
    };
    div.addEventListener("pointermove", move);
    div.addEventListener("pointerup", up);
  });
  return div;
}

function buildNode(ws: string, node: Node): HTMLElement {
  if (node.type === "pane") {
    let group = groups.get(node.id);
    if (!group) groups.set(node.id, (group = makeGroup(ws, node.id)));
    return group.el;
  }
  const box = document.createElement("div");
  box.className = `split ${node.dir}`;
  box.dataset.split = node.id;
  box.append(buildNode(ws, node.a), divider(ws, node.id, node.dir, box), buildNode(ws, node.b));
  return box;
}

function applyRatios(root: HTMLElement, node: Node) {
  if (node.type === "pane" || dragging) return;
  const box = root.dataset.split === node.id ? root : root.querySelector<HTMLElement>(`[data-split="${node.id}"]`);
  if (box) setRatio(box, node.ratio);
  applyRatios(root, node.a);
  applyRatios(root, node.b);
}

function renderStages(s: State) {
  for (const [id, st] of stages)
    if (!s.workspaces.some((w) => w.id === id)) {
      st.el.remove();
      stages.delete(id);
    }
  for (const ws of s.workspaces) {
    let st = stages.get(ws.id);
    if (!st) {
      const el = document.createElement("div");
      el.className = "ws-stage";
      el.dataset.stage = ws.id;
      stage.appendChild(el);
      stages.set(ws.id, (st = { el, shape: "" }));
    }
    const shape = shapeOf(ws.root);
    st.el.classList.toggle("foreign", !!ws.peer);
    if (st.shape !== shape) {
      st.shape = shape;
      const root = buildNode(ws.id, ws.root);
      root.style.flex = "1 1 0";
      st.el.replaceChildren(root);
    }
    applyRatios(st.el.firstElementChild as HTMLElement, ws.root);
    st.el.classList.toggle("visible", ws.id === activeId);
  }
}

function tabHtml(s: State, id: string, active: boolean): string {
  const t = s.tabs[id];
  const ico =
    t.kind === "browser"
      ? `<span class="term-ico">${icons.globe}</span>`
      : t.agent
        ? `<span class="claude-ico${t.busy ? " spin" : ""}">✳</span>`
        : `<span class="term-ico">${icons.terminal}</span>`;
  const label =
    renaming?.kind === "tab" && renaming.id === id ? `<input class="input rename" value="${esc(renaming.value)}" />` : `<span class="tab-name">${esc(t.label)}</span>`;
  return `<div class="tab${active ? " active" : ""}${t.busy ? " busy" : ""}" data-tab-id="${esc(id)}" title="${esc(t.label)}">
    ${ico}${label}${t.waiting ? `<span class="dot unread" title="Waiting for you"></span>` : ""}
    <button class="xb tab-close" data-close-tab aria-label="Close ${esc(t.label)}">${icons.close}</button>
  </div>`;
}

function renderPanes(s: State) {
  const placed = new Set<string>();
  const alive = new Set<string>();
  for (const ws of s.workspaces) {
    const all = panes(ws.root);
    const focused = focusedPane(ws);
    for (const pane of all) {
      const group = groups.get(pane.id)!;
      alive.add(pane.id);
      pane.tabs.forEach((t) => placed.add(t));
      const unfocused = all.length > 1 && pane !== focused;
      group.el.classList.toggle("unfocused", unfocused);
      if (ws.id === activeId) viewFor(pane.active);
      for (const tab of pane.tabs) {
        const view = views.get(tab);
        if (!view) continue;
        if (view.kind === "term" && s.tabs[tab].peer) view.scheduleFit();
        if (view.el.parentElement !== group.body) group.body.append(view.el);
        view.el.classList.toggle("visible", tab === pane.active);
        view.el.classList.toggle("dim", unfocused && view.kind === "term");
        view.el.classList.toggle("focused", all.length > 1 && !unfocused);
      }
      const markup = pane.tabs.map((t) => tabHtml(s, t, t === pane.active)).join("");
      if (group.html !== markup) {
        group.html = markup;
        group.tabs.innerHTML = markup;
      }
      focusRenameInput(group.tabs);
      if (ws.id === activeId) views.get(pane.active)?.mount();
    }
  }
  for (const id of groups.keys()) if (!alive.has(id)) groups.delete(id);
  for (const [tab, view] of views)
    if (!placed.has(tab)) {
      view.dispose();
      views.delete(tab);
      browserUrls.delete(tab);
    }
  for (const tab of messages.keys()) if (!s.tabs[tab]) messages.delete(tab);
  for (const [tab, view] of views) {
    const url = s.tabs[tab]?.url;
    if (view.kind !== "browser" || !url || browserUrls.get(tab) === url) continue;
    browserUrls.set(tab, url);
    if (view.url !== url) view.navigate(url);
  }
}

function wsItem(ws: Workspace): string {
  const label =
    renaming?.kind === "ws" && renaming.id === ws.id ? `<input class="input rename" value="${esc(renaming.value)}" />` : `<span class="ws-name">${esc(ws.name)}</span>`;
  return `<div class="ws-item${ws.id === activeId ? " active" : ""}${ws.pinned ? " pinned" : ""}" data-ws="${esc(ws.id)}">
      <div class="ws-line">${ws.busy ? `<span class="dot busy" title="Working"></span>` : ""}${label}
        ${ws.pinned ? `<span class="pin" title="Pinned">${icons.pin}</span>` : ""}
        ${ws.waiting ? `<span class="badge danger" title="${ws.waiting} terminal${ws.waiting > 1 ? "s" : ""} waiting for you">${ws.waiting}</span>` : ""}
        ${ws.pinned ? "" : `<button class="xb ws-close" data-close-ws="${esc(ws.id)}" title="Close">${icons.close}</button>`}
      </div>
    </div>`;
}

function renderSidebar(s: State) {
  setHtml(usageEl, renderLimits(s));
  const own = s.workspaces.filter((w) => !w.peer);
  let list = "";
  own.forEach((ws, i) => {
    if (i > 0 && own[i - 1].pinned && !ws.pinned) list += `<div class="ws-sep"></div>`;
    list += wsItem(ws);
  });
  for (const peer of s.peers) {
    const status = peer.online
      ? `<button class="xb peer-new" data-new-on="${esc(peer.id)}" title="New workspace there" aria-label="New workspace there">${icons.plus}</button>`
      : `<span class="peer-status">offline</span>`;
    const seen = peer.lastSeen ? `, last seen ${when(peer.lastSeen)}` : "";
    list += `<div class="peer-head" title="${esc(peer.online ? "Online" : `Offline${seen}${peer.error ? ` (${peer.error})` : ""}`)}">
      <span class="dot ${peer.online ? "green" : "grey"}"></span><span class="ws-name">${esc(peer.name)}</span>${status}</div>`;
    list += s.workspaces.filter((w) => w.peer === peer.id).map(wsItem).join("");
  }
  setHtml(wsList, list);
  focusRenameInput(wsList);
  const detached = s.detached
    .map((id) => {
      const t = s.tabs[id];
      return `<div class="ws-item" data-detached="${esc(id)}" title="Show in the current pane"><div class="ws-line">${t.busy ? `<span class="dot busy"></span>` : ""}<span class="ws-name">${esc(t.label)}</span>
        ${t.waiting ? `<span class="dot unread"></span>` : ""}<button class="xb ws-close" data-close-detached="${esc(id)}" title="Close">${icons.close}</button></div></div>`;
    })
    .join("");
  setHtml(detachedEl, detached ? `<div class="section-title">Detached</div>${detached}` : "");
}

function render() {
  const s = state;
  app.classList.toggle("sidebar-hidden", sidebarHidden);
  sidebar.style.width = `${sidebarWidth}px`;
  if (!s) return;
  if (!s.workspaces.some((w) => w.id === activeId)) {
    activeId = s.workspaces[0]?.id ?? "";
    shownFocus = "";
  }
  renderSidebar(s);
  renderStages(s);
  renderPanes(s);
  const shown = activeWs();
  const computer = peerOf(shown?.peer)?.name;
  const title = shown ? (computer ? `${shown.name} · ${computer}` : shown.name) : "";
  $(".ws-title").textContent = title;
  document.title = title ? `${title} – shellrunner` : "shellrunner";
  syncBrowsers();
  refreshDialog();
  const tab = focusedTab();
  const key = tab ? `${activeId}/${tab}` : "";
  if (key !== shownFocus && !renaming && !dialogOpen()) {
    shownFocus = key;
    requestAnimationFrame(() => {
      if (tab && !renaming && !dialogOpen()) views.get(tab)?.focus();
    });
  }
  reportFocus();
}

let queued = false;
function requestRender() {
  if (queued) return;
  queued = true;
  requestAnimationFrame(() => {
    queued = false;
    render();
  });
}

function startRename(kind: "ws" | "tab", id: string) {
  if (kind === "ws") sidebarHidden = false;
  else {
    const place = placeOf(id);
    if (place) activeId = place.ws.id;
  }
  renaming = { kind, id, value: (kind === "ws" ? findWs(id)?.name : state?.tabs[id]?.label) ?? "" };
  render();
}

function finishRename(keep: boolean) {
  const r = renaming;
  if (!r) return;
  renaming = null;
  shownFocus = "";
  const name = r.value.trim();
  if (keep) request(r.kind === "ws" ? "workspace.rename" : "tab.rename", r.kind === "ws" ? { workspace: r.id, name } : { tab: r.id, name });
  render();
}

function focusRenameInput(root: HTMLElement) {
  const input = root.querySelector<HTMLInputElement>("input.rename");
  if (input && document.activeElement !== input) {
    input.focus();
    input.select();
  }
}

function wireRename(root: HTMLElement) {
  root.addEventListener("input", (e) => {
    const t = e.target as HTMLInputElement;
    if (renaming && t.matches("input.rename")) renaming.value = t.value;
  });
  root.addEventListener("focusout", (e) => {
    const t = e.target as HTMLElement;
    if (t.matches("input.rename") && t.isConnected) finishRename(true);
  });
  root.addEventListener("keydown", (e) => {
    const t = e.target as HTMLInputElement;
    if (!t.matches("input.rename")) return;
    e.stopPropagation();
    if (e.key === "Enter") finishRename(true);
    if (e.key === "Escape") finishRename(false);
  });
}

let pointer = { x: 0, y: 0 };
window.addEventListener("pointerdown", (e) => (pointer = { x: e.clientX, y: e.clientY }), true);
window.addEventListener("contextmenu", (e) => (pointer = { x: e.clientX, y: e.clientY }), true);

function popup(items: MenuEntry[], at?: { x: number; y: number }) {
  openMenu(items, at ?? pointer);
}

const claudeAccounts = () => state?.accounts.filter((a) => a.kind === "claude" && !a.hidden) ?? [];
const hint = (keys: string) => (isMac ? keys.replace("Ctrl+", "⌘+") : keys);

function wsMenu(ws: Workspace) {
  if (ws.peer)
    return popup([
      { text: "Rename", icon: icons.pencil, action: () => startRename("ws", ws.id) },
      { text: "Close", icon: icons.closeMenu, danger: true, action: () => closeWorkspace(ws) },
    ]);
  const others = ownWorkspaces().filter((w) => w.id !== ws.id && !w.pinned);
  popup([
    { text: "Rename", icon: icons.pencil, hint: hint("Ctrl+⇧+R"), action: () => startRename("ws", ws.id) },
    { text: ws.pinned ? "Unpin" : "Pin", icon: ws.pinned ? icons.pinOff : icons.pinMenu, action: () => request("workspace.pin", { workspace: ws.id, pinned: !ws.pinned }) },
    "-",
    {
      text: isMac ? "Show in Finder" : "Show in Explorer",
      icon: icons.folderOpen,
      action: () => revealItemInDir(state!.tabs[focusedPane(ws).active].cwd).catch(() => {}),
    },
    ...(claudeAccounts().length > 1
      ? [
          "-" as const,
          ...claudeAccounts().map<MenuEntry>((a) => ({
            text: `New shells use ${a.name}`,
            icon: a.id === ws.account ? icons.check : "",
            action: () => request("workspace.account", { workspace: ws.id, account: a.id }),
          })),
        ]
      : []),
    "-",
    {
      text: "Close others",
      enabled: others.length > 0,
      action: async () => {
        for (const w of others) await closeWorkspace(w);
      },
    },
    { text: "Close", icon: icons.closeMenu, danger: true, action: () => closeWorkspace(ws) },
  ]);
}

function tabMenu(tab: string) {
  const place = placeOf(tab);
  if (!place) return;
  const others = place.pane.tabs.filter((t) => t !== tab);
  const detach: MenuEntry[] = state!.tabs[tab].kind === "term" && !state!.tabs[tab].peer ? [{ text: "Detach, keeps running", action: () => request("tab.detach", { tab }) }] : [];
  popup([
    { text: "Rename", icon: icons.pencil, action: () => startRename("tab", tab) },
    "-",
    { text: "Split right", icon: icons.splitRightMenu, action: () => split("row", tab) },
    { text: "Split down", icon: icons.splitDownMenu, action: () => split("col", tab) },
    ...detach,
    "-",
    {
      text: "Close other tabs",
      enabled: others.length > 0,
      action: async () => {
        for (const t of others) await closeTab(t);
      },
    },
    { text: "Close tab", icon: icons.closeMenu, danger: true, action: () => closeTab(tab) },
  ]);
}

function termMenu(v: TermView) {
  focusView(v.tab);
  popup([
    { text: "Copy", icon: icons.copy, hint: hint("Ctrl+⇧+C"), enabled: v.term.hasSelection(), action: () => v.copySelection() },
    { text: "Paste", icon: icons.paste, hint: hint("Ctrl+V"), action: () => v.paste() },
    { text: "Select all", icon: icons.selectAll, action: () => v.term.selectAll() },
    { text: "Clear", icon: icons.eraser, action: () => v.term.clear() },
    "-",
    { text: "Split right", icon: icons.splitRightMenu, hint: hint("Ctrl+⇧+D"), action: () => split("row", v.tab) },
    { text: "Split down", icon: icons.splitDownMenu, hint: hint("Ctrl+⇧+E"), action: () => split("col", v.tab) },
    { text: "Open browser", icon: icons.globeMenu, hint: hint("Ctrl+⇧+G"), action: () => action("new-browser") },
    "-",
    { text: "Close tab", icon: icons.closeMenu, hint: hint("Ctrl+⇧+W"), danger: true, action: () => closeTab(v.tab) },
  ]);
}

function newMenu(anchor: HTMLElement) {
  const r = anchor.getBoundingClientRect();
  popup(
    [
      ...claudeAccounts().map<MenuEntry>((a) => ({
        text: `New workspace · ${a.name}`,
        icon: icons.plusMenu,
        hint: a.subscription ?? undefined,
        action: () => newWorkspace({ account: a.id }),
      })),
      "-",
      { text: "Open folder…", icon: icons.folderOpen, hint: hint("Ctrl+⇧+O"), action: () => pickFolder() },
      { text: "Open browser", icon: icons.globeMenu, hint: hint("Ctrl+⇧+G"), action: () => action("new-browser") },
    ],
    { x: r.left, y: r.bottom + 4 },
  );
}

async function pickFolder() {
  const dir = await openDialog({ directory: true, multiple: false, title: "Folder for the workspace" });
  if (typeof dir === "string") await newWorkspace({ cwd: dir });
}

function action(act: string, el?: HTMLElement) {
  const ws = activeWs();
  switch (act) {
    case "toggle-sidebar":
      sidebarHidden = !sidebarHidden;
      saveUi();
      render();
      break;
    case "new-ws":
      newWorkspace();
      break;
    case "new-menu":
      if (el) newMenu(el);
      break;
    case "new-browser":
      if (ws) newTab(ws, focusedPane(ws), "browser");
      break;
    case "settings":
      showSettings();
      reportFocus();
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

function cycleWorkspace(d: number) {
  const list = state?.workspaces ?? [];
  const i = list.findIndex((w) => w.id === activeId);
  if (i >= 0 && list.length > 1) activate(list[(i + d + list.length) % list.length].id);
}

function cycleTab(d: number) {
  const ws = activeWs();
  if (!ws) return;
  const pane = focusedPane(ws);
  if (pane.tabs.length < 2) return;
  selectTab(ws, pane, pane.tabs[(pane.tabs.indexOf(pane.active) + d + pane.tabs.length) % pane.tabs.length]);
}

function shortcutFor(e: KeyboardEvent): (() => void) | null {
  if (e.altKey) return null;
  const k = e.key.toLowerCase();
  if (k === "tab" && e.ctrlKey && !e.metaKey) return () => cycleTab(e.shiftKey ? -1 : 1);
  if (isMac ? !e.metaKey || e.ctrlKey : !e.ctrlKey || e.metaKey) return null;
  if (e.shiftKey) {
    const map: Record<string, () => void> = {
      n: () => action("new-ws"),
      o: () => pickFolder(),
      t: () => {
        const ws = activeWs();
        if (ws) newTab(ws, focusedPane(ws));
      },
      g: () => action("new-browser"),
      d: () => split("row"),
      e: () => split("col"),
      w: () => {
        const tab = focusedTab();
        if (tab) closeTab(tab);
      },
      b: () => action("toggle-sidebar"),
      r: () => {
        if (activeId) startRename("ws", activeId);
      },
      arrowup: () => cycleWorkspace(-1),
      arrowdown: () => cycleWorkspace(1),
    };
    return map[k] ?? null;
  }
  if (k === ",") return () => action("settings");
  if (/^[1-9]$/.test(e.key)) {
    const ws = state?.workspaces[Number(e.key) - 1];
    return ws ? () => activate(ws.id) : null;
  }
  return null;
}

window.addEventListener(
  "keydown",
  (e) => {
    if (e.key === "Escape" && dialogOpen() && !menuOpen()) {
      closeDialog();
      shownFocus = "";
      render();
      return;
    }
    if (dialogOpen() || (e.target as HTMLElement).matches?.("input")) return;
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

app.addEventListener("click", (e) => {
  const btn = (e.target as HTMLElement).closest<HTMLElement>("[data-act]");
  if (btn) action(btn.dataset.act!, btn);
});

const wsAt = (e: Event) => findWs((e.target as HTMLElement).closest<HTMLElement>("[data-ws]")?.dataset.ws);

wireRename(wsList);
wsList.addEventListener("click", (e) => {
  const t = e.target as HTMLElement;
  const there = t.closest<HTMLElement>("[data-new-on]")?.dataset.newOn;
  if (there) return void request("workspace.create", { peer: there }).then(reveal);
  const closing = findWs(t.closest<HTMLElement>("[data-close-ws]")?.dataset.closeWs);
  if (closing) return void closeWorkspace(closing);
  if (t.matches("input")) return;
  const ws = wsAt(e);
  if (ws) activate(ws.id);
});
wsList.addEventListener("dblclick", (e) => {
  const ws = wsAt(e);
  if (ws) startRename("ws", ws.id);
});
wsList.addEventListener("auxclick", (e) => {
  const ws = wsAt(e);
  if (e.button === 1 && ws && !ws.pinned) closeWorkspace(ws);
});
wsList.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  const ws = wsAt(e);
  if (ws) wsMenu(ws);
  else
    popup([
      { text: "New workspace", action: () => newWorkspace() },
      { text: "Open folder…", action: () => pickFolder() },
    ]);
});

detachedEl.addEventListener("click", async (e) => {
  const t = e.target as HTMLElement;
  const closing = t.closest<HTMLElement>("[data-close-detached]")?.dataset.closeDetached;
  if (closing) return void closeTab(closing);
  const tab = t.closest<HTMLElement>("[data-detached]")?.dataset.detached;
  const ws = activeWs();
  if (!tab || !ws) return;
  await request("tab.show", { tab, pane: focusedPane(ws).id });
  reveal({ tab });
});

$(".ws-title").addEventListener("dblclick", (e) => {
  e.stopPropagation();
  if (activeId) startRename("ws", activeId);
});

usageEl.addEventListener("click", (e) => {
  const t = e.target as HTMLElement;
  if (t.closest("[data-add-account]")) return showAddAccount();
  const account = t.closest<HTMLElement>("[data-acc]")?.dataset.acc;
  if (account) request("usage.refresh", { account });
});

document.addEventListener("contextmenu", (e) => {
  if (!(e.target as HTMLElement).closest("input")) e.preventDefault();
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
    saveUi();
  };
  h.addEventListener("pointermove", move);
  h.addEventListener("pointerup", up);
});

getCurrentWebview().onDragDropEvent((e) => {
  if (e.payload.type !== "drop" || !e.payload.paths.length) return;
  const x = e.payload.position.x / devicePixelRatio;
  const y = e.payload.position.y / devicePixelRatio;
  const tab = document.elementFromPoint(x, y)?.closest<HTMLElement>(".term")?.dataset.tab;
  const view = tab ? views.get(tab) : undefined;
  if (view?.kind === "term" && !state?.tabs[tab!]?.peer) view.dropPaths(e.payload.paths);
});

window.addEventListener("focus", reportFocus);
window.addEventListener("blur", reportFocus);
window.addEventListener("shellrunner:show", (e) => reveal((e as CustomEvent).detail));

function onEvent(name: string, data: any) {
  if (name === "state") {
    state = adopt(data);
    applyWanted();
    ensureWorkspace();
    requestRender();
  } else if (name === "notify") {
    if (notifyAllowed && settings.notifications && (data.always || !document.hasFocus())) sendNotification({ title: data.title, body: data.body });
  } else if (name === "message") {
    const message = { from: `From ${data.from}`, text: data.text, hint: data.hint };
    messages.set(data.tab, [...(messages.get(data.tab) ?? []), message].slice(-3));
    const view = views.get(data.tab);
    if (view?.kind === "term") view.showMessage(message.from, message.text, message.hint);
  } else if (name === "delivered") {
    messages.delete(data.tab);
    const view = views.get(data.tab);
    if (view?.kind === "term") view.clearMessages();
  } else if (name === "disconnected") {
    reconnect();
  }
}

async function ensureWorkspace() {
  if (starting || !state || ownWorkspaces().length) return;
  starting = true;
  await newWorkspace().finally(() => (starting = false));
}

function disposeViews() {
  for (const view of views.values()) view.dispose();
  views.clear();
  browserUrls.clear();
  reportedFocus = undefined;
}

async function link(): Promise<{ version: string }> {
  await connect({
    event: onEvent,
    output: (tab, data) => {
      const view = views.get(tab);
      if (view?.kind === "term") view.write(data);
    },
  });
  return call("hello", { protocol: PROTOCOL, client: "window" });
}

async function load() {
  state = adopt(await call<State>("state"));
  applyWanted();
  render();
}

async function restartHost() {
  await call("host.shutdown").catch(() => {});
  await new Promise((r) => setTimeout(r, 800));
}

let reconnecting = false;
async function reconnect() {
  if (reconnecting) return;
  reconnecting = true;
  disposeViews();
  await new Promise((r) => setTimeout(r, 1000));
  try {
    await link();
    await load();
    reconnecting = false;
  } catch (e) {
    reconnecting = false;
    if (await ask("Connection lost", String(e), "Try again")) reconnect();
  }
}

/** Connects, replacing a session host of another version if the user agrees. */
async function start(): Promise<void> {
  let version: string;
  try {
    version = (await link()).version;
  } catch (e) {
    const outdated = String(e).includes("update");
    const retry = await ask(
      outdated ? "Restart the background process?" : "No connection",
      outdated ? "It is from another version of shellrunner. Restarting ends running terminals; agent sessions are resumed." : String(e),
      outdated ? "Restart" : "Try again",
    );
    if (!retry) return;
    if (outdated) {
      reconnecting = true;
      await restartHost();
      reconnecting = false;
    }
    return start();
  }
  const own = await invoke<string>("host_version").catch(() => version);
  if (version !== own) {
    const { agents } = await call<{ agents: string[] }>("host.info");
    const list = agents.length ? ` Running agents, which are resumed afterwards: ${agents.join(", ")}.` : "";
    if (await ask("Restart the background process?", `It still runs version ${version}. Restarting ends running programs.${list}`, "Restart", "Later")) {
      reconnecting = true;
      await restartHost();
      reconnecting = false;
      return start();
    }
  }
  await load();
}

async function offerSetup() {
  if (localStorage.getItem(SKIPPED)) return;
  const status = await call<SetupStatus>("setup.status").catch(() => null);
  if (!status || (status.consented && status.requirements.every((r) => r.found || r.name.includes("optional")))) return;
  showSetup(status, () => localStorage.setItem(SKIPPED, "1"));
}

function setFontSize(px: number) {
  settings.fontSize = px;
  saveSettings();
  for (const v of views.values()) if (v.kind === "term") v.setFontSize(px);
}

async function boot() {
  initDialogs($(".overlay"), { state: () => state, setFontSize });
  initTooltips();
  startUpdateChecks($(".update-bar"));
  render();

  const syncMax = async () => {
    const max = await win.isMaximized();
    app.classList.toggle("maximized", max);
    $('[data-act="max"]').innerHTML = max ? icons.winRestore : icons.winMax;
    syncBrowsers();
  };
  win.onResized(syncMax);
  syncMax();

  await invoke("browser_close_all").catch(() => {});
  await start();
  await migrate(!state?.workspaces.length).catch(() => {});
  await load().catch(() => {});
  starting = false;
  await ensureWorkspace();
  await offerSetup();

  notifyAllowed = await isPermissionGranted().catch(() => false);
  if (!notifyAllowed) notifyAllowed = (await requestPermission().catch(() => "denied")) === "granted";
}

boot();

if (import.meta.env.DEV)
  Object.assign(window, {
    __shellrunnerTest: {
      state: () => state,
      call,
      focused: () => focusedTab(),
      screen(tab: string, lines = 40): string {
        const view = views.get(tab);
        if (view?.kind !== "term") return "";
        const b = view.term.buffer.active;
        const out: string[] = [];
        for (let i = Math.max(0, b.baseY + b.cursorY - lines + 1); i <= b.baseY + b.cursorY; i++) out.push(b.getLine(i)?.translateToString(true) ?? "");
        return out.join("\n");
      },
    },
  });
