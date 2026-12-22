import type { BackgroundStatus, DesktopStatus, SetupStatus, State, TailscaleStatus } from "./types";

/** What the settings ask the host for besides its state; `null` until the answer is there. */
export interface SettingsStatus {
  setup: SetupStatus | null;
  desktop: DesktopStatus | null;
  background: BackgroundStatus | null;
  tailscale: TailscaleStatus | null;
}

/** The command that installs PowerShell 7 where it is missing. */
export const missingPowerShell = (setup: SetupStatus | null) => setup?.requirements.find((r) => r.name === "PowerShell 7" && !r.found)?.install ?? "";

export const keeperProblem = (background: BackgroundStatus | null) => (background && !background.keeper?.pid ? (background.keeper?.error ?? "Not running") : "");

/** Tailscale is missing although a group or remote control relies on it. */
export const tailscaleNeeded = (host: Pick<State, "remote" | "members">, tailscale: TailscaleStatus | null) => !!tailscale && tailscale.state !== "ready" && (host.remote.enabled || host.members.length > 0);

/** Which parts of the settings show a warning, so that it is noticed while they are closed. */
export function settingsWarnings(host: Pick<State, "remote" | "members" | "sync">, { setup, desktop, background, tailscale }: SettingsStatus) {
  const { remote, members, sync } = host;
  const advanced = !!keeperProblem(background);
  return {
    advanced,
    general: advanced || !!missingPowerShell(setup),
    accounts: false,
    agents: (!!setup && (!setup.consented || setup.missing.length > 0)) || desktop?.state === "failing",
    devices: !!remote.error || (sync.auto && !!sync.error) || sync.conflicts.length > 0 || sync.skipped.length > 0 || members.some(needsUpdate) || tailscaleNeeded(host, tailscale),
  };
}

export const needsUpdate = (member: { error: string | null }) => !!member.error?.includes("update");
