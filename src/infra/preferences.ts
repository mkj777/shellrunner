/** What only this window remembers: its look and where the user was. */
export interface Preferences {
  fontSize: number;
  notifications: boolean;
}

export interface Place {
  sidebarHidden: boolean;
  sidebarWidth: number;
  active: string;
  focused: Record<string, string>;
  /** The computers whose workspaces are folded away: `self` or a peer's id. */
  collapsed: string[];
}

const KEY = "shellrunner.settings.v2";
const OLD = "shellrunner.settings.v1";
const UI = "shellrunner.ui.v1";

function read(key: string): any {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "null");
  } catch {
    return null;
  }
}

export function loadPreferences(): Preferences {
  const saved = read(KEY) ?? read(OLD);
  return { fontSize: saved?.fontSize ?? 14, notifications: saved?.notifications ?? true };
}

export const savePreferences = (p: Preferences) => localStorage.setItem(KEY, JSON.stringify(p));

export function loadPlace(): Place {
  const saved = read(UI);
  return { sidebarHidden: !!saved?.sidebarHidden, sidebarWidth: saved?.sidebarWidth ?? 270, active: saved?.active ?? "", focused: saved?.focused ?? {}, collapsed: saved?.collapsed ?? [] };
}

export const savePlace = (p: Place) => localStorage.setItem(UI, JSON.stringify(p));
