import { Tabs } from "@base-ui/react/tabs";
import { Keyboard, MonitorSmartphone, RefreshCw, SlidersHorizontal, Users } from "lucide";
import { SHORTCUTS } from "../../app/shortcuts";
import { closeDialog } from "../../app/store";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { Kbd } from "../../ui/Parts";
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
  { id: "general", name: "General", icon: SlidersHorizontal, Panel: GeneralSettings },
  { id: "accounts", name: "Accounts", icon: Users, Panel: AccountSettings },
  { id: "devices", name: "Devices", icon: MonitorSmartphone, Panel: DeviceSettings },
  { id: "sync", name: "Sync", icon: RefreshCw, Panel: SyncSettings },
  { id: "shortcuts", name: "Shortcuts", icon: Keyboard, Panel: Shortcuts },
];

export function SettingsDialog() {
  return (
    <Dialog title="Settings" onClose={closeDialog} className="h-135 w-180">
      <Tabs.Root defaultValue="general" orientation="vertical" className="flex min-h-0 flex-1">
        <Tabs.List className="flex w-40 shrink-0 flex-col border-r border-line py-2">
          {SECTIONS.map((s) => (
            <Tabs.Tab
              key={s.id}
              value={s.id}
              className="flex h-9 shrink-0 items-center gap-2.5 pr-3 pl-4 text-left text-ink-muted outline-none hover:bg-hover hover:text-ink focus-visible:bg-hover data-active:cursor-bar data-active:bg-selected data-active:text-ink"
            >
              <Icon node={s.icon} size={15} />
              {s.name}
            </Tabs.Tab>
          ))}
        </Tabs.List>
        {SECTIONS.map(({ id, name, Panel }) => (
          <Tabs.Panel key={id} value={id} aria-label={name} className="min-w-0 flex-1 overflow-y-auto px-5 py-3 outline-none scroll-thin">
            <Panel />
          </Tabs.Panel>
        ))}
      </Tabs.Root>
    </Dialog>
  );
}
