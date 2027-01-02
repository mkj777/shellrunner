import { isMac } from "../infra/platform";
import { chats, needsMain, quickStart, showProject, showSection } from "./chat";
import { activate, activeWs, closeTab, cycleTab, cycleWorkspace, focusedTab, inChats, newTabHere, newWorkspace, numberedWorkspaces, openSettings, pickFolder, split, startRename } from "./commands";
import { toggleMainTalk } from "./voice";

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
  [`${MOD}+,`, "Settings"],
  [`${MOD}+Shift+C / V`, "Copy / paste"],
  [`${MOD}+click on link`, "Open in default browser"],
  ["Shift+Enter", "New line in Claude"],
];

/** The shortcuts of the chat view, as the settings list them. */
export const CHAT_SHORTCUTS: [string, string][] = [
  [`${MOD}+K`, "Open a project or start a chat"],
  [`${MOD}+1 … 3`, "Switch project"],
  ["Ctrl+Tab", "Next project"],
  ["C", "Chat"],
  ["T", "Tasks"],
  ["P", "Pull requests"],
  ["I", "Issues"],
  ["V", "Talk to the main companion, or end that"],
  ["Enter", "Send message"],
  ["Shift+Enter", "New line"],
  [`${MOD}+,`, "Settings"],
  ["Esc", "Close what is open"],
];

/** Single keys go to a page, unless the user writes or a panel is open. */
function pageShortcut(e: KeyboardEvent, k: string): (() => void) | null {
  const at = e.target as HTMLElement;
  if (e.ctrlKey || e.metaKey || e.shiftKey || at.closest?.("input, textarea, select, [role=dialog], [data-dialog]") || document.querySelector("[data-dialog]")) return null;
  if (k === "v") return toggleMainTalk;
  const to = ({ c: "chat", t: "tasks", p: "pulls", i: "issues" } as const)[k];
  return to ? () => showSection(to) : null;
}

function chatShortcut(e: KeyboardEvent, k: string): (() => void) | null {
  if (needsMain()) return null;
  const page = pageShortcut(e, k);
  if (page) return page;
  if (k === "tab" && e.ctrlKey && !e.metaKey) return () => showProject({ d: e.shiftKey ? -1 : 1 });
  if (isMac ? !e.metaKey || e.ctrlKey : !e.ctrlKey || e.metaKey) return null;
  if (e.shiftKey) return k === "n" ? () => quickStart(true) : null;
  if (k === "k") return () => quickStart(!chats.quickStart);
  if (k === ",") return () => openSettings();
  if (/^[1-3]$/.test(k)) return () => showProject({ at: Number(k) - 1 });
  return null;
}

export function shortcutFor(e: KeyboardEvent): (() => void) | null {
  if (e.altKey) return null;
  const k = e.key.toLowerCase();
  if (inChats()) return chatShortcut(e, k);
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
    const ws = numberedWorkspaces()[Number(e.key) - 1];
    return ws ? () => activate(ws.id) : null;
  }
  return null;
}
