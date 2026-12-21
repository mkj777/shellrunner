import { useEffect, useState } from "react";
import { ask, openDialog, showError, useApp } from "../../app/store";
import type { DesktopStatus, SetupStatus } from "../../domain/types";
import { call } from "../../infra/host";
import { Button } from "../../ui/Button";
import { SectionLabel, SettingRow } from "../../ui/Parts";
import { Switch } from "../../ui/Switch";

const failed = (e: unknown) => showError(String(e));
const DESKTOP_HINT: Record<DesktopStatus["state"], string> = {
  absent: "",
  off: "Set up shellrunner first",
  disconnected: "Disconnected. It stays so until you press Connect",
  failing: "Not working",
  waiting: "Waiting for Claude to load it. Restart the Claude app if it is open",
  connected: "Connected. It sees your agents and hands out tasks",
};

/** The Claude desktop app: connected by itself, with a way to disconnect for good. */
function DesktopRow() {
  const [status, setStatus] = useState<DesktopStatus | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    const refresh = () => call<DesktopStatus>("desktop.status").then(setStatus, () => {});
    refresh();
    const timer = setInterval(refresh, 3000);
    return () => clearInterval(timer);
  }, []);
  if (!status || status.state === "absent") return null;
  const change = (method: string) => {
    setBusy(true);
    call<DesktopStatus>(method)
      .then(setStatus)
      .catch(failed)
      .finally(() => setBusy(false));
  };
  const hint =
    status.state === "failing"
      ? `Not working: ${status.reason}`
      : status.state === "off"
        ? (status.reason ?? DESKTOP_HINT.off)
        : DESKTOP_HINT[status.state];
  return (
    <section data-desktop className="mt-5">
      <div className="divide-y divide-line border-t border-line">
        <SettingRow title="Claude desktop app" hint={hint}>
          {status.disconnected || status.state === "failing" ? (
            <Button variant="primary" disabled={busy || status.state === "off"} onClick={() => change("desktop.add")}>
              Connect
            </Button>
          ) : (
            status.state !== "off" && (
              <Button disabled={busy} onClick={() => change("desktop.remove")}>
                Disconnect
              </Button>
            )
          )}
        </SettingRow>
      </div>
    </section>
  );
}

/** Says that agents cannot report yet, or that hooks or tools are missing, with the button that fixes it. */
function SetupNotice({ status }: { status: SetupStatus | null }) {
  if (!status) return null;
  const set = () => call<SetupStatus>("setup.status").then((s) => openDialog({ kind: "setup", status: s, onSkip: () => {} }));
  if (!status.consented) {
    return (
      <SettingRow title="Agents cannot report yet" hint="shellrunner has not set up the hooks and tools in your agent accounts">
        <Button variant="primary" onClick={set}>
          Set up
        </Button>
      </SettingRow>
    );
  }
  if (status.missing.length === 0) return null;
  return (
    <SettingRow title="Something is missing" hint={`Hooks or tools are missing in ${status.missing.join(", ")}`}>
      <Button variant="primary" onClick={() => call("setup.consent").catch(failed)}>
        Set up again
      </Button>
    </SettingRow>
  );
}

/** Claude in a terminal with few MCP servers, and the servers that run once for all sessions. */
function McpSettings() {
  const { host } = useApp();
  const [servers, setServers] = useState<string[]>([]);
  useEffect(() => {
    call<string[]>("mcp.servers").then(setServers, () => setServers([]));
  }, []);
  if (!host) return null;
  const { settings } = host;
  return (
    <section data-mcp className="mt-5">
      <SectionLabel className="mb-1">MCP servers</SectionLabel>
      <div className="divide-y divide-line border-t border-line">
        <SettingRow title="Lean terminals" hint="Claude in a terminal starts with the shellrunner server and the shared ones only. Applies to terminals opened from now on">
          <Switch label="Lean terminals" checked={settings.leanMcp} onChange={(on) => call("mcp.lean", { on }).catch(failed)} />
        </SettingRow>
        {servers.map((name) => (
          <SettingRow key={name} title={`Share ${name}`} hint="Runs once for all sessions that use the lean config instead of once per session">
            <Switch label={`Share ${name}`} checked={settings.sharedMcp.includes(name)} onChange={(on) => call("mcp.share", { name, on }).catch(failed)} />
          </SettingRow>
        ))}
      </div>
    </section>
  );
}

/** Takes shellrunner's hooks and tools out of the accounts, after one question. */
function RemoveSetup() {
  const remove = async () => {
    if (await ask("Remove the setup?", "Agents can no longer report, hand over or talk to each other until you set shellrunner up again. Your files stay.", "Remove")) await call("setup.remove").catch(failed);
  };
  return (
    <section className="mt-5">
      <div className="divide-y divide-line border-t border-line">
        <SettingRow title="Agent setup" hint="Hooks and tools in your agent accounts">
          <Button onClick={remove}>Remove</Button>
        </SettingRow>
      </div>
    </section>
  );
}

/** The setup of the agent accounts, the Claude desktop app and the MCP servers. */
export function AgentSettings() {
  const { host } = useApp();
  const [setup, setSetup] = useState<SetupStatus | null>(null);
  useEffect(() => {
    call<SetupStatus>("setup.status").then(setSetup, () => {});
  }, [host?.settings.consented]);
  if (!host) return null;
  return (
    <>
      <SetupNotice status={setup} />
      <DesktopRow />
      <McpSettings />
      {host.settings.consented && <RemoveSetup />}
    </>
  );
}
