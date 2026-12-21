import { SHORTCUTS } from "../../app/shortcuts";
import { closeDialog } from "../../app/store";
import { Dialog } from "../../ui/Dialog";
import { Kbd } from "../../ui/Parts";
import { DeviceSettings } from "../devices/DeviceSettings";
import { AccountSettings } from "./AccountSettings";
import { AgentSettings } from "./AgentSettings";
import { GeneralSettings } from "./GeneralSettings";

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
  { id: "general", name: "General", content: <GeneralSettings /> },
  { id: "accounts", name: "Accounts", content: <AccountSettings /> },
  { id: "agents", name: "Agents", content: <AgentSettings /> },
  { id: "devices", name: "Devices", content: <DeviceSettings /> },
  { id: "shortcuts", name: "Shortcuts", content: <Shortcuts /> },
];

/** All settings on one page. */
export function SettingsDialog() {
  return (
    <Dialog title="Settings" onClose={closeDialog} className="h-135 w-180">
      <div className="min-h-0 flex-1 overflow-y-auto px-5 py-3 scroll-thin">
        {SECTIONS.map((s) => (
          <section key={s.id} data-settings={s.id} aria-label={s.name} className="mb-6">
            <h2 className="m-0 mb-1 text-base font-semibold">{s.name}</h2>
            {s.content}
          </section>
        ))}
      </div>
    </Dialog>
  );
}
