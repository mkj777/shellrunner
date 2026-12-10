import { useState } from "react";
import { openDialog, showError, useApp } from "../../app/store";
import { when } from "../../domain/limits";
import { call } from "../../infra/host";
import { Button } from "../../ui/Button";
import { SectionLabel, SettingRow, StatusDot } from "../../ui/Parts";
import { Switch } from "../../ui/Switch";
import { TextField } from "../../ui/TextField";

const failed = (e: unknown) => showError(String(e));

function Presence({ online, at }: { online: boolean; at: number }) {
  return (
    <span className="flex items-center gap-1.5">
      <StatusDot tone={online ? "ok" : "off"} />
      {online ? "online" : at ? `offline, last seen ${when(at)}` : "offline"}
    </span>
  );
}

async function pair() {
  try {
    const { address, code, qr } = await call<{ address: string; code: string; qr: string }>("remote.pair");
    openDialog({ kind: "pair", address, code, qr });
  } catch (e) {
    failed(e);
  }
}

export function DeviceSettings() {
  const { host } = useApp();
  const [code, setCode] = useState("");
  const [error, setError] = useState("");
  if (!host) return null;
  const { remote, peers } = host;
  const devices = host.devices.filter((d) => !d.linked);
  const add = () => {
    setError("");
    call("peer.add", { code })
      .then(() => setCode(""))
      .catch((e) => setError(String(e)));
  };

  return (
    <>
      <div className="divide-y divide-line">
        <SettingRow title="Remote access" hint={remote.error ?? (remote.address ? `Listening on ${remote.address}` : "Off. Reachable over Tailscale when on")}>
          <Switch label="Remote access" checked={remote.enabled} onChange={(on) => call("remote.enable", { on }).catch(failed)} />
        </SettingRow>
        <SettingRow title="New device" hint="A phone or another computer">
          <Button disabled={!remote.address} onClick={pair}>
            Pair a device
          </Button>
        </SettingRow>
      </div>

      {devices.length > 0 && (
        <section className="mt-5">
          <SectionLabel className="mb-1">May use this computer</SectionLabel>
          <div className="divide-y divide-line border-t border-line">
            {devices.map((d) => (
              <div key={d.id} data-device={d.id}>
                <SettingRow title={d.name} hint={<Presence online={d.online} at={d.lastUsed} />}>
                  <Button size="sm" onClick={() => call("remote.revoke", { device: d.id }).catch(failed)}>
                    Remove
                  </Button>
                </SettingRow>
              </div>
            ))}
          </div>
        </section>
      )}

      <section className="mt-5">
        <SectionLabel className="mb-1">Other computers</SectionLabel>
        <div className="divide-y divide-line border-t border-line">
          {peers.map((p) => (
            <div key={p.id} data-computer={p.id}>
              <SettingRow
                title={p.name}
                hint={
                  <>
                    <Presence online={p.online} at={p.lastSeen} />
                    {p.error?.includes("update") && <span>{p.error}</span>}
                  </>
                }
              >
                <Button size="sm" onClick={() => call("peer.remove", { peer: p.id }).catch(failed)}>
                  Remove
                </Button>
              </SettingRow>
            </div>
          ))}
          <div className="flex items-center gap-2 py-2">
            <TextField aria-label="Pairing code" inputMode="numeric" className="flex-1" placeholder="6-digit code of the other computer" value={code} onChange={(e) => setCode(e.currentTarget.value)} onKeyDown={(e) => e.key === "Enter" && add()} />
            <Button onClick={add}>Add computer</Button>
          </div>
          <p className="m-0 py-2 text-sm text-ink-muted">Both computers can then use each other's terminals and compare their setups, including MCP servers and their keys. Nothing is copied until you pick it. Remote access is switched on here for that, which keeps this computer awake.</p>
          {error && <p className="m-0 py-2 text-sm text-danger [overflow-wrap:anywhere]">{error}</p>}
        </div>
      </section>
    </>
  );
}
