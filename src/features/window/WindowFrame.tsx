import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Minus, PanelLeft, Square, X } from "lucide";
import { activeWs, finishRename, peerOf, startRename, toggleSidebar } from "../../app/commands";
import { changed, useApp } from "../../app/store";
import { isMac } from "../../infra/platform";
import { BrandMark } from "../../ui/brand/BrandMark";
import { IconButton } from "../../ui/Button";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { RenameInput } from "../../ui/RenameInput";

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
  const { place, renaming, maximized } = useApp();
  const ws = activeWs();
  const computer = peerOf(ws?.peer)?.name;
  const title = ws ? (computer ? `${ws.name} · ${computer}` : ws.name) : "";
  const editing = ws && place.sidebarHidden && renaming?.kind === "ws" && renaming.id === ws.id;
  return (
    <header data-tauri-drag-region className={cn("flex h-titlebar shrink-0 items-center border-b border-line bg-chrome pl-1.5", place.sidebarHidden && "[.mac_&]:pl-[86px]")}>
      {place.sidebarHidden && <IconButton label="Sidebar" icon={PanelLeft} size={isMac ? "xs" : "md"} className="mr-1" onClick={toggleSidebar} />}
      <div data-tauri-drag-region className="flex max-w-[60%] min-w-0 items-center gap-1.5 pl-2">
        <BrandMark className="shrink-0" />
        {editing ? (
          <RenameInput
            value={renaming.value}
            onChange={(value) => {
              renaming.value = value;
              changed();
            }}
            onDone={finishRename}
          />
        ) : (
          <span data-title data-tauri-drag-region className="truncate text-lg font-semibold" onDoubleClick={() => ws && startRename("ws", ws.id)}>
            {title}
          </span>
        )}
      </div>
      <div data-tauri-drag-region className="flex-1 self-stretch" />
      <WindowButtons maximized={maximized} />
    </header>
  );
}
