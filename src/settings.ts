export interface Settings {
  fontSize: number;
  startDir: string;
  notifications: boolean;
  accountNames: Record<string, string>;
  hiddenAccounts: string[];
  shell: "auto" | "wsl" | "gitbash" | "pwsh" | "powershell" | "cmd";
  autoHandover: Record<string, boolean>;
}

const KEY = "shellrunner.settings.v1";
const defaults: Settings = { fontSize: 14, startDir: "", notifications: true, accountNames: {}, hiddenAccounts: [], shell: "auto", autoHandover: {} };

export const settings: Settings = (() => {
  try {
    const stored = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    if (!stored.fontV2) {
      if (stored.fontSize === 13) delete stored.fontSize;
      stored.fontV2 = true;
    }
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
