import { openDialog, showError, useApp } from "../../app/store";
import { when } from "../../domain/limits";
import { call } from "../../infra/host";
import { Button } from "../../ui/Button";
import { SectionLabel, SettingRow, Warning } from "../../ui/Parts";
import { Switch } from "../../ui/Switch";

const failed = (e: unknown) => showError(String(e));

/** What the computers of the group share: their setups and their agents. */
export function SharingSettings() {
  const { host } = useApp();
  if (!host) return null;
  const { sync, settings, members } = host;
  const computers = members.some((m) => m.kind === "computer");
  const notes = [
    ...sync.conflicts.map((c) => ({ key: c.key, text: `Changed on both sides. Older one saved in ${c.saved}` })),
    ...sync.skipped.map((c) => ({ key: c.key, text: `Not copied: ${c.reason}` })),
  ];
  return (
    <section className="mt-3">
      <SectionLabel className="mb-1">Sharing</SectionLabel>
      <div className="divide-y divide-line border-t border-line">
        <SettingRow title="Setups" info="Compare instructions, skills, plugins and MCP servers with another computer.">
          <Button size="sm" disabled={!computers} onClick={() => openDialog({ kind: "compare" })}>
            Compare…
          </Button>
        </SettingRow>
        <SettingRow title="Sync automatically" value={sync.auto && !sync.error && sync.last && `Last synced ${when(sync.last)}`} warning={sync.auto && sync.error}>
          <Switch label="Sync automatically" checked={sync.auto} onChange={(on) => call("sync.auto", { on }).catch(failed)} />
        </SettingRow>
        <SettingRow title="Agents of other computers" info="They may message and read the agents here.">
          <Switch label="Agents of other computers" checked={settings.agentsFromOthers} onChange={(on) => call("agents.allow", { on }).catch(failed)} />
        </SettingRow>
      </div>
      {notes.length > 0 && (
        <ul className="m-0 list-none divide-y divide-line border-t border-line p-0">
          {notes.map((n, i) => (
            <li key={i} data-sync-note className="py-1.5 text-sm [overflow-wrap:anywhere] select-text">
              <span className="font-mono text-xs">{n.key}</span>
              <Warning>{n.text}</Warning>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
