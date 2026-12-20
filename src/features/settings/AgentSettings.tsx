import { useEffect, useState } from "react";
import { ask, openDialog, showError, useApp } from "../../app/store";
import { when } from "../../domain/limits";
import type { Approval, DesktopStatus, SetupStatus } from "../../domain/types";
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

const DESKTOP_HINT: Record<DesktopStatus["state"], string> = {
  absent: "",
  off: "Set up shellrunner first",
  disconnected: "Disconnected. It stays so until you press Connect",
  failing: "Not working",
  waiting: "Waiting for Claude to load it. Restart the Claude app if it is open",
  connected: "Connected. It sees your agents and may pass on your yes",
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
      : status.state === "connected" && !status.confirmed
        ? "Connected, but it may not list or answer approvals until you allow it"
        : status.state === "off"
          ? (status.reason ?? DESKTOP_HINT.off)
          : DESKTOP_HINT[status.state];
  return (
    <section data-desktop className="mt-5">
      <div className="divide-y divide-line border-t border-line">
        <SettingRow title="Claude desktop app" hint={hint}>
          {status.state === "connected" && !status.confirmed && (
            <Button variant="primary" disabled={busy} onClick={() => change("desktop.allow")}>
              Allow
            </Button>
          )}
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

/** What waits for the user, the Claude desktop app, the agents started for the user and what was decided. */
export function AgentSettings() {
  const { host } = useApp();
  const [setup, setSetup] = useState<SetupStatus | null>(null);
  useEffect(() => {
    call<SetupStatus>("setup.status").then(setSetup, () => {});
  }, [host?.settings.consented]);
  if (!host) return null;
  const approvals = host.approvals ?? [];
  const record = host.record ?? [];
  const open = approvals.filter((a) => a.state === "open");
  const atOnce = open.filter((a) => a.kind !== "blocked");
  const decided = approvals.filter((a) => a.state !== "open").slice(0, 8);
  const steered = Object.entries(host.tabs).filter(([, t]) => t.level && !t.peer);
  return (
    <>
      <SetupNotice status={setup} />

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

      <DesktopRow />

      {steered.length > 0 && (
        <section data-started className="mt-5">
          <SectionLabel className="mb-1">Started agents</SectionLabel>
          <div className="divide-y divide-line border-t border-line">
            {steered.map(([id, t]) => (
              <SettingRow key={id} title={t.label} hint={t.task ?? undefined}>
                <Select label={`Level of ${t.label}`} value={t.level ?? 2} options={LEVELS} onChange={(level) => call("agents.level", { tab: id, level }).catch(failed)} />
              </SettingRow>
            ))}
          </div>
        </section>
      )}

      <McpSettings />

      {(decided.length > 0 || record.length > 0) && (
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
            {[...record]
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
      {host.settings.consented && <RemoveSetup />}
    </>
  );
}
