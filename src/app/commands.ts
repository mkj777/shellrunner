import { invoke } from "@tauri-apps/api/core";
import { open as pickPath } from "@tauri-apps/plugin-dialog";
import { closingWith } from "../domain/families";
import { focusedPane, panes, placeOf } from "../domain/layout";
import type { Pane, Peer, Workspace } from "../domain/types";
import { inSidebarOrder, repositoryGroups } from "../domain/waiting";
import { call } from "../infra/host";
import { savePreferences, type Preferences } from "../infra/preferences";
import { app, ask, askClose, changed, closeMenu, keepPlace, openDialog, showError } from "./store";

let wanted: { tab?: string; workspace?: string } | null = null;
/** The tab shown per pane of another computer. */
export const shownThere = new Map<string, string>();
/** Which terminal last got the keyboard. */
export const focus = { shown: "", reported: undefined as string | null | undefined };
/** The workspace the user last set out to close here. */
export let closedHere = "";

export const activeWs = (): Workspace | undefined => app.host?.workspaces.find((w) => w.id === app.place.active);
export const findWs = (id?: string) => app.host?.workspaces.find((w) => w.id === id);
export const peerOf = (id?: string) => app.host?.peers.find((p) => p.id === id);
/** All workspaces in the host's order, those of other computers last. */
export const listedWorkspaces = () => app.host?.workspaces ?? [];
/** All workspaces in the order the shortcuts number them: as the sidebar shows them. */
export const numberedWorkspaces = () => (app.host ? inSidebarOrder(app.host) : []);
export const ownWorkspaces = () => listedWorkspaces().filter((w) => !w.peer);
export const claudeAccounts = () => app.host?.accounts.filter((a) => a.kind === "claude" && !a.hidden) ?? [];

/** Whether the window shows chats instead of terminals. */
export const inChats = () => !!app.host?.settings.chatView && !app.terminals;

export function focusedTab(): string | null {
  const ws = activeWs();
  return ws ? focusedPane(ws, app.place.focused).active : null;
}

export async function request<T = any>(method: string, params: object = {}): Promise<T | undefined> {
  try {
    return await call<T>(method, params);
  } catch (e) {
    showError(String(e));
  }
}

/** Asks whether the subagents of a workspace close with it or stay open. */
async function closeWithSubagents(ws: Workspace) {
  const shown = closingWith(listedWorkspaces(), ws.id);
  const which = await askClose(ws.name, shown);
  if (!which) return;
  const method = which === "all" ? "workspace.close" : "workspace.close_alone";
  const works = ({ itself, working }: typeof shown) => itself || (which === "all" && working > 0);
  try {
    await call(method, { workspace: ws.id, force: works(shown) });
  } catch (e) {
    if (!String(e).startsWith("agent_running")) return showError(String(e));
    const now = closingWith(listedWorkspaces(), ws.id);
    if (now.subagents > 0 && works(now)) return closeWithSubagents(ws);
    if (await ask(`Close "${ws.name}"?`, "An agent is still working there.", "Close")) await request(method, { workspace: ws.id, force: true });
  }
}

/** Closes something, asking first if an agent works there or, with the workspace `ws` that goes with it, if subagents stand under that one. */
async function close(method: "tab.close" | "workspace.close", params: object, what: string, ws?: Workspace) {
  const leads = () => !!ws && closingWith(listedWorkspaces(), ws.id).subagents > 0;
  if (ws) closedHere = ws.id;
  if (ws && leads()) return closeWithSubagents(ws);
  try {
    await call(method, params);
  } catch (e) {
    if (!String(e).startsWith("agent_running")) return showError(String(e));
    if (ws && leads()) return closeWithSubagents(ws);
    if (await ask(`Close "${what}"?`, "An agent is still working there.", "Close")) await request(method, { ...params, force: true });
  }
}

export function closeTab(tab: string) {
  const ws = placeOf(app.host, tab)?.ws;
  const last = ws && panes(ws.root).flatMap((pane) => pane.tabs).length === 1;
  return close("tab.close", { tab }, app.host?.tabs[tab]?.label ?? "tab", last ? ws : undefined);
}

export const closeWorkspace = (ws: Workspace) => close("workspace.close", { workspace: ws.id }, ws.name, ws);

/** With no workspace at all the choice takes its place, asked for or not. */
export const launcherShown = () => app.launcher || app.host?.workspaces.length === 0;

export function openLauncher() {
  app.launcher = true;
  changed();
  requestAnimationFrame(focusLauncher);
}

export const focusLauncher = () => document.querySelector<HTMLElement>("[data-launcher] [data-choice]")?.focus();

export function closeLauncher() {
  app.launcher = false;
  focus.shown = "";
  changed();
}

export function activate(id: string) {
  app.launcher = false;
  if (app.place.active !== id) closeMenu();
  app.place.active = id;
  focus.shown = "";
  keepPlace();
  changed();
}

/** Shows what a request just made, once the host's state has it. */
export function reveal(made?: { tab?: string; workspace?: string }) {
  if (!made) return;
  app.launcher = false;
  wanted = made;
  applyWanted();
  changed();
}

export function applyWanted() {
  if (!wanted || !app.host) return;
  const place = wanted.tab ? placeOf(app.host, wanted.tab) : undefined;
  const ws = place?.ws ?? findWs(wanted.workspace);
  if (!ws || (wanted.tab && !place)) return;
  app.place.active = ws.id;
  if (place) app.place.focused[ws.id] = place.pane.id;
  if (place && wanted.tab && ws.peer) {
    shownThere.set(place.pane.id, wanted.tab);
    place.pane.active = wanted.tab;
  }
  wanted = null;
  focus.shown = "";
  keepPlace();
}

export function fold(computer: string, away = !app.place.collapsed.includes(computer)) {
  if (away === app.place.collapsed.includes(computer)) return;
  app.place.collapsed = away ? [...app.place.collapsed, computer] : app.place.collapsed.filter((c) => c !== computer);
  keepPlace();
  changed();
}

export async function newWorkspace(params: { cwd?: string; kind?: "browser" } = {}) {
  fold("repository workspaces", false);
  reveal(await request("workspace.create", { ...params, top: true }));
}

export const newWorkspaceOn = async (peer: string) => {
  fold("repository workspaces", false);
  reveal(await request("workspace.create", { peer, top: true }));
};

/** Asks, then opens the window with the live screens of another computer. */
export async function showScreens({ id, name }: Peer) {
  const text = `A live video feed of everything on the screens of ${name} opens in a window of its own. You only watch, mouse and keyboard stay here.`;
  if (await ask(`Show the screens of ${name}?`, text, "Show video feed")) invoke("screens_open", { id, name }).catch((e) => showError(String(e)));
}

export async function pickFolder() {
  const dir = await pickPath({ directory: true, multiple: false, title: "Folder for the workspace" });
  if (typeof dir === "string") await newWorkspace({ cwd: dir });
}

export async function newTab(ws: Workspace, pane: Pane, kind: "term" | "browser" = "term") {
  reveal(await request("tab.new", { workspace: ws.id, pane: pane.id, kind }));
}

export function newTabHere(kind: "term" | "browser" = "term") {
  const ws = activeWs();
  if (ws && !(kind === "browser" && ws.peer)) newTab(ws, focusedPane(ws, app.place.focused), kind);
}

export async function split(dir: "row" | "col", tab = focusedTab()) {
  if (tab) reveal(await request("tab.split", { tab, dir }));
}

export function selectTab(ws: Workspace, pane: Pane, tab: string) {
  app.place.focused[ws.id] = pane.id;
  focus.shown = "";
  keepPlace();
  if (pane.active !== tab) {
    pane.active = tab;
    if (ws.peer) shownThere.set(pane.id, tab);
    else request("tab.select", { tab });
  }
  changed();
}

export function focusPane(ws: string, pane: string) {
  if (app.place.focused[ws] === pane) return;
  app.place.focused[ws] = pane;
  keepPlace();
  changed();
}

/** A click or a tab key put the keyboard into this tab's pane. */
export function focusView(tab: string) {
  const place = placeOf(app.host, tab);
  if (!place || app.place.focused[place.ws.id] === place.pane.id) return reportFocus();
  app.place.focused[place.ws.id] = place.pane.id;
  focus.shown = `${place.ws.id}/${tab}`;
  keepPlace();
  changed();
}

/** Tells the host what the user looks at. */
export function reportFocus() {
  const tab = document.hasFocus() && !app.dialog && !launcherShown() && !inChats() ? focusedTab() : null;
  const waiting = !!tab && !!app.host?.tabs[tab]?.waiting;
  if (tab === focus.reported && !waiting) return;
  focus.reported = tab;
  call("focus", { tab }).catch(() => (focus.reported = undefined));
}

export function openSettings() {
  openDialog({ kind: "settings" });
  reportFocus();
}

export function startRename(kind: "ws" | "tab", id: string) {
  if (kind === "ws") {
    const group = app.host && repositoryGroups(app.host).find((g) => g.rows.some((row) => row.ws.id === id));
    if (group) fold(`repository ${group.key}`, false);
  }
  else {
    const place = placeOf(app.host, id);
    if (place) app.place.active = place.ws.id;
  }
  app.renaming = { kind, id, value: (kind === "ws" ? findWs(id)?.name : app.host?.tabs[id]?.label) ?? "" };
  changed();
}

export function finishRename(keep: boolean) {
  const r = app.renaming;
  if (!r) return;
  app.renaming = null;
  focus.shown = "";
  const name = r.value.trim();
  if (keep) request(r.kind === "ws" ? "workspace.rename" : "tab.rename", r.kind === "ws" ? { workspace: r.id, name } : { tab: r.id, name });
  changed();
}

export function cycleWorkspace(d: number) {
  const list = numberedWorkspaces();
  const i = list.findIndex((w) => w.id === app.place.active);
  if (i >= 0 && list.length > 1) activate(list[(i + d + list.length) % list.length].id);
  else if (i < 0 && list.length) activate(list[d > 0 ? 0 : list.length - 1].id);
}

export function cycleTab(d: number) {
  const ws = activeWs();
  if (!ws) return;
  const pane = focusedPane(ws, app.place.focused);
  if (pane.tabs.length < 2) return;
  selectTab(ws, pane, pane.tabs[(pane.tabs.indexOf(pane.active) + d + pane.tabs.length) % pane.tabs.length]);
}

export const preferenceListeners = new Set<(p: Preferences) => void>();

export function setPreferences(next: Partial<Preferences>) {
  Object.assign(app.preferences, next);
  savePreferences(app.preferences);
  preferenceListeners.forEach((l) => l(app.preferences));
  changed();
}
