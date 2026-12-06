// Einstellungen, gespeichert in localStorage.

export interface Settings {
  /** Schriftgröße der Terminals in px */
  fontSize: number;
  /** Ordner, in dem neue Workspaces starten; leer = Home */
  startDir: string;
  /** Windows-Benachrichtigung, wenn ein Terminal fertig ist oder eine Antwort braucht */
  notifications: boolean;
  /** Hinweis auf fehlendes WSL2 dauerhaft ausgeblendet */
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
