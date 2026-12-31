import { useState } from "react";
import { ask, openDialog, showError, useApp } from "../../app/store";
import type { SettingsStatus } from "../../domain/settings";
import type { Cli, CliKind, DesktopStatus, SetupStatus } from "../../domain/types";
import { call } from "../../infra/host";
import { NAMES, ProviderIcon } from "../../ui/brand/ProviderIcon";
import { Button } from "../../ui/Button";
import { cn } from "../../ui/cn";
import { SectionLabel, SettingRow } from "../../ui/Parts";

const failed = (e: unknown) => showError(String(e));

const COLORED: CliKind[] = ["codex", "antigravity"];

const DESKTOP: Record<Exclude<DesktopStatus["state"], "absent">, { value?: string; info: string }> = {
  off: { value: "Set up shellrunner first", info: "Once connected, it sees your agents and hands out tasks." },
  disconnected: { value: "Disconnected", info: "It stays disconnected until you press Connect." },
  failing: { info: "Once connected, it sees your agents and hands out tasks." },
  waiting: { value: "Waiting for Claude", info: "Claude has to load it. Restart the Claude app if it is open." },
  connected: { value: "Connected", info: "It sees your agents and hands out tasks." },
};

/** The Claude desktop app: connected by itself, with a way to disconnect for good. */
function DesktopRow({ status, onChange }: { status: DesktopStatus | null; onChange: (status: DesktopStatus) => void }) {
  const [busy, setBusy] = useState(false);
  if (!status || status.state === "absent") return null;
  const change = (method: string) => {
    setBusy(true);
    call<DesktopStatus>(method)
      .then(onChange)
      .catch(failed)
      .finally(() => setBusy(false));
  };
  const { value, info } = DESKTOP[status.state];
  const failing = status.state === "failing";
  return (
    <div data-desktop>
      <SettingRow title="Claude desktop app" info={info} value={(status.state === "off" && status.reason) || value} warning={failing && `Not working: ${status.reason}`}>
        {status.disconnected || failing ? (
          <Button size="sm" variant="primary" disabled={busy || status.state === "off"} onClick={() => change("desktop.add")}>
            Connect
          </Button>
        ) : (
          status.state !== "off" && (
            <Button size="sm" disabled={busy} onClick={() => change("desktop.remove")}>
              Disconnect
            </Button>
          )
        )}
      </SettingRow>
    </div>
  );
}

/** Hooks and tools in the agent accounts: whether they are there, and the button that adds or removes them. */
function SetupRow({ status, readSetup }: { status: SetupStatus | null; readSetup: () => void }) {
  const consented = useApp().host?.settings.consented;
  const setUp = () => call<SetupStatus>("setup.status").then((s) => openDialog({ kind: "setup", status: s, onSkip: () => {} }));
  const again = () => call("setup.consent").then(readSetup, failed);
  const remove = async () => {
    if (await ask("Remove the setup?", "Agents stop reporting, handing over and messaging each other. Your files stay.", "Remove")) await call("setup.remove").catch(failed);
  };
  const missing = status?.consented ? status.missing : [];
  const unset = !!status && !status.consented;
  if (!unset && !consented) return null;
  return (
    <SettingRow
      title="Agent setup"
      info="Hooks and tools in your agent accounts, with which agents report, hand over and talk to each other."
      warning={unset ? "Agents cannot report yet" : missing.length > 0 && `Hooks or tools are missing in ${missing.join(", ")}`}
    >
      {unset && (
        <Button size="sm" variant="primary" onClick={setUp}>
          Set up
        </Button>
      )}
      {missing.length > 0 && (
        <Button size="sm" variant="primary" onClick={again}>
          Set up again
        </Button>
      )}
      {consented && (
        <Button size="sm" onClick={remove}>
          Remove
        </Button>
      )}
    </SettingRow>
  );
}

/** The agent CLIs installed on this computer. */
function Installed({ clis }: { clis: Cli[] }) {
  return (
    <div data-clis className="py-2">
      <div>Installed</div>
      {clis.map(({ kind, version }) => (
        <div key={kind} data-cli={kind} className="flex min-h-7 items-center gap-2.5">
          <ProviderIcon provider={kind} size={16} className={cn(!COLORED.includes(kind) && "brightness-0 invert")} />
          <span className="flex-1">{kind === "claude" ? "Claude Code" : NAMES[kind]}</span>
          <span className="font-mono text-xs text-ink-muted select-text">{version}</span>
        </div>
      ))}
    </div>
  );
}

interface Props {
  status: SettingsStatus;
  update: (part: Partial<SettingsStatus>) => void;
  readSetup: () => void;
}

export function AgentSettings({ status, update, readSetup }: Props) {
  const clis = useApp().host?.clis;
  return (
    <div className="mt-4 divide-y divide-line">
      <SectionLabel className="flex min-h-8 items-center">Agents</SectionLabel>
      <SetupRow status={status.setup} readSetup={readSetup} />
      <DesktopRow status={status.desktop} onChange={(desktop) => update({ desktop })} />
      {!!clis?.length && <Installed clis={clis} />}
    </div>
  );
}
