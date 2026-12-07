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
  /** Own names for accounts, by account id (config folder name) */
  accountNames: Record<string, string>;
  /** Accounts hidden from the sidebar and menus */
  hiddenAccounts: string[];
  /** Shell for new terminals; auto (nothing chosen yet) = WSL2, otherwise Git Bash, otherwise PowerShell */
  shell: "auto" | "wsl" | "gitbash" | "pwsh" | "powershell" | "cmd";
}

const KEY = "winmux.settings.v1";
const defaults: Settings = { fontSize: 16, startDir: "", notifications: true, wslHintDismissed: false, accountNames: {}, hiddenAccounts: [], shell: "auto" };

export const settings: Settings = (() => {
  try {
    const stored = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    // 13 px was the default before 0.1.1; the new default matches Windows Terminal (12 pt = 16 px)
    if (!stored.fontV2) {
      if (stored.fontSize === 13) delete stored.fontSize;
      stored.fontV2 = true;
    }
    return { ...defaults, ...stored };
  } catch {
    return { ...defaults };
  }
})();

export function saveSettings() {
  localStorage.setItem(KEY, JSON.stringify(settings));
}
