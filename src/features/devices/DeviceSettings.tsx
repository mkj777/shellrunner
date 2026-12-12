import { useState } from "react";
import { openDialog, showError, useApp } from "../../app/store";
import { when } from "../../domain/limits";
import { call } from "../../infra/host";
import { Button } from "../../ui/Button";
import { RenameInput } from "../../ui/RenameInput";
import { SectionLabel, SettingRow, StatusDot } from "../../ui/Parts";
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

async function invite() {
  try {
    const { address, code, qr } = await call<{ address: string; code: string; qr: string }>("group.invite");
    openDialog({ kind: "pair", address, code, qr });
  } catch (e) {
    failed(e);
  }
}

export function DeviceSettings() {
  const { host } = useApp();
  const [code, setCode] = useState("");
  const [error, setError] = useState("");
  const [joining, setJoining] = useState(false);
  if (!host) return null;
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
        <SettingRow title="Remote control" hint={remote.error ?? (remote.address ? `Listening on ${remote.address}` : "Over Tailscale")}>
          <Switch label="Remote control" checked={remote.enabled} onChange={(on) => call("remote.enable", { on }).catch(failed)} />
        </SettingRow>
      </div>

      <section className="mt-5">
        <div className="flex items-center justify-between gap-2 pb-1.5">
          <SectionLabel>Your group</SectionLabel>
          <Button size="sm" onClick={invite}>
            Add a device
          </Button>
        </div>
        <div className="divide-y divide-line border-t border-line">
          <div data-member="self">
            <SettingRow title={<Name name={host.computer ?? ""} save={rename} />} hint="This computer">
              {grouped && (
                <Button size="sm" onClick={() => call("group.leave").catch(failed)}>
                  Leave
                </Button>
              )}
            </SettingRow>
          </div>
          {members.map((m) => (
            <div key={m.id} data-member={m.kind}>
              <SettingRow
                title={<Name name={m.name} save={(name) => call("group.rename", { member: m.id, name }).catch(failed)} />}
                hint={
                  <>
                    <Presence online={m.online} at={m.lastSeen} />
                    {m.error?.includes("update") && <span>{m.error}</span>}
                  </>
                }
              >
                <Button size="sm" onClick={() => call("group.remove", { member: m.id }).catch(failed)}>
                  Remove
                </Button>
              </SettingRow>
            </div>
          ))}
          {!grouped && (
            <>
              <div className="flex items-center gap-2 py-2">
                <TextField aria-label="Pairing code" inputMode="numeric" className="flex-1" placeholder="6-digit code from a device in a group" value={code} onChange={(e) => setCode(e.currentTarget.value)} onKeyDown={(e) => e.key === "Enter" && !joining && join()} />
                <Button disabled={joining} onClick={join}>
                  Join group
                </Button>
              </div>
              <p className="m-0 py-2 text-xs text-ink-muted">The group can control this computer's terminals, compare setups with their MCP keys and message its agents.</p>
            </>
          )}
          {error && <p className="m-0 py-2 text-sm text-danger [overflow-wrap:anywhere]">{error}</p>}
        </div>
      </section>

      <SharingSettings />
    </>
  );
}
