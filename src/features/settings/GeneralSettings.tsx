import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { open as pickPath } from "@tauri-apps/plugin-dialog";
import { Copy, FolderOpen } from "lucide";
import { useEffect, useState } from "react";
import { setPreferences } from "../../app/commands";
import { openDialog, showError, useApp } from "../../app/store";
import { checkNow, installUpdate } from "../../app/updates";
import type { SetupStatus } from "../../domain/types";
import { call } from "../../infra/host";
import { Button, IconButton } from "../../ui/Button";
import { Kbd, SettingRow } from "../../ui/Parts";
import { BackgroundSettings } from "./BackgroundSettings";
import { Select } from "../../ui/Select";
import { Switch } from "../../ui/Switch";
import { TextField } from "../../ui/TextField";

const FONT_SIZES = [12, 13, 14, 15, 16, 17, 18, 20].map((n) => ({ value: n, text: `${n} px` }));

const set = (patch: { startDir?: string; autostart?: boolean }) => call("settings.set", patch).catch((e) => showError(String(e)));

/** Only where PowerShell 7 is missing, as terminals then run Windows PowerShell. */
function PowerShellHint() {
  const [install, setInstall] = useState("");
  useEffect(() => {
    call<SetupStatus>("setup.status")
      .then((s) => setInstall(s.requirements.find((r) => r.name === "PowerShell 7" && !r.found)?.install ?? ""))
      .catch(() => {});
  }, []);
  if (!install) return null;
  return (
    <div data-powershell className="mb-3 border-b border-line pb-3 text-sm">
      <p className="m-0">PowerShell 7 is recommended and not installed. Terminals use Windows PowerShell until it is.</p>
      <div className="mt-1.5 flex items-center gap-2">
        <Kbd>{install}</Kbd>
        <IconButton label="Copy command" icon={Copy} size="sm" onClick={() => writeText(install)} />
      </div>
    </div>
  );
}

interface DesktopStatus {
  found: boolean;
  added: boolean;
}

/** Only where the Claude desktop app is installed: adds shellrunner's tools to it. */
function DesktopRow() {
  const [status, setStatus] = useState<DesktopStatus | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    call<DesktopStatus>("desktop.status")
      .then(setStatus)
      .catch(() => {});
  }, []);
  if (!status?.found) return null;
  const change = (add: boolean) => {
    setBusy(true);
    call<DesktopStatus>(add ? "desktop.add" : "desktop.remove")
      .then(setStatus)
      .catch((e) => showError(String(e)))
      .finally(() => setBusy(false));
  };
  return (
    <SettingRow title="Claude desktop app" hint={status.added ? "Added. Restart Claude to load it" : "Lets it see and message your agents"}>
      {status.added ? (
        <Button disabled={busy} onClick={() => change(false)}>
          Remove
        </Button>
      ) : (
        <Button variant="primary" disabled={busy} onClick={() => change(true)}>
          Add
        </Button>
      )}
    </SettingRow>
  );
}

export function GeneralSettings() {
  const { host, preferences, update } = useApp();
  if (!host) return null;
  const { startDir, autostart, consented } = host.settings;

  const pickStartDir = async () => {
    const dir = await pickPath({ directory: true, multiple: false, title: "Start folder for new workspaces" });
    if (typeof dir === "string") await set({ startDir: dir });
  };
  const commit = (value: string) => value !== startDir && set({ startDir: value });

  return (
    <>
    <PowerShellHint />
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
      <SettingRow title="Start at login" hint="Resumes agent sessions">
        <Switch label="Start at login" checked={autostart} onChange={(on) => set({ autostart: on })} />
      </SettingRow>
      <SettingRow title="Notifications" hint="When a terminal is done or asks">
        <Switch label="Notifications" checked={preferences.notifications} onChange={(notifications) => setPreferences({ notifications })} />
      </SettingRow>
      <SettingRow title="Agent tools" hint={consented ? "Hooks and tools are set up" : "Agents cannot report yet"}>
        {consented ? (
          <Button onClick={() => call("setup.remove").catch((e) => showError(String(e)))}>Remove</Button>
        ) : (
          <Button variant="primary" onClick={() => call<SetupStatus>("setup.status").then((status) => openDialog({ kind: "setup", status, onSkip: () => {} }))}>
            Set up
          </Button>
        )}
      </SettingRow>
      <DesktopRow />
      <SettingRow title="Version" hint={update.status ?? (update.current ? `shellrunner ${update.current}` : "shellrunner")}>
        {update.version ? (
          <Button variant="primary" disabled={update.installing} onClick={installUpdate}>
            {update.ready ? `Restart for ${update.version}` : `Install ${update.version}`}
          </Button>
        ) : (
          <Button onClick={checkNow}>Check for updates</Button>
        )}
      </SettingRow>
    </div>
    <BackgroundSettings />
    </>
  );
}
