import { isMac } from "../infra/platform";
import { activate, activeWs, closeTab, cycleTab, cycleWorkspace, focusedTab, listedWorkspaces, newTabHere, newWorkspace, openSettings, pickFolder, split, startRename, toggleSidebar } from "./commands";

const MOD = isMac ? "⌘" : "Ctrl";

/** Every shortcut the app has, as the settings list them. */
export const SHORTCUTS: [string, string][] = [
  [`${MOD}+Shift+N`, "New workspace"],
  [`${MOD}+Shift+O`, "Workspace from folder"],
  [`${MOD}+Shift+T`, "New terminal tab"],
  [`${MOD}+Shift+G`, "New browser tab"],
  [`${MOD}+Shift+D / E`, "Split right / down"],
  [isMac ? "⌘+W" : "Ctrl+Shift+W", "Close tab"],
  ["Ctrl+Tab", "Next tab"],
  [`${MOD}+1 … 9`, "Switch workspace"],
  [`${MOD}+Shift+↑ / ↓`, "Previous / next workspace"],
  [`${MOD}+Shift+R`, "Rename workspace"],
  [`${MOD}+Shift+B`, "Toggle sidebar"],
  [`${MOD}+,`, "Settings"],
  [`${MOD}+Shift+C / V`, "Copy / paste"],
  [`${MOD}+click on link`, "Open in default browser"],
  ["Shift+Enter", "New line in Claude"],
];

export function shortcutFor(e: KeyboardEvent): (() => void) | null {
  if (e.altKey) return null;
  const k = e.key.toLowerCase();
  if (k === "tab" && e.ctrlKey && !e.metaKey) return () => cycleTab(e.shiftKey ? -1 : 1);
  if (isMac ? !e.metaKey || e.ctrlKey : !e.ctrlKey || e.metaKey) return null;
  if (e.shiftKey) {
    const map: Record<string, () => void> = {
      n: () => newWorkspace(),
      o: () => pickFolder(),
      t: () => newTabHere(),
      g: () => newTabHere("browser"),
      d: () => split("row"),
      e: () => split("col"),
      w: () => {
        const tab = focusedTab();
        if (tab) closeTab(tab);
      },
      b: () => toggleSidebar(),
      r: () => {
        const ws = activeWs();
        if (ws) startRename("ws", ws.id);
      },
      arrowup: () => cycleWorkspace(-1),
      arrowdown: () => cycleWorkspace(1),
    };
    // A held key moves on through the workspaces, but closes or opens only one thing.
    if (map[k] && e.repeat && !k.startsWith("arrow")) return () => {};
    return map[k] ?? null;
  }
  // Taken here, a held ⌘W does not reach the menu item that closes a tab.
  if (isMac && k === "w" && e.repeat) return () => {};
  if (k === ",") return () => openSettings();
  if (/^[1-9]$/.test(e.key)) {
    const ws = listedWorkspaces()[Number(e.key) - 1];
    return ws ? () => activate(ws.id) : null;
  }
  return null;
}
