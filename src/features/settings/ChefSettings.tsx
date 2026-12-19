import { showError, useApp } from "../../app/store";
import { when } from "../../domain/limits";
import type { Approval, State } from "../../domain/types";
import { call } from "../../infra/host";
import { Button } from "../../ui/Button";
import { SectionLabel, SettingRow } from "../../ui/Parts";
import { Select } from "../../ui/Select";
import { Switch } from "../../ui/Switch";

const failed = (e: unknown) => showError(String(e));
const LEVELS = [
  { value: 1, text: "Read" },
  { value: 2, text: "Build" },
];
const DECIDED: Record<string, string> = { approved: "approved", denied: "denied", done: "done", expired: "expired" };

const decide = (ids: string[], approve: boolean) => call("approvals.decide", { ids, approve }).catch(failed);

/** The local terminals an agent runs in, by the name the user knows them by. */
function agentTabs(host: State) {
  return host.workspaces
    .filter((w) => !w.peer)
    .flatMap((w) =>
      Object.entries(host.tabs)
        .filter(([, t]) => t.agent && !t.peer)
        .filter(([id]) => JSON.stringify(w.root).includes(`"${id}"`))
        .map(([id, t]) => ({ value: id, text: t.name ? `${w.name} · ${t.name}` : w.name })),
    );
}

function OpenApproval({ a }: { a: Approval }) {
  return (
    <li data-approval={a.id} className="py-2">
      <div className="flex items-baseline gap-2">
        <span className="font-mono text-xs text-ink-muted">{a.id}</span>
        <span className="min-w-0 flex-1 truncate font-medium">{a.action}</span>
        <span className="shrink-0 text-sm text-ink-muted">{a.workspace}</span>
      </div>
      <pre className="my-1 max-h-48 overflow-auto rounded-xs bg-field px-2 py-1 font-mono text-xs whitespace-pre-wrap select-text">{a.commands.join("\n")}</pre>
      {(a.reason || a.ci) && <div className="text-sm text-ink-muted">{[a.reason, a.ci && `Checks: ${a.ci}`].filter(Boolean).join(" · ")}</div>}
      <div className="mt-1.5 flex gap-2">
        <Button size="sm" variant="primary" onClick={() => decide([a.id], true)}>
          Approve
        </Button>
        <Button size="sm" onClick={() => decide([a.id], false)}>
          Deny
        </Button>
      </div>
    </li>
  );
}

/** The chef mode: who steers, what waits for the user, and what was decided. */
export function ChefSettings() {
  const { host } = useApp();
  if (!host?.chef) return null;
  const chef = host.chef;
  const tabs = agentTabs(host);
  const open = chef.approvals.filter((a) => a.state === "open");
  const atOnce = open.filter((a) => a.kind !== "blocked");
  const decided = chef.approvals.filter((a) => a.state !== "open").slice(0, 8);
  const steered = Object.entries(host.tabs).filter(([, t]) => t.level && !t.peer);
  const chosen = chef.tab && tabs.some((t) => t.value === chef.tab) ? chef.tab : "";
  return (
    <>
      <div className="divide-y divide-line">
        <SettingRow title="Chef mode" hint={chef.on && !chef.active ? "No agent runs in the chosen session" : "Its agents ask you before they publish"}>
          <Switch label="Chef mode" checked={chef.on} onChange={(on) => call("chef.set", { on }).catch(failed)} />
        </SettingRow>
        <SettingRow title="Chef session">
          {tabs.length ? (
            <Select label="Chef session" value={chosen} options={chosen ? tabs : [{ value: "", text: "Choose…" }, ...tabs]} onChange={(tab) => tab && call("chef.set", { tab }).catch(failed)} />
          ) : (
            <span className="text-sm text-ink-muted">No agent runs</span>
          )}
        </SettingRow>
        <SettingRow title="Chat session" hint="The Claude desktop app talks to the chef and may pass on your yes">
          <Switch label="Chat session" checked={chef.chat} onChange={(chat) => call("chef.set", { chat }).catch(failed)} />
        </SettingRow>
      </div>

      <section data-approvals className="mt-5">
        <div className="mb-1 flex items-center justify-between">
          <SectionLabel>Waiting for you · {open.length}</SectionLabel>
          {atOnce.length > 1 && (
            <Button size="sm" onClick={() => decide(atOnce.map((a) => a.id), true)}>
              Approve all
            </Button>
          )}
        </div>
        {open.length ? (
          <ul className="m-0 list-none divide-y divide-line border-t border-line p-0">
            {open.map((a) => (
              <OpenApproval key={a.id} a={a} />
            ))}
          </ul>
        ) : (
          <p className="m-0 border-t border-line py-2 text-sm text-ink-muted">Nothing waits.</p>
        )}
      </section>

      {steered.length > 0 && (
        <section data-steered className="mt-5">
          <SectionLabel className="mb-1">Steered agents</SectionLabel>
          <div className="divide-y divide-line border-t border-line">
            {steered.map(([id, t]) => (
              <SettingRow key={id} title={t.label} hint={t.task ?? undefined}>
                <Select label={`Level of ${t.label}`} value={t.level ?? 2} options={LEVELS} onChange={(level) => call("chef.level", { tab: id, level }).catch(failed)} />
              </SettingRow>
            ))}
          </div>
        </section>
      )}

      {(decided.length > 0 || chef.record.length > 0) && (
        <section data-record className="mt-5">
          <SectionLabel className="mb-1">Record</SectionLabel>
          <ul className="m-0 list-none divide-y divide-line border-t border-line p-0 text-sm">
            {decided.map((a) => (
              <li key={a.id} className="flex gap-2 py-1.5">
                <span className="font-mono text-xs text-ink-muted">{a.id}</span>
                <span className="min-w-0 flex-1 truncate">{a.action}</span>
                <span className="shrink-0 text-ink-muted">{DECIDED[a.state]}</span>
              </li>
            ))}
            {[...chef.record]
              .reverse()
              .slice(0, 20)
              .map((e, i) => (
                <li key={i} className="flex gap-2 py-1.5">
                  <span className="shrink-0 font-mono text-xs text-ink-faint">{when(e.at)}</span>
                  <span className="min-w-0 flex-1 truncate">
                    {e.agent && <span className="text-ink-muted">{e.agent}: </span>}
                    {e.what}
                  </span>
                  <span className="shrink-0 font-mono text-xs text-ink-muted">{e.by}</span>
                </li>
              ))}
          </ul>
        </section>
      )}
    </>
  );
}
