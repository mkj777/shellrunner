import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { Check, ClipboardPaste, Columns2, Copy, Eraser, FolderOpen, Globe, Pencil, Pin, PinOff, Plus, Rows2, TextSelect, X } from "lucide";
import {
  activeWs,
  claudeAccounts,
  closeTab,
  closeWorkspace,
  focusView,
  newTabHere,
  newWorkspace,
  ownWorkspaces,
  pickFolder,
  request,
  split,
  startRename,
} from "../../app/commands";
import { app, openMenu, type MenuEntry } from "../../app/store";
import { focusedPane, placeOf } from "../../domain/layout";
import type { Workspace } from "../../domain/types";
import { hint, isMac } from "../../infra/platform";
import type { TermView } from "../terminal/TermView";

export function workspaceMenu(ws: Workspace) {
  const rename: MenuEntry = { text: "Rename", icon: Pencil, hint: ws.peer ? undefined : hint("Ctrl+⇧+R"), action: () => startRename("ws", ws.id) };
  const close: MenuEntry = { text: "Close", icon: X, danger: true, action: () => closeWorkspace(ws) };
  if (ws.peer) return openMenu([rename, close]);
  const others = ownWorkspaces().filter((w) => w.id !== ws.id && !w.pinned);
  const accounts = claudeAccounts();
  openMenu([
    rename,
    { text: ws.pinned ? "Unpin" : "Pin", icon: ws.pinned ? PinOff : Pin, action: () => request("workspace.pin", { workspace: ws.id, pinned: !ws.pinned }) },
    "-",
    {
      text: isMac ? "Show in Finder" : "Show in Explorer",
      icon: FolderOpen,
      action: () => revealItemInDir(app.host!.tabs[focusedPane(ws, app.place.focused).active].cwd).catch(() => {}),
    },
    ...(accounts.length > 1
      ? [
          "-" as const,
          ...accounts.map<MenuEntry>((a) => ({
            text: `New shells use ${a.name}`,
            icon: a.id === ws.account ? Check : null,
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
    close,
  ]);
}

export function tabMenu(tab: string) {
  const place = placeOf(app.host, tab);
  if (!place) return;
  const others = place.pane.tabs.filter((t) => t !== tab);
  const t = app.host!.tabs[tab];
  openMenu([
    { text: "Rename", icon: Pencil, action: () => startRename("tab", tab) },
    "-",
    { text: "Split right", icon: Columns2, action: () => split("row", tab) },
    { text: "Split down", icon: Rows2, action: () => split("col", tab) },
    ...(t.kind === "term" && !t.peer ? [{ text: "Detach, keeps running", action: () => request("tab.detach", { tab }) }] : []),
    "-",
    {
      text: "Close other tabs",
      enabled: others.length > 0,
      action: async () => {
        for (const other of others) await closeTab(other);
      },
    },
    { text: "Close tab", icon: X, danger: true, action: () => closeTab(tab) },
  ]);
}

export function termMenu(v: TermView) {
  focusView(v.tab);
  openMenu([
    { text: "Copy", icon: Copy, hint: hint("Ctrl+⇧+C"), enabled: v.term.hasSelection(), action: () => v.copySelection() },
    { text: "Paste", icon: ClipboardPaste, hint: hint("Ctrl+V"), action: () => v.paste() },
    { text: "Select all", icon: TextSelect, action: () => v.term.selectAll() },
    { text: "Clear", icon: Eraser, action: () => v.term.clear() },
    "-",
    { text: "Split right", icon: Columns2, hint: hint("Ctrl+⇧+D"), action: () => split("row", v.tab) },
    { text: "Split down", icon: Rows2, hint: hint("Ctrl+⇧+E"), action: () => split("col", v.tab) },
    { text: "Open browser", icon: Globe, hint: hint("Ctrl+⇧+G"), enabled: !app.host?.tabs[v.tab]?.peer, action: () => newTabHere("browser") },
    "-",
    { text: "Close tab", icon: X, hint: hint("Ctrl+⇧+W"), danger: true, action: () => closeTab(v.tab) },
  ]);
}

export function newWorkspaceMenu(anchor: Element) {
  const r = anchor.getBoundingClientRect();
  openMenu(
    [
      ...claudeAccounts().map<MenuEntry>((a) => ({
        text: `New workspace · ${a.name}`,
        icon: Plus,
        hint: a.subscription ?? undefined,
        action: () => newWorkspace({ account: a.id }),
      })),
      "-",
      { text: "Open folder…", icon: FolderOpen, hint: hint("Ctrl+⇧+O"), action: () => pickFolder() },
      { text: "Open browser", icon: Globe, hint: hint("Ctrl+⇧+G"), enabled: !activeWs()?.peer, action: () => newTabHere("browser") },
    ],
    { x: r.left, y: r.bottom + 4 },
  );
}

export const listMenu = () =>
  openMenu([
    { text: "New workspace", action: () => newWorkspace() },
    { text: "Open folder…", action: () => pickFolder() },
  ]);
