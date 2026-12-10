export interface Settings {
  fontSize: number;
  notifications: boolean;
}

const KEY = "shellrunner.settings.v2";
const OLD = "shellrunner.settings.v1";

export const settings: Settings = (() => {
  const defaults: Settings = { fontSize: 14, notifications: true };
  try {
    const { fontSize, notifications } = JSON.parse(localStorage.getItem(KEY) ?? localStorage.getItem(OLD) ?? "{}");
    return { fontSize: fontSize ?? defaults.fontSize, notifications: notifications ?? defaults.notifications };
  } catch {
    return defaults;
  }
})();

export function saveSettings() {
  localStorage.setItem(KEY, JSON.stringify(settings));
}
