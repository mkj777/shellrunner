import { ChevronDown, ChevronRight, CornerDownRight, PanelLeft, Pin, Plus, Settings, X } from "lucide";
import { Fragment, useEffect, useState, type ReactNode } from "react";
import {
  activate,
  activeWs,
  closeTab,
  closeWorkspace,
  finishRename,
  fold,
  openLauncher,
  newWorkspaceOn,
  openSettings,
  ownWorkspaces,
  request,
  reveal,
  startRename,
  toggleSidebar,
} from "../../app/commands";
import { app, changed, keepPlace, useApp } from "../../app/store";
import { installNow } from "../../app/updates";
import { focusedPane } from "../../domain/layout";
import { age, when } from "../../domain/limits";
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
import { listMenu, workspaceMenu } from "../workspaces/menus";
import { AccountLimits } from "./AccountLimits";
import { TaskList } from "./TaskList";

const ROW = "group flex min-h-9 w-full items-center gap-2 pr-2 pl-3";

const RowAction = ({ children }: { children: ReactNode }) => <span className="hidden group-focus-within:flex group-hover:flex">{children}</span>;

function Subtext({ repos }: { repos: string[] }) {
  const line = "truncate font-mono text-micro font-normal text-ink-muted";
  if (!repos.length) {
    return (
      <span data-no-repo className={line}>
        No repository
      </span>
    );
  }
  return repos.map((repo) => (
    <span key={repo} data-repo className={line}>
      {repo}
    </span>
  ));
}

function DropLine() {
  return (
    <div data-drop className="relative h-0">
      <div className="absolute inset-x-0 -top-px h-0.5 bg-accent" />
    </div>
  );
}

/** Follows a workspace row being dragged; `mark` gets the id it would land before, `""` for the end. */
function drag(e: React.PointerEvent<HTMLElement>, ws: Workspace, mark: (before: string | null) => void) {
  if (e.button !== 0 || (e.target as HTMLElement).closest("button, input")) return;
  const list = e.currentTarget.parentElement!;
  const start = e.clientY;
  let to: number | null = null;
  const move = (ev: PointerEvent) => {
    if (to === null && Math.abs(ev.clientY - start) < 5) return;
    const others = [...list.querySelectorAll<HTMLElement>("[data-movable]")].filter((r) => r.dataset.ws !== ws.id);
    const above = others.filter((r) => ev.clientY > r.getBoundingClientRect().top + r.offsetHeight / 2).length;
    const pinned = others.filter((r) => r.querySelector("[data-pinned]")).length;
    to = ws.pinned ? Math.min(above, pinned) : Math.max(above, pinned);
    mark(others[to]?.dataset.ws ?? "");
  };
  const end = (ev: PointerEvent) => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", end);
    window.removeEventListener("pointercancel", end);
    mark(null);
    if (to === null) return;
    const swallow = (c: Event) => c.stopPropagation();
    window.addEventListener("click", swallow, true);
    setTimeout(() => window.removeEventListener("click", swallow, true));
    if (ev.type === "pointerup") request("workspace.move", { workspace: ws.id, to });
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", end);
  window.addEventListener("pointercancel", end);
}

function Row({ active, className, children, ...props }: { active?: boolean; children: ReactNode } & React.HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      {...props}
      tabIndex={0}
      data-active={active || undefined}
      className={cn(ROW, "focus-ring", active ? "cursor-bar bg-selected font-medium" : "hover:bg-hover", className)}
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

function WorkspaceRow({ ws, onDrag }: { ws: Workspace; onDrag?: (e: React.PointerEvent<HTMLDivElement>) => void }) {
  const { place, renaming } = useApp();
  const active = ws.id === place.active;
  const stale = !active && !ws.busy && !ws.waiting && !!ws.used && Date.now() / 1000 - ws.used > 86_400;
  return (
    <Row
      active={active}
      data-stale={stale || undefined}
      className={cn(stale && "opacity-45 hover:opacity-80 focus-within:opacity-80", ws.busy && "relative isolate overflow-hidden")}
      data-ws={ws.id}
      data-movable={onDrag ? true : undefined}
      onPointerDown={onDrag}
      onClick={() => activate(ws.id)}
      onDoubleClick={() => startRename("ws", ws.id)}
      onAuxClick={(e) => e.button === 1 && !ws.pinned && closeWorkspace(ws)}
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
        workspaceMenu(ws);
      }}
    >
      {ws.busy && <span data-sweep role="img" aria-label="Working" className="runner motion-safe:animate-runner" />}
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
          <span data-ws-name className="truncate text-lg">
            {ws.name}
          </span>
          <Subtext repos={ws.repos ?? []} />
        </span>
      )}
      {ws.used && (
        <span data-used className="shrink-0 self-start pt-1.5 font-mono text-micro font-normal text-ink-faint">
          {age(ws.used)}
        </span>
      )}
      {ws.startedBy && (
        <Tip label={`Started by ${ws.startedBy}`} side="right">
          <span data-started-by role="img" aria-label={`Started by ${ws.startedBy}`} className="text-ink-faint">
            <Icon node={CornerDownRight} size={12} />
          </span>
        </Tip>
      )}
      {ws.pinned && (
        <span data-pinned role="img" aria-label="Pinned" className="text-ink-muted">
          <Icon node={Pin} size={12} />
        </span>
      )}
      {ws.chef && (
        <span data-chef className="shrink-0 self-start pt-1.5 font-mono text-micro text-accent uppercase">
          chef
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

/** A computer's line: folds its workspaces away, and keeps saying what needs the user while they are. */
function ComputerRow({ id, name, online, workspaces, children }: { id: string; name: string; online: boolean; workspaces: Workspace[]; children: ReactNode }) {
  const { place } = useApp();
  const folded = place.collapsed.includes(id);
  const waiting = workspaces.reduce((n, w) => n + w.waiting, 0);
  return (
    <div className="flex h-8 items-center gap-2 pr-2 pl-2">
      <button type="button" aria-expanded={!folded} className="flex min-w-0 flex-1 items-center gap-2 self-stretch text-left focus-ring" onClick={() => fold(id)}>
        <Icon node={folded ? ChevronRight : ChevronDown} size={12} />
        <StatusDot tone={online ? "ok" : "off"} />
        <span className="label-mono min-w-0 flex-1 truncate">{name}</span>
      </button>
      {folded && workspaces.some((w) => w.busy) && <StatusDot tone="busy" />}
      {folded && waiting > 0 && <Badge>{waiting}</Badge>}
      {children}
    </div>
  );
}

function PeerHeader({ peer, workspaces }: { peer: Peer; workspaces: Workspace[] }) {
  const seen = peer.lastSeen ? `, last seen ${when(peer.lastSeen)}` : "";
  const status = peer.online ? "Online" : `Offline${seen}${peer.error ? ` (${peer.error})` : ""}`;
  return (
    <Tip label={status} side="right">
      <div data-peer={peer.id} data-online={peer.online || undefined} data-status={status} className="border-t border-line">
        <ComputerRow id={peer.id} name={peer.name} online={peer.online} workspaces={workspaces}>
          {peer.online ? (
            <IconButton label="New workspace there" icon={Plus} size="xs" tip={false} onClick={() => newWorkspaceOn(peer.id)} />
          ) : (
            <span className="font-mono text-micro text-ink-faint">offline</span>
          )}
        </ComputerRow>
      </div>
    </Tip>
  );
}

function WorkspaceList() {
  const { host, place } = useApp();
  const [drop, setDrop] = useState<string | null>(null);
  const own = host?.workspaces.filter((w) => !w.peer && !w.task) ?? [];
  const [, setMinute] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => setMinute((m) => m + 1), 60_000);
    return () => clearInterval(timer);
  }, []);
  return (
    <nav
      aria-label="Workspaces"
      data-ws-list
      className="min-h-0 flex-1 overflow-y-auto select-none scroll-thin"
      onContextMenu={(e) => {
        e.preventDefault();
        listMenu();
      }}
    >
      <div data-own-computer>
        <ComputerRow id="self" name={host?.computer || "This computer"} online workspaces={own}>
          <IconButton label="New workspace" icon={Plus} size="xs" tip={false} onClick={openLauncher} />
        </ComputerRow>
      </div>
      {!place.collapsed.includes("self") && (
        <div>
          {own.map((ws, i) => (
            <Fragment key={ws.id}>
              {i > 0 && own[i - 1].pinned && !ws.pinned && <hr className="m-0 border-0 border-t border-line" />}
              {drop === ws.id && <DropLine />}
              <WorkspaceRow ws={ws} onDrag={(e) => drag(e, ws, setDrop)} />
            </Fragment>
          ))}
          {drop === "" && <DropLine />}
        </div>
      )}
      {host?.peers.map((peer) => {
        const theirs = host.workspaces.filter((w) => w.peer === peer.id && !w.task);
        return (
          <Fragment key={peer.id}>
            <PeerHeader peer={peer} workspaces={theirs} />
            {!place.collapsed.includes(peer.id) && theirs.map((ws) => <WorkspaceRow key={ws.id} ws={ws} />)}
          </Fragment>
        );
      })}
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
              <span className="flex min-w-0 flex-1 flex-col py-1">
                <span className="truncate">{t.label}</span>
                <Subtext repos={t.repo ? [t.repo] : []} />
              </span>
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

/** What the chef's agents wait for: one line that opens the list. */
function ApprovalsBar() {
  const { host } = useApp();
  const open = host?.chef?.approvals.filter((a) => a.state === "open").length ?? 0;
  if (!open) return null;
  return (
    <button type="button" data-approvals-bar className="flex shrink-0 items-center gap-2 border-t border-line py-2 pr-2 pl-3 text-left text-sm hover:bg-hover focus-ring" onClick={() => openSettings("agents")}>
      <StatusDot tone="unread" />
      <span className="min-w-0 flex-1 truncate">{open === 1 ? "1 approval waits for you" : `${open} approvals wait for you`}</span>
      <Badge>{open}</Badge>
    </button>
  );
}

function UpdateBar() {
  const { update } = useApp();
  if (!update.version) return null;
  return (
    <section className="flex shrink-0 items-center gap-2 border-t border-line py-2 pr-2 pl-3 text-sm">
      <span className="min-w-0 flex-1 truncate">{update.status ?? `shellrunner ${update.version} is ${update.ready ? "ready" : "available"}`}</span>
      <Button variant="primary" size="sm" disabled={update.installing} onClick={installNow}>
        {update.ready ? "Restart" : "Install"}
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
      {isMac && <div data-tauri-drag-region className="h-titlebar shrink-0 border-b border-line" />}
      <AccountLimits />
      <TaskList />
      <WorkspaceList />
      <Detached />
      <ApprovalsBar />
      <UpdateBar />
      <div data-sidebar-bar className="flex h-titlebar shrink-0 items-center gap-1 border-t border-line px-2">
        <IconButton label="Settings" icon={Settings} tipSide="top" onClick={() => openSettings()} />
        <SleepSwitch />
        <div className="flex-1" />
        <IconButton label="Sidebar" icon={PanelLeft} tipSide="top" onClick={toggleSidebar} />
      </div>
      <div className="absolute top-0 -right-1 layer-handle h-full w-1.5 cursor-col-resize" onPointerDown={resize} />
    </aside>
  );
}
