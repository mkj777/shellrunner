import { Keyboard, MonitorSmartphone, RefreshCw, SlidersHorizontal, Users } from "lucide";
import { SHORTCUTS } from "../../app/shortcuts";
import { closeDialog } from "../../app/store";
import { Dialog } from "../../ui/Dialog";
import { Kbd } from "../../ui/Parts";
import { SideTabs } from "../../ui/Tabs";
import { DeviceSettings } from "../devices/DeviceSettings";
import { AccountSettings } from "./AccountSettings";
import { GeneralSettings } from "./GeneralSettings";
import { SyncSettings } from "./SyncSettings";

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

const SECTIONS = [
  { id: "general", name: "General", icon: SlidersHorizontal, content: <GeneralSettings /> },
  { id: "accounts", name: "Accounts", icon: Users, content: <AccountSettings /> },
  { id: "devices", name: "Devices", icon: MonitorSmartphone, content: <DeviceSettings /> },
  { id: "sync", name: "Sync", icon: RefreshCw, content: <SyncSettings /> },
  { id: "shortcuts", name: "Shortcuts", icon: Keyboard, content: <Shortcuts /> },
];

export function SettingsDialog() {
  return (
    <Dialog title="Settings" onClose={closeDialog} className="h-135 w-180">
      <SideTabs sections={SECTIONS} />
    </Dialog>
  );
}
