import { ChevronDown, ChevronRight, CornerDownRight, GitMerge, GitPullRequest, GitPullRequestClosed, GitPullRequestDraft, Monitor, Pin, Plus, Settings, X } from "lucide";
import { openUrl } from "@tauri-apps/plugin-opener";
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
} from "../../app/commands";
import { app, changed, keepPlace, useApp } from "../../app/store";
import { installNow } from "../../app/updates";
import { bySession, desktopSession, otherRepos, pullRequestName, type Family, type Session } from "../../domain/families";
import { focusedPane, otherAgents } from "../../domain/layout";
import { age, when } from "../../domain/limits";
import type { Peer, PullRequest, Workspace } from "../../domain/types";
import { Button, IconButton } from "../../ui/Button";
import { ProviderIcon } from "../../ui/brand/ProviderIcon";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { Badge, SectionLabel, StatusDot } from "../../ui/Parts";
import { RenameInput } from "../../ui/RenameInput";
import { Tip } from "../../ui/Tooltip";
import { isMac } from "../../infra/platform";
import { SleepSwitch } from "./SleepSwitch";
import { syncBrowsers } from "../browser/BrowserView";
import { CallsBar } from "../calls/CallsDialog";
import { listMenu, workspaceMenu } from "../workspaces/menus";
import { AccountLimits } from "./AccountLimits";
import { ComputerLoad } from "./ComputerLoad";

/** Below this width of the sidebar a short line drops its repository. */
const NARROW = 230;
/** The width a pull request takes from it. */
const PR_WIDTH = 40;
/** The close button takes the place of the age, so the link beside it stays under the pointer. */
const GIVES_WAY = "group-focus-within:hidden group-hover:hidden";

const ROW = "group flex w-full items-center gap-2 pr-2 pl-3";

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

/** Where a dragged workspace would land: before a sibling, or at the end (`null`) of what `parent` opened. */
interface Drop {
  parent: string | undefined;
  before: string | null;
}

/** Follows a workspace being dragged, with all it opened, among those that stand beside it. */
function drag(e: React.PointerEvent<HTMLElement>, ws: Workspace, parent: string | undefined, mark: (drop: Drop | null) => void) {
  if (e.button !== 0 || (e.target as HTMLElement).closest("button, input")) return;
  const family = e.currentTarget.closest<HTMLElement>("[data-family]")!;
  const start = e.clientY;
  let drop: Drop | null = null;
  const move = (ev: PointerEvent) => {
    if (!drop && Math.abs(ev.clientY - start) < 5) return;
    const others = [...family.parentElement!.children].filter((f): f is HTMLElement => f !== family && f instanceof HTMLElement && !!f.dataset.family);
    const above = others.filter((f) => ev.clientY > f.getBoundingClientRect().top + f.offsetHeight / 2).length;
    const pinned = others.filter((f) => f.dataset.first).length;
    const to = ws.pinned ? Math.min(above, pinned) : Math.max(above, pinned);
    drop = { parent, before: others[to]?.dataset.family ?? null };
    mark(drop);
  };
  const end = (ev: PointerEvent) => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", end);
    window.removeEventListener("pointercancel", end);
    mark(null);
    if (!drop) return;
    const swallow = (c: Event) => c.stopPropagation();
    window.addEventListener("click", swallow, true);
    setTimeout(() => window.removeEventListener("click", swallow, true));
    if (ev.type === "pointerup") request("workspace.move", { workspace: ws.id, before: drop.before });
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", end);
  window.addEventListener("pointercancel", end);
}

function Row({ active, short, className, children, ...props }: { active?: boolean; short?: boolean; children: ReactNode } & React.HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      {...props}
      tabIndex={0}
      data-active={active || undefined}
      className={cn(ROW, short ? "min-h-control-sm text-xs" : "min-h-9", "focus-ring", active ? "cursor-bar bg-selected font-medium" : "hover:bg-hover", className)}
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

type OnDrag = (e: React.PointerEvent<HTMLDivElement>) => void;

/** What every workspace row does, however it looks. */
function rowActions(ws: Workspace, onDrag?: OnDrag) {
  return {
    "data-ws": ws.id,
    onPointerDown: onDrag,
    onClick: () => activate(ws.id),
    onDoubleClick: () => startRename("ws", ws.id),
    onAuxClick: (e: React.MouseEvent) => {
      if (e.button === 1 && !ws.pinned) closeWorkspace(ws);
    },
    onContextMenu: (e: React.MouseEvent) => {
      e.preventDefault();
      e.stopPropagation();
      workspaceMenu(ws);
    },
  };
}

const isStale = (ws: Workspace) => ws.id !== app.place.active && !ws.busy && !ws.waiting && (!ws.pullRequest || ws.pullRequest.draft || !!ws.pullRequest.over) && !!ws.used && Date.now() / 1000 - ws.used > 86_400;
const STALE = "opacity-45 hover:opacity-80 focus-within:opacity-80";

/** The name of a workspace, or its input while it is renamed. */
function Name({ ws, className, children }: { ws: Workspace; className: string; children: ReactNode }) {
  const { renaming } = useApp();
  if (renaming?.kind !== "ws" || renaming.id !== ws.id) return children;
  return (
    <RenameInput
      className={className}
      value={renaming.value}
      onChange={(value) => {
        renaming.value = value;
        changed();
      }}
      onDone={finishRename}
    />
  );
}

function Pinned() {
  return (
    <span data-pinned role="img" aria-label="Pinned" className="text-ink-muted">
      <Icon node={Pin} size={12} />
    </span>
  );
}

const PR_LOOK = {
  draft: { icon: GitPullRequestDraft, tone: "font-normal text-ink-muted hover:text-ink" },
  ready: { icon: GitPullRequest, tone: "font-bold text-ok" },
  merged: { icon: GitMerge, tone: "font-normal text-warn" },
  closed: { icon: GitPullRequestClosed, tone: "font-normal text-warn" },
};

/** Opens the pull request of a row's agent, without the row taking the click. */
function PullRequestLink({ pr, ...props }: { pr: PullRequest } & React.ComponentProps<"button">) {
  const stop = (e: React.MouseEvent) => e.stopPropagation();
  const look = pr.over ?? (pr.draft ? "draft" : "ready");
  const { icon, tone } = PR_LOOK[look];
  return (
    <button
      {...props}
      type="button"
      data-pull-request={look}
      aria-label={pullRequestName(pr)}
      className={cn("-mx-1 flex shrink-0 items-center gap-0.5 self-center rounded-xs px-1 py-0.5 font-mono text-micro focus-ring hover:bg-hover", tone)}
      onClick={(e) => {
        e.stopPropagation();
        void openUrl(pr.url);
      }}
      onDoubleClick={stop}
      onAuxClick={stop}
    >
      <Icon node={icon} size={12} />#{pr.number}
    </button>
  );
}

function CloseWorkspace({ ws }: { ws: Workspace }) {
  return (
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
  );
}

/** The light that runs through the row of a working agent. */
const Sweep = () => <span data-sweep role="img" aria-label="Working" className="runner motion-safe:animate-runner" />;
const HOLDS_SWEEP = "relative isolate overflow-hidden";

/** Whose agents work here, where it is not Claude. */
const Agents = ({ ws }: { ws: Workspace }) => otherAgents(ws.root, app.host?.tabs ?? {}).map((agent) => <ProviderIcon key={agent} provider={agent} size={12} className="text-ink-muted" />);

function WorkspaceRow({ ws, onDrag }: { ws: Workspace; onDrag?: OnDrag }) {
  const { place } = useApp();
  const stale = isStale(ws);
  const pr = ws.pullRequest;
  return (
    <Row {...rowActions(ws, onDrag)} active={ws.id === place.active} data-stale={stale || undefined} className={cn(stale && STALE, ws.busy && HOLDS_SWEEP)}>
      {ws.busy && <Sweep />}
      <Name ws={ws} className="text-lg">
        <span className="flex min-w-0 flex-1 flex-col py-1">
          <span data-ws-name className="truncate text-lg">
            {ws.name}
          </span>
          <Subtext repos={ws.repos ?? []} />
        </span>
      </Name>
      <Agents ws={ws} />
      {pr && (
        <Tip label={pullRequestName(pr)} side="right">
          <PullRequestLink pr={pr} />
        </Tip>
      )}
      {ws.used && (
        <span data-used className={cn("shrink-0 self-start pt-1.5 font-mono text-micro font-normal text-ink-faint", pr && !ws.pinned && GIVES_WAY)}>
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
      {ws.pinned && <Pinned />}
      {ws.waiting > 0 && <Badge>{ws.waiting}</Badge>}
      {!ws.pinned && <CloseWorkspace ws={ws} />}
    </Row>
  );
}

/** Deeper levels stay at the last indent, so names keep their room. */
const INDENT = [0, 10, 22, 34];
const indent = (level: number) => INDENT[Math.min(level, INDENT.length - 1)];

/** A workspace another session opened: one short line under that session. */
function OpenedRow({ ws, session, level, digits, onDrag }: { ws: Workspace; session: Session; level: number; digits: number; onDrag?: OnDrag }) {
  const { place } = useApp();
  const stale = isStale(ws);
  const active = ws.id === place.active;
  const pr = ws.pullRequest;
  const repo = place.sidebarWidth < NARROW + (digits ? PR_WIDTH : 0) ? "" : otherRepos(ws, session);
  const about = (
    <>
      <div>{ws.name}</div>
      <div className="text-ink-muted">Started by {session.name}</div>
      <div className="font-mono text-micro text-ink-muted">{ws.repos?.join(", ") || "No repository"}</div>
      {pr && <div className="text-ink-muted">{pullRequestName(pr)}</div>}
    </>
  );
  return (
    <Tip label={about} side="right">
      <Row
        {...rowActions(ws, onDrag)}
        active={active}
        short
        data-opened
        data-stale={stale || undefined}
        style={{ paddingLeft: indent(digits ? 1 : level) }}
        className={cn(!active && "text-ink-secondary", stale && STALE, ws.busy && HOLDS_SWEEP)}
      >
        {ws.busy && <Sweep />}
        {digits > 0 && (
          <span data-pull-request-column className="flex shrink-0 font-mono text-micro" style={{ width: `calc(${14 + indent(level) - indent(1)}px + ${digits + 1}ch)` }}>
            {pr && <PullRequestLink pr={pr} />}
          </span>
        )}
        <Name ws={ws} className="text-xs">
          <span data-ws-name className="min-w-0 flex-1 truncate">
            {ws.name}
          </span>
        </Name>
        {repo && <span className="max-w-[35%] shrink-0 truncate font-mono text-micro font-normal text-ink-muted">{repo}</span>}
        <Agents ws={ws} />
        {ws.used && (
          <span data-used className={cn("shrink-0 font-mono text-micro font-normal text-ink-faint", pr && !ws.pinned && GIVES_WAY)}>
            {age(ws.used)}
          </span>
        )}
        {ws.pinned && <Pinned />}
        {ws.waiting > 0 && <Badge>{ws.waiting}</Badge>}
        {!ws.pinned && <CloseWorkspace ws={ws} />}
      </Row>
    </Tip>
  );
}

/** The most digits a pull request has among agents of one session, whose names all start behind it; 0 without any. */
const prDigits = (list: Family[]): number => Math.max(0, ...list.map(({ ws, opened }) => Math.max(ws.pullRequest ? `${ws.pullRequest.number}`.length : 0, prDigits(opened))));

/** Workspaces that stand beside each other, each with what it opened under it. */
function Families({ list, session, level = 0, digits = 0, drop, onDrop }: { list: Family[]; session?: Session; level?: number; digits?: number; drop?: Drop | null; onDrop?: (drop: Drop | null) => void }) {
  const here = drop && drop.parent === session?.id ? drop : null;
  return (
    <>
      {list.map(({ ws, opened }, i) => {
        const onDrag: OnDrag | undefined = onDrop && ((e) => drag(e, ws, session?.id, onDrop));
        return (
          <Fragment key={ws.id}>
            {!session && i > 0 && list[i - 1].ws.pinned && !ws.pinned && <hr className="m-0 border-0 border-t border-line" />}
            {here?.before === ws.id && <DropLine />}
            <div data-family={ws.id} data-first={ws.pinned || undefined}>
              {session ? <OpenedRow ws={ws} session={session} level={level} digits={digits} onDrag={onDrag} /> : <WorkspaceRow ws={ws} onDrag={onDrag} />}
              {opened.length > 0 && (
                <div role="group" aria-label={`Started by ${ws.name}`} className="bg-canvas">
                  <Families list={opened} session={ws} level={level + 1} digits={session ? digits : prDigits(opened)} drop={drop} onDrop={onDrop} />
                </div>
              )}
            </div>
          </Fragment>
        );
      })}
      {here && here.before === null && <DropLine />}
    </>
  );
}

/** Stands in for the chats of the Claude desktop app, which have no terminal here: a click folds what they started. */
function DesktopSession({ peer, list, drop, onDrop }: { peer?: string; list: Family[]; drop?: Drop | null; onDrop?: (drop: Drop | null) => void }) {
  const { place } = useApp();
  if (!list.length) return null;
  const session = desktopSession(peer);
  const folded = place.collapsed.includes(session.id);
  const all = (families: Family[]): Workspace[] => families.flatMap((f) => [f.ws, ...all(f.opened)]);
  const workspaces = all(list);
  const waiting = workspaces.reduce((n, w) => n + w.waiting, 0);
  return (
    <section data-desktop-session aria-label={session.name} className="border-t border-line">
      <Tip label="Agents the Claude desktop app started. Its chats stay in that app." side="right">
        <button type="button" aria-expanded={!folded} className={cn(ROW, "min-h-control-sm py-1 text-left text-xs text-ink-muted focus-ring hover:bg-hover")} onClick={() => fold(session.id)}>
          <Icon node={folded ? ChevronRight : ChevronDown} size={12} />
          <Icon node={Monitor} size={12} />
          <span className="min-w-0 flex-1 truncate">{session.name}</span>
          {folded && workspaces.some((w) => w.busy) && <StatusDot tone="busy" />}
          {folded && waiting > 0 && <Badge>{waiting}</Badge>}
        </button>
      </Tip>
      {!folded && (
        <div role="group" aria-label={`Started by ${session.name}`} className="bg-canvas">
          <Families list={list} session={session} level={1} digits={prDigits(list)} drop={drop} onDrop={onDrop} />
        </div>
      )}
    </section>
  );
}

/** What stands under a computer's line. */
function Sessions({ peer, workspaces, drop, onDrop }: { peer?: string; workspaces: Workspace[]; drop?: Drop | null; onDrop?: (drop: Drop | null) => void }) {
  const { own, desktop } = bySession(workspaces);
  return (
    <>
      <div>
        <Families list={own} drop={drop} onDrop={onDrop} />
      </div>
      <DesktopSession peer={peer} list={desktop} drop={drop} onDrop={onDrop} />
    </>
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
  const { host, place, link } = useApp();
  const [drop, setDrop] = useState<Drop | null>(null);
  const own = host?.workspaces.filter((w) => !w.peer) ?? [];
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
        <ComputerRow id="self" name={host?.computer || "This computer"} online={link === "ready"} workspaces={own}>
          <IconButton label="New workspace" icon={Plus} size="xs" tip={false} onClick={openLauncher} />
        </ComputerRow>
      </div>
      {!place.collapsed.includes("self") && <Sessions workspaces={own} drop={drop} onDrop={setDrop} />}
      {host?.peers.map((peer) => {
        const theirs = host.workspaces.filter((w) => w.peer === peer.id);
        return (
          <Fragment key={peer.id}>
            <PeerHeader peer={peer} workspaces={theirs} />
            {!place.collapsed.includes(peer.id) && <Sessions peer={peer.id} workspaces={theirs} />}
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
  return (
    <aside className="relative flex min-w-0 shrink-0 flex-col border-r border-line bg-chrome" style={{ width: place.sidebarWidth }}>
      {isMac && <div data-tauri-drag-region className="h-titlebar shrink-0 border-b border-line" />}
      <AccountLimits />
      <WorkspaceList />
      <Detached />
      <CallsBar />
      <UpdateBar />
      <div data-sidebar-bar className="flex h-titlebar shrink-0 items-center gap-1 border-t border-line px-2">
        <IconButton label="Settings" icon={Settings} tipSide="top" onClick={() => openSettings()} />
        <SleepSwitch />
        <div className="@container flex min-w-0 flex-1 justify-end pr-1">
          <ComputerLoad />
        </div>
      </div>
      <div className="absolute top-0 -right-1 layer-handle h-full w-1.5 cursor-col-resize" onPointerDown={resize} />
    </aside>
  );
}
