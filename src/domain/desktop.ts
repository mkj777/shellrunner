import type { SetupStatus } from "./types";

export const DESKTOP_ASKED = "desktop-asked";

/** Whether an installation that agreed before still owes the answer about the Claude desktop app. */
export const desktopPending = (status: SetupStatus) => status.consented && status.desktop.found && !status.desktop.confirmed && !status.desktop.disconnected;
