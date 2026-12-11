import { ChevronDown, PanelLeft, Pin, Plus, Settings, X } from "lucide";
import { Fragment, type ReactNode } from "react";
import {
  activate,
  activeWs,
  closeTab,
  closeWorkspace,
  finishRename,
  newWorkspace,
  newWorkspaceOn,
  openSettings,
  ownWorkspaces,
  request,
  reveal,
  startRename,
  toggleSidebar,
} from "../../app/commands";
import { app, changed, keepPlace, useApp } from "../../app/store";
import { installUpdate } from "../../app/updates";
import { focusedPane } from "../../domain/layout";
import { when } from "../../domain/limits";
import type { Peer, Workspace } from "../../domain/types";
import { Button, IconButton } from "../../ui/Button";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { Badge, SectionLabel, StatusDot } from "../../ui/Parts";
import { RenameInput } from "../../ui/RenameInput";
import { Tip } from "../../ui/Tooltip";
import { isMac } from "../../infra/platform";
import { SleepSwitch } from "./SleepSwitch";
import { syncBrowsers } from "../browser/BrowserView";
import { listMenu, newWorkspaceMenu, workspaceMenu } from "../workspaces/menus";
import { AccountLimits } from "./AccountLimits";

const BAR_BUTTON = isMac ? "xs" : "md";
const ROW = "group flex min-h-9 w-full items-center gap-2 pr-2 pl-3";

const RowAction = ({ children }: { children: ReactNode }) => <span className="hidden group-focus-within:flex group-hover:flex">{children}</span>;

function Row({ active, children, ...props }: { active?: boolean; children: ReactNode } & React.HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      {...props}
      tabIndex={0}
      data-active={active || undefined}
      className={cn(ROW, "focus-ring", active ? "cursor-bar bg-selected font-medium" : "hover:bg-hover")}
      onKeyDown={(e) => {
        if (e.key !== "Enter" || e.target !== e.currentTarget) return;
        e.preventDefault();
        e.currentTarget.click();
      }}
    >
      {children}
    </div>
  );
}

function WorkspaceRow({ ws }: { ws: Workspace }) {
  const { place, renaming } = useApp();
  return (
    <Row
      active={ws.id === place.active}
      data-ws={ws.id}
      onClick={() => activate(ws.id)}
      onDoubleClick={() => startRename("ws", ws.id)}
      onAuxClick={(e) => e.button === 1 && !ws.pinned && closeWorkspace(ws)}
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
        workspaceMenu(ws);
      }}
    >
      {ws.busy && <StatusDot tone="busy" />}
      {renaming?.kind === "ws" && renaming.id === ws.id ? (
        <RenameInput
          className="text-lg"
          value={renaming.value}
          onChange={(value) => {
            renaming.value = value;
            changed();
          }}
          onDone={finishRename}
        />
      ) : (
        <span className="flex min-w-0 flex-1 flex-col py-1">
          <span className="truncate text-lg">{ws.name}</span>
          {ws.repos?.map((repo) => (
            <span key={repo} data-repo className="truncate font-mono text-micro font-normal text-ink-muted">
              {repo}
            </span>
          ))}
        </span>
      )}
      {ws.pinned && (
        <span data-pinned role="img" aria-label="Pinned" className="text-ink-muted">
          <Icon node={Pin} size={12} />
        </span>
      )}
      {ws.waiting > 0 && <Badge>{ws.waiting}</Badge>}
      {!ws.pinned && (
        <RowAction>
          <IconButton
            label="Close"
            icon={X}
            size="xs"
            tip={false}
            onClick={(e) => {
              e.stopPropagation();
              closeWorkspace(ws);
            }}
          />
        </RowAction>
      )}
    </Row>
  );
}

function PeerHeader({ peer }: { peer: Peer }) {
  const seen = peer.lastSeen ? `, last seen ${when(peer.lastSeen)}` : "";
  const status = peer.online ? "Online" : `Offline${seen}${peer.error ? ` (${peer.error})` : ""}`;
  return (
    <Tip label={status} side="right">
      <div data-peer={peer.id} data-online={peer.online || undefined} data-status={status} className="flex h-8 items-center gap-2 border-t border-line pr-2 pl-3">
        <StatusDot tone={peer.online ? "ok" : "off"} />
        <span className="label-mono min-w-0 flex-1 truncate">{peer.name}</span>
        {peer.online ? (
          <IconButton label="New workspace there" icon={Plus} size="xs" tip={false} onClick={() => newWorkspaceOn(peer.id)} />
        ) : (
          <span className="font-mono text-micro text-ink-faint">offline</span>
        )}
      </div>
    </Tip>
  );
}

function WorkspaceList() {
  const { host } = useApp();
  const own = host?.workspaces.filter((w) => !w.peer) ?? [];
  return (
    <nav
      aria-label="Workspaces"
      data-ws-list
      className="min-h-0 flex-1 overflow-y-auto scroll-thin"
      onContextMenu={(e) => {
        e.preventDefault();
        listMenu();
      }}
    >
      {host?.computer && host.peers.length > 0 && (
        <div data-own-computer className="flex h-8 items-center gap-2 pr-2 pl-3">
          <StatusDot tone="ok" />
          <span className="label-mono min-w-0 flex-1 truncate">{host.computer}</span>
        </div>
      )}
      {own.map((ws, i) => (
        <Fragment key={ws.id}>
          {i > 0 && own[i - 1].pinned && !ws.pinned && <hr className="m-0 border-0 border-t border-line" />}
          <WorkspaceRow ws={ws} />
        </Fragment>
      ))}
      {host?.peers.map((peer) => (
        <Fragment key={peer.id}>
          <PeerHeader peer={peer} />
          {host.workspaces
            .filter((w) => w.peer === peer.id)
            .map((ws) => (
              <WorkspaceRow key={ws.id} ws={ws} />
            ))}
        </Fragment>
      ))}
    </nav>
  );
}

function Detached() {
  const { host } = useApp();
  if (!host?.detached.length) return null;
  const show = async (tab: string) => {
    const active = activeWs();
    const ws = active?.peer ? ownWorkspaces()[0] : active;
    if (!ws) return;
    await request("tab.show", { tab, pane: focusedPane(ws, app.place.focused).id });
    reveal({ tab });
  };
  return (
    <section className="max-h-[30%] shrink-0 overflow-y-auto border-t border-line scroll-thin">
      <SectionLabel className="px-3 pt-2.5 pb-1">Detached</SectionLabel>
      {host.detached.map((id) => {
        const t = host.tabs[id];
        return (
          <Tip key={id} label="Show in the current pane" side="right">
            <Row data-detached={id} onClick={() => show(id)}>
              {t.busy && <StatusDot tone="busy" />}
              <span className="min-w-0 flex-1 truncate">{t.label}</span>
              {t.waiting && <StatusDot tone="unread" />}
              <RowAction>
                <IconButton
                  label="Close"
                  icon={X}
                  size="xs"
                  tip={false}
                  onClick={(e) => {
                    e.stopPropagation();
                    closeTab(id);
                  }}
                />
              </RowAction>
            </Row>
          </Tip>
        );
      })}
    </section>
  );
}

function UpdateBar() {
  const { update } = useApp();
  if (!update.version) return null;
  return (
    <section className="flex shrink-0 items-center gap-2 border-t border-line py-2 pr-2 pl-3 text-sm">
      <span className="min-w-0 flex-1 truncate">{update.status ?? `shellrunner ${update.version} is available`}</span>
      <Button variant="primary" size="sm" disabled={update.installing} onClick={installUpdate}>
        Install
      </Button>
    </section>
  );
}

function resize(e: React.PointerEvent<HTMLDivElement>) {
  const handle = e.currentTarget;
  handle.setPointerCapture(e.pointerId);
  const left = handle.parentElement!.getBoundingClientRect().left;
  const move = (ev: PointerEvent) => {
    app.place.sidebarWidth = Math.min(480, Math.max(200, ev.clientX - left));
    changed();
    syncBrowsers();
  };
  const up = () => {
    handle.removeEventListener("pointermove", move);
    handle.removeEventListener("lostpointercapture", up);
    keepPlace();
  };
  handle.addEventListener("pointermove", move);
  handle.addEventListener("lostpointercapture", up);
}

export function Sidebar() {
  const { place } = useApp();
  if (place.sidebarHidden) return null;
  return (
    <aside className="relative flex min-w-0 shrink-0 flex-col border-r border-line bg-chrome" style={{ width: place.sidebarWidth }}>
      <div data-tauri-drag-region className="flex h-titlebar shrink-0 items-center gap-1 border-b border-line px-2 [.mac_&]:pl-[86px]">
        <IconButton label="Sidebar" icon={PanelLeft} size={BAR_BUTTON} onClick={toggleSidebar} />
        <span className="inline-flex items-center">
          <IconButton label="New workspace" icon={Plus} size={BAR_BUTTON} onClick={() => newWorkspace()} />
          <IconButton label="More options" icon={ChevronDown} size={BAR_BUTTON} iconSize={isMac ? 10 : 12} className={isMac ? "ml-0.5 w-3.5" : "-ml-1 w-4"} onClick={(e) => newWorkspaceMenu(e.currentTarget)} />
        </span>
        <div data-tauri-drag-region className="flex-1 self-stretch" />
        {isMac && <SleepSwitch />}
        <IconButton label="Settings" icon={Settings} size={BAR_BUTTON} onClick={openSettings} />
      </div>
      <AccountLimits />
      <WorkspaceList />
      <Detached />
      <UpdateBar />
      <div className="absolute top-0 -right-1 layer-handle h-full w-1.5 cursor-col-resize" onPointerDown={resize} />
    </aside>
  );
}
