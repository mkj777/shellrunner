import { openDialog, showError, useApp } from "../../app/store";
import { when } from "../../domain/limits";
import { call } from "../../infra/host";
import { Button } from "../../ui/Button";
import { SectionLabel, SettingRow } from "../../ui/Parts";
import { Switch } from "../../ui/Switch";

const SYNCED = ["CLAUDE.md", "Subagents", "Commands", "Skills", "Output styles", "AGENTS.md", "Codex skills", "MCP servers", "Plugins", "Marketplaces", "Codex MCP servers", "Codex plugins", "Codex marketplaces"];

const failed = (e: unknown) => showError(String(e));

export function SyncSettings() {
  const { host } = useApp();
  if (!host) return null;
  const s = host.sync;
  const status = s.error ?? (s.last ? `Last synced ${when(s.last)}` : "Waiting for a computer");
  const notes = [
    ...s.conflicts.map((c) => ({ key: c.key, text: `Changed on both sides. Older one saved in ${c.saved}` })),
    ...s.skipped.map((c) => ({ key: c.key, text: `Not copied: ${c.reason}` })),
  ];
  return (
    <>
      <div className="divide-y divide-line">
        <SettingRow title="Share setup" hint="Lets the computers of your group compare. Joining a group switches it on">
          <Switch label="Share setup" checked={s.on} onChange={(on) => call("sync.enable", { on }).catch(failed)} />
        </SettingRow>
        <SettingRow title="Compare" hint="Search, see the differences, pick what to copy">
          <Button variant="primary" onClick={() => openDialog({ kind: "compare" })}>
            Compare…
          </Button>
        </SettingRow>
        <SettingRow title="Sync automatically" hint={s.auto ? status : "Off. Nothing is copied by itself"}>
          <Switch label="Sync automatically" checked={s.auto} disabled={!s.on} onChange={(on) => call("sync.auto", { on }).catch(failed)} />
        </SettingRow>
      </div>

      <section className="mt-5">
        <SectionLabel className="mb-2">Travels</SectionLabel>
        <ul className="m-0 flex list-none flex-wrap gap-1.5 p-0">
          {SYNCED.map((name) => (
            <li key={name} className="rounded-xs border border-line-strong px-1.5 py-0.5 font-mono text-micro">
              {name}
            </li>
          ))}
        </ul>
        <p className="mt-2 mb-0 text-sm text-ink-muted">MCP servers travel with the keys written in them. Logins, history, hooks and other settings stay here.</p>
      </section>

      {notes.length > 0 && (
        <section className="mt-5">
          <SectionLabel className="mb-1">Needs a look</SectionLabel>
          <ul className="m-0 list-none divide-y divide-line border-t border-line p-0">
            {notes.map((n, i) => (
              <li key={i} data-sync-note className="py-1.5 text-sm [overflow-wrap:anywhere] select-text">
                <span className="font-mono text-xs">{n.key}</span>
                <div className="text-ink-muted">{n.text}</div>
              </li>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}
