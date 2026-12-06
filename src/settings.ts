// Settings, stored in localStorage.

export interface Settings {
  /** Terminal font size in px */
  fontSize: number;
  /** Folder new workspaces start in; empty = home folder */
  startDir: string;
  /** Windows notification when a terminal is done or needs an answer */
  notifications: boolean;
  /** Missing-WSL2 notice dismissed for good */
  wslHintDismissed: boolean;
}

const KEY = "wmux.settings.v1";
const defaults: Settings = { fontSize: 13, startDir: "", notifications: true, wslHintDismissed: false };

export const settings: Settings = (() => {
  try {
    return { ...defaults, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return { ...defaults };
  }
})();

export function saveSettings() {
  localStorage.setItem(KEY, JSON.stringify(settings));
}
