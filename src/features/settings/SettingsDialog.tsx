import { Compass, Keyboard, MonitorSmartphone, SlidersHorizontal, Users, Waypoints, Wrench } from "lucide";
import { useRef } from "react";
import { closeDialog, useApp } from "../../app/store";
import { settingsWarnings } from "../../domain/settings";
import { Dialog } from "../../ui/Dialog";
import { SideTabs } from "../../ui/Tabs";
import { DeviceSettings } from "../devices/DeviceSettings";
import { AccountSettings } from "./AccountSettings";
import { AdvancedSettings } from "./AdvancedSettings";
import { AgentSettings } from "./AgentSettings";
import { GeneralSettings } from "./GeneralSettings";
import { ModelSettings } from "./ModelSettings";
import { ShortcutSettings } from "./ShortcutSettings";
import { useSettingsStatus } from "./useSettingsStatus";
import { WorkflowSettings } from "./WorkflowSettings";

export function SettingsDialog() {
  const { host } = useApp();
  const { status, update, readSetup } = useSettingsStatus();
  const firstTab = useRef<HTMLElement>(null);
  if (!host) return null;
  const warns = settingsWarnings(host, status);
  const accounts = (
    <>
      <AccountSettings />
      <AgentSettings status={status} update={update} readSetup={readSetup} />
    </>
  );
  return (
    <Dialog title="Settings" onClose={closeDialog} initialFocus={firstTab} className="h-160 w-212">
      <SideTabs
        firstTab={firstTab}
        sections={[
          { id: "general", name: "General", icon: SlidersHorizontal, warns: warns.general, content: <GeneralSettings status={status} /> },
          { id: "accounts", name: "Accounts & agents", icon: Users, warns: warns.accounts, content: accounts },
          { id: "models", name: "Models", icon: Compass, content: <ModelSettings /> },
          { id: "devices", name: "Devices", icon: MonitorSmartphone, warns: warns.devices, content: <DeviceSettings tailscale={status.tailscale} /> },
          { id: "shortcuts", name: "Keyboard shortcuts", icon: Keyboard, content: <ShortcutSettings /> },
          { id: "workflow", name: "Workflow", icon: Waypoints, content: <WorkflowSettings /> },
          { id: "advanced", name: "Advanced", icon: Wrench, content: <AdvancedSettings /> },
        ]}
      />
    </Dialog>
  );
}
