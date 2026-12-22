import { Bot, MonitorSmartphone, SlidersHorizontal, Users } from "lucide";
import { useRef } from "react";
import { closeDialog, useApp } from "../../app/store";
import { settingsWarnings } from "../../domain/settings";
import { Dialog } from "../../ui/Dialog";
import { SideTabs } from "../../ui/Tabs";
import { DeviceSettings } from "../devices/DeviceSettings";
import { AccountSettings } from "./AccountSettings";
import { AgentSettings } from "./AgentSettings";
import { GeneralSettings } from "./GeneralSettings";
import { useSettingsStatus } from "./useSettingsStatus";

export function SettingsDialog() {
  const { host } = useApp();
  const { status, update, readSetup } = useSettingsStatus();
  const firstTab = useRef<HTMLElement>(null);
  if (!host) return null;
  const warns = settingsWarnings(host, status);
  return (
    <Dialog title="Settings" onClose={closeDialog} initialFocus={firstTab} className="h-125 w-170">
      <SideTabs
        firstTab={firstTab}
        sections={[
          { id: "general", name: "General", icon: SlidersHorizontal, warns: warns.general, content: <GeneralSettings status={status} advancedWarns={warns.advanced} /> },
          { id: "accounts", name: "Accounts", icon: Users, warns: warns.accounts, content: <AccountSettings /> },
          { id: "agents", name: "Agents", icon: Bot, warns: warns.agents, content: <AgentSettings status={status} update={update} readSetup={readSetup} /> },
          { id: "devices", name: "Devices", icon: MonitorSmartphone, warns: warns.devices, content: <DeviceSettings tailscale={status.tailscale} /> },
        ]}
      />
    </Dialog>
  );
}
