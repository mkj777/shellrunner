import { useCallback, useEffect, useState } from "react";
import { useApp } from "../../app/store";
import type { SettingsStatus } from "../../domain/settings";
import type { SetupStatus } from "../../domain/types";
import { call } from "../../infra/host";

const POLLED = { desktop: "desktop.status", background: "background.status", tailscale: "tailscale.status" } as const;

/** Asks for every tab at once, and again while the settings are open, so that a closed tab can show its warning. */
export function useSettingsStatus() {
  const consented = useApp().host?.settings.consented;
  const [status, setStatus] = useState<SettingsStatus>({ setup: null, desktop: null, background: null, tailscale: null });
  const update = useCallback((part: Partial<SettingsStatus>) => setStatus((s) => ({ ...s, ...part })), []);
  const readSetup = useCallback(() => call<SetupStatus>("setup.status").then((setup) => update({ setup }), () => {}), [update]);
  useEffect(() => void readSetup(), [consented, readSetup]);
  useEffect(() => {
    const refresh = () => {
      for (const [part, method] of Object.entries(POLLED)) call(method).then((answer) => update({ [part]: answer }), () => {});
    };
    refresh();
    const timer = setInterval(refresh, 3000);
    return () => clearInterval(timer);
  }, [update]);
  return { status, update, readSetup };
}
