import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, MessageSquare, Minus, Settings, Square, X } from "lucide";
import { backToChats } from "../../app/chat";
import { activeWs, openSettings, peerOf, startRename } from "../../app/commands";
import { useApp } from "../../app/store";
import { BrandMark } from "../../ui/brand/BrandMark";
import { Button, IconButton } from "../../ui/Button";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { SleepSwitch } from "./SleepSwitch";

type ResizeDirection = Parameters<ReturnType<typeof getCurrentWindow>["startResizeDragging"]>[0];

const EDGES: [ResizeDirection, string][] = [
  ["North", "inset-x-2.5 top-0 h-1.5 cursor-ns-resize"],
  ["South", "inset-x-2.5 bottom-0 h-1.5 cursor-ns-resize"],
  ["East", "inset-y-2.5 right-0 w-1.5 cursor-ew-resize"],
  ["West", "inset-y-2.5 left-0 w-1.5 cursor-ew-resize"],
  ["NorthWest", "top-0 left-0 size-3 cursor-nwse-resize"],
  ["SouthEast", "right-0 bottom-0 size-3 cursor-nwse-resize"],
  ["NorthEast", "top-0 right-0 size-3 cursor-nesw-resize"],
  ["SouthWest", "bottom-0 left-0 size-3 cursor-nesw-resize"],
];

export function ResizeEdges() {
  return EDGES.map(([direction, place]) => (
    <div
      key={direction}
      data-resize={direction}
      className={cn("absolute layer-edge", place)}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        getCurrentWindow().startResizeDragging(direction);
      }}
    />
  ));
}

function WindowButtons({ maximized }: { maximized: boolean }) {
  const win = getCurrentWindow();
  const button = "grid h-full w-11.5 place-items-center text-ink-secondary";
  return (
    <div className="flex self-stretch [.mac_&]:hidden">
      <button type="button" aria-label="Minimize" className={cn(button, "hover:bg-hover hover:text-ink")} onClick={() => win.minimize()}>
        <Icon node={Minus} stroke={1} />
      </button>
      <button type="button" aria-label="Maximize" className={cn(button, "hover:bg-hover hover:text-ink")} onClick={() => win.toggleMaximize()}>
        <Icon node={maximized ? Copy : Square} size={14} stroke={1} />
      </button>
      <button type="button" aria-label="Close window" className={cn(button, "hover:bg-close hover:text-close-ink", !maximized && "rounded-tr-[calc(var(--radius-window)-1px)]")} onClick={() => win.close()}>
        <Icon node={X} stroke={1} />
      </button>
    </div>
  );
}

export function TitleBar() {
  const { host, maximized } = useApp();
  const ws = activeWs();
  const computer = peerOf(ws?.peer)?.name;
  const title = ws ? (computer ? `${ws.name} · ${computer}` : ws.name) : "";
  return (
    <header data-tauri-drag-region className="flex h-titlebar shrink-0 items-center border-b border-line bg-chrome pl-1.5">
      <div data-tauri-drag-region className="flex max-w-[60%] min-w-0 items-center gap-1.5 pl-2">
        <BrandMark className="shrink-0" />
        <span data-title data-tauri-drag-region className="truncate text-lg font-semibold" onDoubleClick={() => ws && startRename("ws", ws.id)}>
          {title}
        </span>
      </div>
      <div data-tauri-drag-region className="flex-1 self-stretch" />
      {host?.settings.chatView && (
        <Button size="sm" className="mr-2" onClick={backToChats}>
          <Icon node={MessageSquare} size={13} />
          Back to chat
        </Button>
      )}
      <div className="flex shrink-0 items-center gap-1 [.mac_&]:pr-2">
        <SleepSwitch />
        <IconButton label="Settings" icon={Settings} tipSide="bottom" onClick={() => openSettings()} />
      </div>
      <span aria-hidden className="mx-2.5 h-4 w-px shrink-0 bg-line-strong [.mac_&]:hidden" />
      <WindowButtons maximized={maximized} />
    </header>
  );
}
