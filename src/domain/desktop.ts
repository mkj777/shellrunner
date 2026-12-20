import type { DesktopStatus, SetupStatus } from "./types";

export const DESKTOP_ASKED = "desktop-asked";

/** Whether an installation that agreed before still owes the answer about the Claude desktop app. */
export const desktopPending = (status: SetupStatus) => status.consented && status.desktop.found && !status.desktop.confirmed && !status.desktop.disconnected;

/** What the first screen says about the Claude desktop app, and whether a session in shellrunner has to stand in for it. */
export function desktopLine(state: DesktopStatus["state"] | null): { text: string; connected: boolean; stands: boolean } {
  switch (state) {
    case null:
      return { text: "Looking…", connected: false, stands: false };
    case "connected":
      return { text: "Connected to shellrunner.", connected: true, stands: false };
    case "waiting":
      return { text: "Set up. It joins as soon as the Claude desktop app has loaded it.", connected: false, stands: false };
    case "absent":
      return { text: "Not found on this computer.", connected: false, stands: true };
    default:
      return { text: "Not connected to shellrunner.", connected: false, stands: true };
  }
}
