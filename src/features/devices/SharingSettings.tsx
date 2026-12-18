import { useEffect, useState } from "react";
import { openDialog, showError, useApp } from "../../app/store";
import { when } from "../../domain/limits";
import { call } from "../../infra/host";
import { Button } from "../../ui/Button";
import { SectionLabel, SettingRow } from "../../ui/Parts";
import { Switch } from "../../ui/Switch";

const failed = (e: unknown) => showError(String(e));

/** What the computers of the group share: their setups and their agents. */
export function SharingSettings() {
  const { host } = useApp();
  if (!host) return null;
  const { sync, settings, members } = host;
  const [servers, setServers] = useState<string[]>([]);
  useEffect(() => {
    call<string[]>("mcp.servers").then(setServers, () => setServers([]));
  }, []);
  const computers = members.some((m) => m.kind === "computer");
  const status = sync.error ?? (sync.last ? `Last synced ${when(sync.last)}` : undefined);
  const notes = [
    ...sync.conflicts.map((c) => ({ key: c.key, text: `Changed on both sides. Older one saved in ${c.saved}` })),
    ...sync.skipped.map((c) => ({ key: c.key, text: `Not copied: ${c.reason}` })),
  ];
  return (
    <section className="mt-5">
      <SectionLabel className="mb-1">Sharing</SectionLabel>
      <div className="divide-y divide-line border-t border-line">
        <SettingRow title="Setups" hint="Instructions, skills, plugins and MCP servers">
          <Button size="sm" disabled={!computers} onClick={() => openDialog({ kind: "compare" })}>
            Compare…
          </Button>
        </SettingRow>
        <SettingRow title="Sync automatically" hint={sync.auto ? status : undefined}>
          <Switch label="Sync automatically" checked={sync.auto} onChange={(on) => call("sync.auto", { on }).catch(failed)} />
        </SettingRow>
        <SettingRow title="Agents of other computers" hint="May message and read the agents here">
          <Switch label="Agents of other computers" checked={settings.agentsFromOthers} onChange={(on) => call("agents.allow", { on }).catch(failed)} />
        </SettingRow>
      </div>
      <SectionLabel className="mt-5 mb-1">MCP servers</SectionLabel>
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
      {notes.length > 0 && (
        <ul className="mt-3 mb-0 list-none divide-y divide-line border-t border-line p-0">
          {notes.map((n, i) => (
            <li key={i} data-sync-note className="py-1.5 text-sm [overflow-wrap:anywhere] select-text">
              <span className="font-mono text-xs">{n.key}</span>
              <div className="text-ink-muted">{n.text}</div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
