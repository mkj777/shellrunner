import { useEffect, useState } from "react";
import { showError, useApp } from "../../app/store";
import { call } from "../../infra/host";
import { SettingRow } from "../../ui/Parts";
import { Switch } from "../../ui/Switch";

const failed = (e: unknown) => showError(String(e));

/** What is technical and rarely needed: Claude in a terminal with few MCP servers, and the servers that run once for all sessions. */
export function AdvancedSettings() {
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
