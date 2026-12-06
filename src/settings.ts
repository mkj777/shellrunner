// Einstellungen, gespeichert in localStorage.

export type ShellChoice = "auto" | "pwsh" | "powershell" | "cmd";

export interface Settings {
  /** Schriftgröße der Terminals in px */
  fontSize: number;
  /** Shell für neue Terminals; auto = PowerShell 7, sonst Windows PowerShell */
  shell: ShellChoice;
  /** Windows-Benachrichtigung, wenn ein Terminal fertig ist oder eine Antwort braucht */
  notifications: boolean;
}

const KEY = "wmux.settings.v1";
const defaults: Settings = { fontSize: 13, shell: "auto", notifications: true };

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

/** Programm für pty_spawn; null überlässt die Wahl dem Backend */
export function shellCommand(): string | null {
  return { auto: null, pwsh: "pwsh.exe", powershell: "powershell.exe", cmd: "cmd.exe" }[settings.shell];
}
