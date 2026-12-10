// Settings, stored in localStorage.

export interface Settings {
  /** Terminal font size in px */
  fontSize: number;
  /** Folder new workspaces start in; empty = home folder */
  startDir: string;
  /** Windows notification when a terminal is done or needs an answer */
  notifications: boolean;
  /** Own names for accounts, by account id (config folder name) */
  accountNames: Record<string, string>;
  /** Accounts hidden from the sidebar and menus */
  hiddenAccounts: string[];
  /** Shell for new terminals; auto (nothing chosen yet) = PowerShell 7, otherwise Git Bash, otherwise PowerShell 5 */
  shell: "auto" | "wsl" | "gitbash" | "pwsh" | "powershell" | "cmd";
  /**
   * Accounts that may take over automatically when another one reaches its limit, by account id.
   * Unset: Claude accounts yes, Codex accounts no (they only take over when asked by name).
   */
  autoHandover: Record<string, boolean>;
}

const KEY = "shellrunner.settings.v1";
const defaults: Settings = { fontSize: 14, startDir: "", notifications: true, accountNames: {}, hiddenAccounts: [], shell: "auto", autoHandover: {} };

export const settings: Settings = (() => {
  try {
    const stored = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    // 13 px was the default before 0.1.1; the new default matches Windows Terminal (12 pt = 16 px)
    if (!stored.fontV2) {
      if (stored.fontSize === 13) delete stored.fontSize;
      stored.fontV2 = true;
    }
    // 16 px was the default until 0.1.33; settings save every value, so 16 is taken as untouched
    if (!stored.fontV3) {
      if (stored.fontSize === 16) delete stored.fontSize;
      stored.fontV3 = true;
    }
    return { ...defaults, ...stored };
  } catch {
    return { ...defaults };
  }
})();

export function saveSettings() {
  localStorage.setItem(KEY, JSON.stringify(settings));
}
