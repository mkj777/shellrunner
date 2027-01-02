import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { open as pickPath } from "@tauri-apps/plugin-dialog";
import { Copy, FolderOpen } from "lucide";
import { useState } from "react";
import { backToChats, mainCompanion } from "../../app/chat";
import { setPreferences } from "../../app/commands";
import { showError, useApp } from "../../app/store";
import { checkNow, installNow } from "../../app/updates";
import { SHAPES } from "../../domain/chat";
import { threadChoices } from "../../domain/cpu";
import { missingPowerShell, type SettingsStatus } from "../../domain/settings";
import { call } from "../../infra/host";
import { isMac } from "../../infra/platform";
import { Button, IconButton } from "../../ui/Button";
import { Kbd, SettingRow, Warning } from "../../ui/Parts";
import { Select } from "../../ui/Select";
import { Switch } from "../../ui/Switch";
import { TextField } from "../../ui/TextField";
import { Toggle } from "../../ui/Toggle";
import { Figure } from "../chat/Figure";
import { IdentityDialog } from "../chat/IdentityDialog";
import { BackgroundRows } from "./BackgroundRows";
import { IssueQueue } from "./IssueQueue";

const VIEWS: { value: "chat" | "terminal"; text: string }[] = [
  { value: "chat", text: "Chat" },
  { value: "terminal", text: "Terminal" },
];
const FONT_SIZES = [12, 13, 14, 15, 16, 17, 18, 20].map((n) => ({ value: n, text: `${n} px` }));

const set = (patch: { chatView?: boolean; startDir?: string; autostart?: boolean; cpuLimit?: boolean; cpuThreads?: number; checkWatch?: boolean; startIssues?: number }) => call("settings.set", patch).catch((e) => showError(String(e)));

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

/** The only place where the main companion is renamed or restyled. */
function MainCompanion() {
  const [open, setOpen] = useState(false);
  const who = mainCompanion();
  if (!who) return null;
  return (
    <SettingRow
      title={
        <span className="flex items-center gap-2.5">
          <Figure shape={who.shape} color={who.color} size={28} alive />
          Main companion
        </span>
      }
      value={`${who.name} (${SHAPES.find((s) => s.id === who.shape)?.name})`}
    >
      <Button onClick={() => setOpen(true)}>Customize</Button>
      {open && <IdentityDialog id={who.id} onClose={() => setOpen(false)} />}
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

export function GeneralSettings({ status }: { status: SettingsStatus }) {
  const { host, preferences, update } = useApp();
  if (!host) return null;
  const { startDir, autostart, checkWatch, startIssues, chatView } = host.settings;
  const install = missingPowerShell(status.setup);

  const setView = (view: "chat" | "terminal") => {
    backToChats();
    set({ chatView: view === "chat" });
  };
  const pickStartDir = async () => {
    const dir = await pickPath({ directory: true, multiple: false, title: "Start folder for new workspaces" });
    if (typeof dir === "string") await set({ startDir: dir });
  };
  const commit = (value: string) => value !== startDir && set({ startDir: value });

  return (
    <>
      {install && <PowerShellNotice install={install} />}
      <div className="divide-y divide-line">
        <SettingRow title="View mode" info="Chat shows your sessions as conversations, Terminal shows them as they are. Both show the same sessions, and switching stops none of them.">
          <Toggle label="View mode" value={chatView ? "chat" : "terminal"} options={VIEWS} onChange={setView} />
        </SettingRow>
        <MainCompanion />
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
        <SettingRow title="Fix failed checks" info="Tells the agent when its pull request has a red check, or a conflict once it is ready.">
          <Switch label="Fix failed checks" checked={checkWatch} onChange={(on) => set({ checkWatch: on })} />
        </SettingRow>
        <IssueQueue most={startIssues} queue={host.queue} onChange={(startIssues) => set({ startIssues })} />
        <SettingRow title="Version" value={update.status ?? update.current}>
          {update.version ? (
            <Button variant="primary" disabled={update.installing} onClick={installNow}>
              Install {update.version}
            </Button>
          ) : (
            <Button onClick={checkNow}>Check for updates</Button>
          )}
        </SettingRow>
        {status.background && <BackgroundRows status={status.background} />}
      </div>
    </>
  );
}
