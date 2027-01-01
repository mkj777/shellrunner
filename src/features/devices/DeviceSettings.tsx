import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Copy } from "lucide";
import { useState } from "react";
import { showScreens } from "../../app/commands";
import { openDialog, showError, useApp } from "../../app/store";
import { when } from "../../domain/limits";
import { needsUpdate, tailscaleNeeded } from "../../domain/settings";
import type { TailscaleStatus } from "../../domain/types";
import { call } from "../../infra/host";
import { Button, IconButton } from "../../ui/Button";
import { RenameInput } from "../../ui/RenameInput";
import { Kbd, SectionLabel, SettingRow, StatusDot, Warning } from "../../ui/Parts";
import { Switch } from "../../ui/Switch";
import { TextField } from "../../ui/TextField";
import { SharingSettings } from "./SharingSettings";

const failed = (e: unknown) => showError(String(e));

/** A device name that is renamed by clicking it. */
function Name({ name, save }: { name: string; save: (name: string) => void }) {
  const [value, setValue] = useState<string | null>(null);
  if (value === null)
    return (
      <button type="button" title="Rename" className="max-w-full truncate rounded-sm text-left hover:underline focus-ring" onClick={() => setValue(name)}>
        {name}
      </button>
    );
  return (
    <RenameInput
      value={value}
      onChange={setValue}
      onDone={(keep) => {
        setValue(null);
        if (keep && value !== name) save(value);
      }}
    />
  );
}

function Presence({ online, at }: { online: boolean; at: number }) {
  return (
    <span className="flex items-center gap-1.5">
      <StatusDot tone={online ? "ok" : "off"} />
      {online ? "online" : at ? `offline, last seen ${when(at)}` : "offline"}
    </span>
  );
}

const TAILSCALE = {
  ready: { value: "Ready", todo: "" },
  off: { value: "Not running", todo: "Start Tailscale on this computer and sign in." },
  missing: { value: "Not installed", todo: "To connect devices, install Tailscale on this computer." },
};

/** Without Tailscale no device can be connected, so what to do then is always visible. */
function TailscaleRow({ status, needed }: { status: TailscaleStatus | null; needed: boolean }) {
  if (!status) return null;
  const { value, todo } = TAILSCALE[status.state];
  return (
    <div data-tailscale>
      <SettingRow
        title="Tailscale"
        info="Every other device needs Tailscale too, the iPhone app included, signed in to the same Tailscale account."
        value={
          <span className="flex items-center gap-1.5">
            <StatusDot tone={status.state === "ready" ? "ok" : needed ? "warn" : "off"} />
            {value}
          </span>
        }
      />
      {todo && (
        <div className="flex flex-wrap items-center gap-2 pb-2">
          {needed ? <Warning>{todo}</Warning> : <p className="m-0 text-sm text-ink-muted">{todo}</p>}
          {status.state === "missing" && (
            <>
              <Kbd>{status.install}</Kbd>
              <IconButton label="Copy command" icon={Copy} size="sm" onClick={() => writeText(status.install)} />
            </>
          )}
        </div>
      )}
    </div>
  );
}

async function invite() {
  try {
    const { address, code, qr } = await call<{ address: string; code: string; qr: string }>("group.invite");
    openDialog({ kind: "pair", address, code, qr });
  } catch (e) {
    failed(e);
  }
}

export function DeviceSettings({ tailscale }: { tailscale: TailscaleStatus | null }) {
  const { host } = useApp();
  const [code, setCode] = useState("");
  const [error, setError] = useState("");
  const [joining, setJoining] = useState(false);
  if (!host) return null;
  const blocked = !!tailscale && tailscale.state !== "ready";
  const { remote, members } = host;
  const join = () => {
    setError("");
    setJoining(true);
    call("group.join", { code })
      .then(() => setCode(""))
      .catch((e) => setError(String(e)))
      .finally(() => setJoining(false));
  };

  const grouped = members.length > 0;
  const rename = (name: string) => call("computer.rename", { name }).catch(failed);

  return (
    <>
      <div className="divide-y divide-line">
        <TailscaleRow status={tailscale} needed={tailscaleNeeded(host, tailscale)} />
        <SettingRow title="Remote control" info="Your other devices use the terminals here, over Tailscale." value={!remote.error && remote.address && `Listening on ${remote.address}`} warning={remote.error}>
          <Switch label="Remote control" checked={remote.enabled} onChange={(on) => call("remote.enable", { on }).catch(failed)} />
        </SettingRow>
      </div>

      <section className="mt-3">
        <div className="flex items-center justify-between gap-2 pb-1.5">
          <SectionLabel>Your group</SectionLabel>
          <Button size="sm" disabled={blocked} onClick={invite}>
            Add a device
          </Button>
        </div>
        <div className="divide-y divide-line border-t border-line">
          <div data-member="self">
            <SettingRow title={<Name name={host.computer ?? ""} save={rename} />} value="This computer">
              {grouped && (
                <Button size="sm" onClick={() => call("group.leave").catch(failed)}>
                  Leave
                </Button>
              )}
            </SettingRow>
          </div>
          {members.map((m) => {
            const peer = host.peers.find((p) => p.id === m.id && p.online && p.windows);
            return (
            <div key={m.id} data-member={m.kind}>
              <SettingRow
                title={<Name name={m.name} save={(name) => call("group.rename", { member: m.id, name }).catch(failed)} />}
                value={<Presence online={m.online} at={m.lastSeen} />}
                warning={needsUpdate(m) && m.error}
              >
                {peer && (
                  <Button size="sm" onClick={() => showScreens(peer)}>
                    Show screens
                  </Button>
                )}
                <Button size="sm" onClick={() => call("group.remove", { member: m.id }).catch(failed)}>
                  Remove
                </Button>
              </SettingRow>
            </div>
            );
          })}
          {!grouped && (
            <div className="py-2">
              <div className="flex items-center gap-2">
                <TextField aria-label="Pairing code" inputMode="numeric" className="flex-1" placeholder="6-digit code from a device in a group" value={code} onChange={(e) => setCode(e.currentTarget.value)} onKeyDown={(e) => e.key === "Enter" && !joining && !blocked && join()} />
                <Button disabled={joining || blocked} onClick={join}>
                  Join group
                </Button>
              </div>
              <p className="mt-1.5 mb-0 text-xs text-ink-muted">The group can control this computer's terminals, compare setups with their MCP keys and message its agents.</p>
            </div>
          )}
          {error && <p className="m-0 py-2 text-sm text-danger [overflow-wrap:anywhere]">{error}</p>}
        </div>
      </section>

      <SharingSettings />
    </>
  );
}
