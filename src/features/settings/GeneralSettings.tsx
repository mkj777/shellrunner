import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { open as pickPath } from "@tauri-apps/plugin-dialog";
import { Copy, FolderOpen } from "lucide";
import { setPreferences } from "../../app/commands";
import { SHORTCUTS } from "../../app/shortcuts";
import { showError, useApp } from "../../app/store";
import { checkNow, installNow } from "../../app/updates";
import { threadChoices } from "../../domain/cpu";
import { missingPowerShell, type SettingsStatus } from "../../domain/settings";
import { call } from "../../infra/host";
import { isMac } from "../../infra/platform";
import { Button, IconButton } from "../../ui/Button";
import { Disclosure } from "../../ui/Disclosure";
import { Kbd, SettingRow, Warning } from "../../ui/Parts";
import { AdvancedSettings } from "./AdvancedSettings";
import { Select } from "../../ui/Select";
import { Switch } from "../../ui/Switch";
import { TextField } from "../../ui/TextField";

const FONT_SIZES = [12, 13, 14, 15, 16, 17, 18, 20].map((n) => ({ value: n, text: `${n} px` }));

const set = (patch: { startDir?: string; autostart?: boolean; cpuLimit?: boolean; cpuThreads?: number }) => call("settings.set", patch).catch((e) => showError(String(e)));

function CpuLimit({ limit, all }: { limit: number | null; all: number }) {
  if (isMac)
    return (
      <SettingRow title="Lower priority for terminals" info="Other programs go first. Turning it off affects only new terminals.">
        <Switch label="Lower priority for terminals" checked={limit !== null} onChange={(on) => set({ cpuLimit: on })} />
      </SettingRow>
    );
  const options = threadChoices(all, limit).map((n) => ({ value: n, text: `${n} of ${all} threads` }));
  return (
    <SettingRow title="CPU limit" info="All terminals share these threads, and other programs go first.">
      <Select
        label="CPU limit"
        value={limit ?? 0}
        options={[{ value: 0, text: "Off" }, ...options]}
        onChange={(threads) => set(threads ? { cpuLimit: true, cpuThreads: threads } : { cpuLimit: false })}
      />
    </SettingRow>
  );
}

/** Only where PowerShell 7 is missing, as terminals then run Windows PowerShell. */
function PowerShellNotice({ install }: { install: string }) {
  return (
    <div data-powershell className="border-b border-line py-2">
      <Warning>PowerShell 7 is missing, so terminals use Windows PowerShell.</Warning>
      <div className="mt-1.5 flex items-center gap-2">
        <Kbd>{install}</Kbd>
        <IconButton label="Copy command" icon={Copy} size="sm" onClick={() => writeText(install)} />
      </div>
    </div>
  );
}

function Shortcuts() {
  return (
    <dl className="m-0 divide-y divide-line">
      {SHORTCUTS.map(([keys, what]) => (
        <div key={keys} className="flex items-center justify-between gap-4 py-1.5">
          <dt>{what}</dt>
          <dd className="m-0">
            <Kbd>{keys}</Kbd>
          </dd>
        </div>
      ))}
    </dl>
  );
}

export function GeneralSettings({ status, advancedWarns }: { status: SettingsStatus; advancedWarns: boolean }) {
  const { host, preferences, update } = useApp();
  if (!host) return null;
  const { startDir, autostart } = host.settings;
  const install = missingPowerShell(status.setup);

  const pickStartDir = async () => {
    const dir = await pickPath({ directory: true, multiple: false, title: "Start folder for new workspaces" });
    if (typeof dir === "string") await set({ startDir: dir });
  };
  const commit = (value: string) => value !== startDir && set({ startDir: value });

  return (
    <>
      {install && <PowerShellNotice install={install} />}
      <div className="divide-y divide-line">
        <SettingRow title="Terminal font size">
          <Select label="Font size" value={preferences.fontSize} options={FONT_SIZES} onChange={(fontSize) => setPreferences({ fontSize })} />
        </SettingRow>
        <SettingRow title="Start folder">
          <TextField
            key={startDir}
            aria-label="Start folder"
            className="w-64"
            placeholder={host.home}
            defaultValue={startDir}
            onBlur={(e) => commit(e.currentTarget.value)}
            onKeyDown={(e) => e.key === "Enter" && commit(e.currentTarget.value)}
            trailing={<IconButton label="Choose folder" icon={FolderOpen} size="sm" className="mr-0.5" onClick={pickStartDir} />}
          />
        </SettingRow>
        <SettingRow title="Start at login" info="Also resumes the agent sessions.">
          <Switch label="Start at login" checked={autostart} onChange={(on) => set({ autostart: on })} />
        </SettingRow>
        <CpuLimit limit={host.settings.cpuLimit} all={host.settings.cpuAll} />
        <SettingRow title="Notifications" info="When a terminal is done or asks.">
          <Switch label="Notifications" checked={preferences.notifications} onChange={(notifications) => setPreferences({ notifications })} />
        </SettingRow>
        <SettingRow title="Version" value={update.status ?? update.current}>
          {update.version ? (
            <Button variant="primary" disabled={update.installing} onClick={installNow}>
              {update.ready ? `Restart for ${update.version}` : `Install ${update.version}`}
            </Button>
          ) : (
            <Button onClick={checkNow}>Check for updates</Button>
          )}
        </SettingRow>
      </div>
      <div className="divide-y divide-line border-t border-line">
        <Disclosure title="Keyboard shortcuts">
          <Shortcuts />
        </Disclosure>
        <Disclosure title="Advanced" warns={advancedWarns}>
          <AdvancedSettings background={status.background} />
        </Disclosure>
      </div>
    </>
  );
}
