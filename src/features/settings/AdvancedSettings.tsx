import { useEffect, useState } from "react";
import { restartEverything } from "../../app/session";
import { showError, useApp } from "../../app/store";
import { when } from "../../domain/limits";
import { keeperProblem } from "../../domain/settings";
import type { BackgroundStatus } from "../../domain/types";
import { call } from "../../infra/host";
import { Button } from "../../ui/Button";
import { SettingRow } from "../../ui/Parts";
import { Switch } from "../../ui/Switch";

const failed = (e: unknown) => showError(String(e));
const count = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`;

function BackgroundRows({ status }: { status: BackgroundStatus }) {
  const [busy, setBusy] = useState(false);
  const { host, keeper } = status;
  const restart = async () => {
    setBusy(true);
    await call("background.restart_host").catch(failed);
    setTimeout(() => setBusy(false), 2500);
  };
  const problem = keeperProblem(status);
  return (
    <div data-background className="divide-y divide-line">
      <SettingRow
        title="Session host"
        info="Restarting it keeps every terminal and agent running."
        value={`${host.version} \u00b7 pid ${host.pid} \u00b7 since ${when(host.since)}${host.stays ? ` \u00b7 stays because ${host.stays}` : ""}`}
      >
        <Button size="sm" disabled={busy} onClick={restart}>
          Restart
        </Button>
      </SettingRow>
      <SettingRow
        title="Terminal keeper"
        info="Holds the terminals while the session host restarts."
        value={!problem && `${keeper?.version} \u00b7 pid ${keeper?.pid} \u00b7 ${count(keeper?.terminals?.length ?? 0, "terminal")}, ${count(host.agents, "agent")} running`}
        warning={problem}
      >
        <Button size="sm" onClick={restartEverything}>
          Restart everything
        </Button>
      </SettingRow>
    </div>
  );
}

/** Claude in a terminal with few MCP servers, and the servers that run once for all sessions. */
function McpRows() {
  const { host } = useApp();
  const [servers, setServers] = useState<string[]>([]);
  useEffect(() => {
    call<string[]>("mcp.servers").then(setServers, () => setServers([]));
  }, []);
  if (!host) return null;
  const { leanMcp, sharedMcp } = host.settings;
  return (
    <div data-mcp className="divide-y divide-line">
      <SettingRow title="Lean terminals" info="Claude in a terminal starts with the shellrunner MCP server and the shared ones only. Applies to terminals opened from now on.">
        <Switch label="Lean terminals" checked={leanMcp} onChange={(on) => call("mcp.lean", { on }).catch(failed)} />
      </SettingRow>
      {servers.map((name) => (
        <SettingRow key={name} title={`Share ${name}`} info="This MCP server runs once for all sessions that use the lean config instead of once per session.">
          <Switch label={`Share ${name}`} checked={sharedMcp.includes(name)} onChange={(on) => call("mcp.share", { name, on }).catch(failed)} />
        </SettingRow>
      ))}
    </div>
  );
}

/** What is technical and rarely needed: the background processes and the MCP servers. */
export const AdvancedSettings = ({ background }: { background: BackgroundStatus | null }) => (
  <div className="divide-y divide-line">
    {background && <BackgroundRows status={background} />}
    <McpRows />
  </div>
);
