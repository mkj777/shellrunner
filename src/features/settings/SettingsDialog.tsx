import { Crown, Keyboard, MonitorSmartphone, SlidersHorizontal, Users, Workflow } from "lucide";
import { SHORTCUTS } from "../../app/shortcuts";
import { closeDialog, useApp } from "../../app/store";
import { Dialog } from "../../ui/Dialog";
import { Kbd } from "../../ui/Parts";
import { SideTabs } from "../../ui/Tabs";
import { DeviceSettings } from "../devices/DeviceSettings";
import { AccountSettings } from "./AccountSettings";
import { ChefSettings } from "./ChefSettings";
import { GeneralSettings } from "./GeneralSettings";
import { WorkflowSettings } from "./WorkflowSettings";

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
  { id: "chef", name: "Chef", icon: Crown, content: <ChefSettings /> },
  { id: "workflow", name: "Recommended workflow", icon: Workflow, content: <WorkflowSettings /> },
  { id: "devices", name: "Devices", icon: MonitorSmartphone, content: <DeviceSettings /> },
  { id: "shortcuts", name: "Shortcuts", icon: Keyboard, content: <Shortcuts /> },
];

export function SettingsDialog() {
  const { dialog } = useApp();
  const section = dialog?.kind === "settings" ? dialog.section : undefined;
  return (
    <Dialog title="Settings" onClose={closeDialog} className="h-135 w-180">
      <SideTabs sections={SECTIONS} initial={section} />
    </Dialog>
  );
}
