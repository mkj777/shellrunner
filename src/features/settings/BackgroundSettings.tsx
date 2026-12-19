import { useEffect, useState } from "react";
import { restartEverything } from "../../app/session";
import { showError } from "../../app/store";
import { when } from "../../domain/limits";
import { call } from "../../infra/host";
import { Button } from "../../ui/Button";
import { SectionLabel, SettingRow } from "../../ui/Parts";

type Background = {
  host: { version: string; pid: number; since: number; terminals: number; agents: number; stays: string | null };
  keeper: { version?: string; pid?: number; since?: number; terminals?: { tab: string; alive: boolean }[]; error?: string } | null;
};

export function BackgroundSettings() {
  const [status, setStatus] = useState<Background | null>(null);
  const [busy, setBusy] = useState(false);
  const refresh = () => call<Background>("background.status").then(setStatus, () => {});
  useEffect(() => {
    refresh();
    const timer = setInterval(refresh, 3000);
    return () => clearInterval(timer);
  }, []);
  if (!status) return null;
  const { host, keeper } = status;
  const restart = async () => {
    setBusy(true);
    await call("background.restart_host").catch((e) => showError(String(e)));
    setTimeout(() => setBusy(false), 2500);
  };
  return (
    <>
      <SectionLabel className="mt-6 mb-2">Background processes</SectionLabel>
      <div className="divide-y divide-line" data-background>
        <SettingRow title="Session host" hint={`Version ${host.version} \u00b7 pid ${host.pid} \u00b7 since ${when(host.since)}${host.stays ? ` \u00b7 stays because ${host.stays}` : ""}`}>
          <Button disabled={busy} onClick={restart}>
            Restart
          </Button>
        </SettingRow>
        <SettingRow
          title="Terminal keeper"
          hint={
            keeper?.pid
              ? `Version ${keeper.version} \u00b7 pid ${keeper.pid} \u00b7 holds ${keeper.terminals?.length ?? 0} terminal${keeper.terminals?.length === 1 ? "" : "s"}, ${host.agents} agent${host.agents === 1 ? "" : "s"} running`
              : (keeper?.error ?? "Not running")
          }
        >
          <Button onClick={restartEverything}>Restart everything</Button>
        </SettingRow>
      </div>
      <p className="mt-2 text-xs text-ink-faint">Restarting the session host keeps every terminal and agent running.</p>
    </>
  );
}
