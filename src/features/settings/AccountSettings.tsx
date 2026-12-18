import { openDialog, useApp } from "../../app/store";
import type { Account } from "../../domain/types";
import { call } from "../../infra/host";
import { Button } from "../../ui/Button";
import { ProviderIcon } from "../../ui/brand/ProviderIcon";
import { Select } from "../../ui/Select";
import { Switch } from "../../ui/Switch";
import { SettingRow } from "../../ui/Parts";
import { TextField } from "../../ui/TextField";

const RESERVES = [0, 10, 25, 50].map((n) => ({ value: n, text: `${n} %` }));

const COLUMNS = "grid grid-cols-[1fr_5rem_6rem] items-center gap-3";

function AccountRow({ account }: { account: Account }) {
  const set = (patch: object) => call("account.set", { account: account.id, ...patch });
  const rename = (name: string) => name.trim() !== account.name && set({ name: name.trim() });
  return (
    <div className={`${COLUMNS} min-h-11 py-1.5`}>
      <div className="flex min-w-0 items-center gap-2.5">
        <ProviderIcon provider={account.kind} size={16} />
        <TextField
          key={account.name}
          aria-label={`Name of ${account.id}`}
          className="flex-1"
          defaultValue={account.name}
          onBlur={(e) => rename(e.currentTarget.value)}
          onKeyDown={(e) => e.key === "Enter" && rename(e.currentTarget.value)}
        />
      </div>
      <span className="flex justify-center">
        <Switch label={`Show ${account.id}`} checked={!account.hidden} onChange={(on) => set({ hidden: !on })} />
      </span>
      <span className="flex justify-center">
        <Switch label={`${account.id} takes over`} checked={account.takesOver} onChange={(takesOver) => set({ takesOver })} />
      </span>
    </div>
  );
}

export function AccountSettings() {
  const { host } = useApp();
  if (!host) return null;
  return (
    <>
      {host.accounts.length ? (
        <div className="divide-y divide-line">
          <div className={`${COLUMNS} pb-1.5`}>
            <span className="label-mono">Account</span>
            <span className="label-mono text-center">Sidebar</span>
            <span className="label-mono text-center whitespace-nowrap">Takes over</span>
          </div>
          {host.accounts.map((a) => (
            <AccountRow key={a.id} account={a} />
          ))}
        </div>
      ) : (
        <p className="m-0 text-ink-muted">No account yet.</p>
      )}
      {host.accounts.some((a) => a.kind === "claude") && (
        <div data-main-account className="mt-4 divide-y divide-line border-t border-line">
          <SettingRow title="Main account" hint="Used last: new tasks and takeovers go to the other accounts first.">
            <Select
              label="Main account"
              value={host.settings.mainAccount}
              options={[{ value: "", text: "None" }, ...host.accounts.filter((a) => a.kind === "claude").map((a) => ({ value: a.id, text: a.name }))]}
              onChange={(mainAccount) => call("settings.set", { mainAccount })}
            />
          </SettingRow>
          {host.settings.mainAccount && (
            <SettingRow title="Reserve" hint="Left on the main account in the 5-hour and the weekly limit.">
              <Select label="Reserve" value={host.settings.reserve} options={RESERVES} onChange={(reserve) => call("settings.set", { reserve })} />
            </SettingRow>
          )}
        </div>
      )}
      <div className="mt-4 flex items-center justify-between gap-4 border-t border-line pt-4">
        <p className="m-0 text-sm text-ink-muted">"Takes over" continues a session when another account hits its limit.</p>
        <Button onClick={() => openDialog({ kind: "account" })}>Add account</Button>
      </div>
    </>
  );
}
