import { Monitor } from "lucide";
import { newWorkspaceOn, openLauncher } from "../../app/commands";
import { closeDialog, showError, useApp } from "../../app/store";
import type { System } from "../../domain/types";
import { SystemMark } from "../../ui/brand/SystemMark";
import { Dialog, DialogBody } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";

interface Device {
  id: string;
  name: string;
  system?: System | null;
  online: boolean;
  choose: () => void;
}

/** The computers side by side, to say where a new workspace starts. */
export function DeviceChoice() {
  const { host } = useApp();
  if (!host) return null;
  const devices: Device[] = [
    { id: "self", name: host.computer ?? "This computer", system: host.system, online: true, choose: openLauncher },
    ...host.peers.map((p) => ({ id: p.id, name: p.name, system: p.system, online: p.online, choose: () => void newWorkspaceOn(p.id).catch((e) => showError(String(e))) })),
  ];
  return (
    <Dialog title="New workspace on" onClose={closeDialog}>
      <DialogBody>
        <div className="grid grid-cols-2 gap-3">
          {devices.map((d) => (
            <button
              key={d.id}
              type="button"
              data-device={d.id}
              disabled={!d.online}
              className="flex min-w-0 flex-col items-center gap-2 rounded-md border border-line-strong px-3 py-6 focus-ring enabled:hover:bg-hover disabled:opacity-45"
              onClick={() => {
                closeDialog();
                d.choose();
              }}
            >
              {d.system ? <SystemMark system={d.system} size={32} /> : <Icon node={Monitor} size={32} />}
              <span className="max-w-full truncate font-medium">{d.name}</span>
              <span className="text-xs text-ink-muted">{d.id === "self" ? "This computer" : d.online ? "Connected" : "Offline"}</span>
            </button>
          ))}
        </div>
      </DialogBody>
    </Dialog>
  );
}
