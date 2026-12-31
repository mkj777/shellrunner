import { ChevronDown, ChevronRight, CircleAlert, Eye, GitMerge, GitPullRequest, GitPullRequestClosed, GitPullRequestDraft, Monitor, Plus, Settings, ShieldAlert, X } from "lucide";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Fragment, useEffect, useState, type ReactNode } from "react";
import {
  activate,
  activeWs,
  closeTab,
  findWs,
  finishRename,
  fold,
  openLauncher,
  newWorkspaceOn,
  openSettings,
  ownWorkspaces,
  request,
  reveal,
  showScreens,
  startRename,
} from "../../app/commands";
import { app, changed, keepPlace, openDialog, useApp } from "../../app/store";
import { contextLook, shortTokens, spentName } from "../../domain/context";
import { byAgent, checksName, pullRequestLook, pullRequestName, turnName } from "../../domain/families";
import { agentsIn, contextOf, focusedPane, panes, type AgentGroup } from "../../domain/layout";
import { clock, when } from "../../domain/limits";
import type { Need, OpenPullRequest, Peer, PullRequest, System, Workspace } from "../../domain/types";
import { DO, needName, needsAttention, repositoryGroups, type RepositoryRow } from "../../domain/waiting";
import { IconButton } from "../../ui/Button";
import { NAMES } from "../../ui/brand/ProviderIcon";
import { SystemMark } from "../../ui/brand/SystemMark";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { SectionLabel, StatusDot } from "../../ui/Parts";
import { RenameInput } from "../../ui/RenameInput";
import { Tip } from "../../ui/Tooltip";
import { isMac } from "../../infra/platform";
import { SleepSwitch } from "./SleepSwitch";
import { syncBrowsers } from "../browser/BrowserView";
import { UpdateBar } from "../updates/UpdateBar";
import { listMenu, workspaceMenu } from "../workspaces/menus";
import { AccountLimits } from "./AccountLimits";
import { ComputerLoad } from "./ComputerLoad";

const ROW = "group flex w-full items-center gap-2 pr-2 pl-3";

const RowAction = ({ children }: { children: ReactNode }) => <span className="hidden group-focus-within:flex group-hover:flex">{children}</span>;

function DropLine() {
  return (
    <div data-drop className="relative h-0">
      <div className="absolute inset-x-0 -top-px h-0.5 bg-accent" />
    </div>
  );
}

/** Where a dragged workspace would land: the line stands above `line`, or at the end (`null`) of its `zone`: a section, or what the session of that id opened. */
interface Drop {
  zone: string;
  line: string | null;
  before: string | null;
}

/** Follows a workspace being dragged, with all it opened. The host keeps it with its session and the pinned ones first, so it lands only among those of its own session that are pinned like it. */
function drag(e: React.PointerEvent<HTMLElement>, ws: Workspace, zone: string, mark: (drop: Drop | null) => void) {
  if (e.button !== 0 || (e.target as HTMLElement).closest("button, input")) return;
  const family = e.currentTarget.closest<HTMLElement>("[data-family]")!;
  const start = e.clientY;
  let drop: Drop | null = null;
  const beside = (f: Element): f is HTMLElement => f !== family && f instanceof HTMLElement && !!f.dataset.family && !!f.dataset.first === !!ws.pinned && findWs(f.dataset.family)?.parent === ws.parent;
  const move = (ev: PointerEvent) => {
    if (!drop && Math.abs(ev.clientY - start) < 5) return;
    const all = [...family.parentElement!.children].filter((f): f is HTMLElement => f !== family && f instanceof HTMLElement && !!f.dataset.family);
    const others = all.filter(beside);
    if (!others.length) return;
    const above = others.filter((f) => ev.clientY > f.getBoundingClientRect().top + f.offsetHeight / 2).length;
    const next = others[above];
    const line = next ?? all[all.indexOf(others[above - 1]) + 1];
    drop = { zone, line: line?.dataset.family ?? null, before: next?.dataset.family ?? null };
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

export function Row({ active, short, className, children, ...props }: { active?: boolean; short?: boolean; children: ReactNode } & React.HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      {...props}
      tabIndex={0}
      data-active={active || undefined}
      className={cn(ROW, short ? "min-h-control-sm text-xs" : "min-h-control", "focus-ring", active ? "cursor-bar bg-selected font-medium" : "hover:bg-hover", className)}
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
    "data-pinned": ws.pinned || undefined,
    onPointerDown: onDrag,
    onClick: () => activate(ws.id),
    onDoubleClick: () => startRename("ws", ws.id),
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

const PR_TONE = {
  failed: "text-danger",
  running: "text-warn",
  draft: "text-ink-muted hover:text-ink",
  cancelled: "text-ink-muted hover:text-ink",
  ready: "text-ok",
  merged: "text-ink-muted hover:text-ink",
  closed: "text-ink-muted hover:text-ink",
};
const PR_OVER = { merged: GitMerge, closed: GitPullRequestClosed };

/** Opens the pull request of a row's agent, without the row taking the click. */
function PullRequestLink({ pr }: { pr: PullRequest }) {
  const stop = (e: React.MouseEvent) => e.stopPropagation();
  const look = pullRequestLook(pr);
  const icon = pr.over ? PR_OVER[pr.over] : pr.draft ? GitPullRequestDraft : GitPullRequest;
  const name = [pullRequestName(pr), checksName(pr), turnName(pr)].filter(Boolean).join(". ");
  return (
    <button
      type="button"
      data-pull-request={look}
      aria-label={name}
      className={cn("-mx-1 flex shrink-0 items-center gap-0.5 self-center rounded-xs px-1 py-0.5 font-mono text-micro font-medium focus-ring hover:bg-hover", PR_TONE[look])}
      onClick={(e) => {
        e.stopPropagation();
        void openUrl(pr.url);
      }}
      onDoubleClick={stop}
    >
      <Icon node={icon} size={10} />
      {pr.number}
    </button>
  );
}

const CONTEXT_TONE = { calm: "text-ink-muted", large: "text-warn", "too-large": "text-danger" };

/** When the first agent of a workspace goes on that waits for its limit to reset. */
function goesOn(ws: Workspace): number | null {
  const tabs = app.host?.tabs ?? {};
  const times = panes(ws.root).flatMap((pane) => pane.tabs.flatMap((id) => tabs[id]?.goesOnAt ?? []));
  return times.length ? Math.min(...times) : null;
}

/** What the tooltip says about the context and the used limits. */
function Usage({ ws }: { ws: Workspace }) {
  const context = contextOf(ws, app.host?.tabs ?? {});
  const spent = (ws.spent ?? []).map((s) => ({ ...s, said: spentName(s), name: ws.peer ? "" : app.host?.accounts.find((a) => a.id === s.account)?.name })).filter((s) => s.said);
  return (
    <>
      {context && <div className={CONTEXT_TONE[contextLook(context)]}>Context {shortTokens(context.tokens)}</div>}
      {context?.cold && <div className="text-ink-muted">Cache cold: next prompt costs more</div>}
      {spent.map(({ account, said, name }) => (
        <div key={account} className="text-ink-muted">
          {name && spent.length > 1 ? `${name}: ${said}` : said}
        </div>
      ))}
    </>
  );
}

/** An older computer does not say which terminal has a question, only that one in the workspace does. */
function groupsOf(ws: Workspace): AgentGroup[] {
  const groups = agentsIn(ws.root, app.host?.tabs ?? {}, ws.peer ? [] : app.host?.accounts);
  if (ws.waiting && groups.length && !groups.some((g) => g.waiting)) groups[0].waiting = 1;
  return groups;
}

/** One line of the tooltip for a group of agents. */
function agentLine({ agent, account, open, working, waiting }: AgentGroup) {
  const name = [...new Set([agent ? NAMES[agent] : "Terminal", account])].filter(Boolean).join(", ");
  const said = [waiting && `${open > 1 ? `${waiting} of ${open} ` : ""}waiting for you`, working && `${open > 1 ? `${working} of ${open} ` : ""}working`].filter(Boolean).join(", ");
  return said || open > 1 ? `${name}: ${said || `${open} open`}` : name;
}

/** What the user has to do, why, and since when it waits. */
const AboutNeed = ({ need }: { need: Need }) => (
  <>
    <div className="[overflow-wrap:anywhere] text-accent">{needName(need)}</div>
    {need.since && <div className="text-ink-muted">Waits since {when(need.since)}</div>}
  </>
);

/** What a row says when pointed at: all it has no room for. */
function About({ ws, startedBy }: { ws: Workspace; startedBy?: string | null }) {
  const pr = ws.pullRequest;
  const checks = pr ? checksName(pr) : "";
  const turn = pr ? turnName(pr) : "";
  const waits = goesOn(ws);
  return (
    <>
      <div>{ws.name}</div>
      {ws.needs && <AboutNeed need={ws.needs} />}
      {!ws.needs && !!ws.waiting && <div className="text-accent">Waits for you</div>}
      {ws.busy && <div className="text-working">Working</div>}
      {ws.flow && <div className="text-ink-muted">{ws.flow === "auto" ? "Goes to the merge without you" : "Will need your look"}</div>}
      {ws.stuckUntil && waits === null && <div className="text-warn">Limit is full until {when(ws.stuckUntil)}</div>}
      {ws.pinned && <div className="text-ink-muted">Pinned</div>}
      {startedBy && <div className="text-ink-muted">Started by {startedBy}</div>}
      <div className="font-mono text-micro text-ink-muted">{ws.repos?.join(", ") || "No repository"}</div>
      {(pr || byAgent(ws)) && <div className="text-ink-muted">{pr ? pullRequestName(pr) : "No pull request"}</div>}
      {checks && <div className="text-ink-muted">{checks}</div>}
      {turn && <div className="[overflow-wrap:anywhere] text-ink-muted">{turn}</div>}
      {groupsOf(ws).map((group) => (
        <div key={`${group.agent} ${group.account}`} className={group.waiting ? "text-accent" : group.working ? "text-working" : "text-ink-muted"}>
          {agentLine(group)}
        </div>
      ))}
      {waits !== null && <div className="text-ink-muted">Limit reached: goes on by itself {when(waits)}</div>}
      <Usage ws={ws} />
    </>
  );
}

function Attention({ need, action }: { need: Need; action: () => void }) {
  return (
    <button
      type="button"
      data-todo={need.kind}
      title={needName(need)}
      className="shrink-0 rounded-xs px-1 text-xs font-medium text-accent focus-ring hover:bg-selected"
      onClick={(event) => {
        event.stopPropagation();
        action();
      }}
      onDoubleClick={(event) => event.stopPropagation()}
    >
      {DO[need.kind]}
    </button>
  );
}

function WorkspaceRow({ ws, child, onDrag }: { ws: Workspace; child: boolean; onDrag?: OnDrag }) {
  const { place } = useApp();
  const active = ws.id === place.active;
  const start = ws.desktop ? "Claude desktop" : (findWs(ws.parent ?? undefined)?.name ?? ws.startedBy);
  const stale = !ws.needs && isStale(ws);
  const wake = () => {
    if (ws.needs?.kind === "call" && !ws.peer) openDialog({ kind: "calls" });
    else activate(ws.id);
  };
  return (
    <Tip label={<About ws={ws} startedBy={start} />} side="right">
      <Row
        {...rowActions(ws, onDrag)}
        active={active}
        short
        data-opened={byAgent(ws) || undefined}
        data-level={child ? 2 : 1}
        data-stale={stale || undefined}
        className={cn("gap-1.5 py-0.5 pl-4", child && "pl-6", stale && STALE)}
      >
        <span className="flex w-3 shrink-0 items-center justify-center">
          {ws.busy && <span data-working role="img" aria-label="Working" className="size-1.5 rounded-full bg-working" />}
          {!ws.needs && !!ws.waiting && <span data-waiting role="img" aria-label="Waits for you" className="size-1.5 rounded-full bg-accent" />}
        </span>
        <Name ws={ws} className="text-xs">
          <span data-ws-name className="min-w-0 flex-1 truncate">{ws.name}</span>
        </Name>
        {ws.needs ? <Attention need={ws.needs} action={wake} /> : ws.flow && (
          <span data-flow={ws.flow} role="img" aria-label={ws.flow === "auto" ? "Autopilot" : "Needs your look later"} className="flex shrink-0 text-ink-faint">
            <Icon node={ws.flow === "auto" ? GitMerge : Eye} size={11} />
          </span>
        )}
        {ws.pullRequest && <PullRequestLink pr={ws.pullRequest} />}
      </Row>
    </Tip>
  );
}

function UnattachedPullRequest({ pr }: { pr: OpenPullRequest }) {
  const open = () => void openUrl(pr.url);
  return (
    <Tip label={<><div>{pr.title}</div><AboutNeed need={pr.needs!} /><div className="text-ink-muted">Opens on GitHub · no agent here</div></>} side="right">
      <Row short data-unattached-pr className="gap-1.5 pl-4" onClick={open}>
        <span className="w-3 shrink-0" />
        <span className="min-w-0 flex-1 truncate">{pr.title}</span>
        <Attention need={pr.needs!} action={open} />
        <PullRequestLink pr={pr} />
      </Row>
    </Tip>
  );
}

function GroupAttention({ count }: { count: number }) {
  return count > 0 && (
    <span data-group-attention className="ml-auto shrink-0 rounded-sm bg-selected px-1.5 font-mono text-micro text-accent" aria-label={`${count} waiting for you`}>
      {count}
    </span>
  );
}

function Repositories({ computer, groups, drop, onDrop }: { computer: string; groups: ReturnType<typeof repositoryGroups>; drop?: Drop | null; onDrop?: (drop: Drop | null) => void }) {
  const { place } = useApp();
  return (
    <div className="pb-1">
      {groups.map(({ key, name, rows }) => {
        const id = `repository ${computer} ${key}`;
        const folded = place.collapsed.includes(id);
        const here = drop?.zone === id ? drop : null;
        return (
          <section aria-label={name} data-repository={key} key={key} className="mb-1">
            <button type="button" aria-expanded={!folded} title={key.includes("/") ? key : undefined} onClick={() => fold(id)} className="group flex h-6 w-full items-center gap-1.5 px-3 text-left text-xs font-medium text-ink-muted focus-ring hover:text-ink">
              <Icon node={folded ? ChevronRight : ChevronDown} size={11} className="shrink-0 text-ink-faint" />
              <span className="min-w-0 flex-1 truncate">{name}</span>
              {folded && <GroupAttention count={rows.filter(needsAttention).length} />}
            </button>
            {!folded && <div>
              {rows.map((row) => {
                if ("pr" in row) return <UnattachedPullRequest key={row.pr.url} pr={row.pr} />;
                const { ws, child } = row;
                return (
                  <Fragment key={ws.id}>
                    {here?.line === ws.id && <DropLine />}
                    <div data-family={ws.id} data-first={ws.pinned || undefined}>
                      <WorkspaceRow ws={ws} child={child} onDrag={onDrop && ((event) => drag(event, ws, id, onDrop))} />
                    </div>
                  </Fragment>
                );
              })}
              {here?.line === null && <DropLine />}
            </div>}
          </section>
        );
      })}
    </div>
  );
}

function UnattachedCalls() {
  const count = useApp().host?.calls?.filter((call) => !call.workspace).length ?? 0;
  if (!count) return null;
  return <IconButton label={`Approve held calls (${count})`} icon={ShieldAlert} className="text-accent" tipSide="top" onClick={() => openDialog({ kind: "calls" })} />;
}

/** A computer's line: folds its workspaces away, and keeps saying what needs the user while they are. */
function ComputerRow({ id, name, system, rows, children }: { id: string; name: string; system?: System | null; rows: RepositoryRow[]; children: ReactNode }) {
  const { place } = useApp();
  const folded = place.collapsed.includes(id);
  const waiting = rows.filter(needsAttention).length;
  return (
    <div data-computer className="group flex h-7 items-center gap-2 px-2.5 text-ink-secondary">
      <button type="button" aria-expanded={!folded} className="flex min-w-0 flex-1 items-center gap-2 self-stretch text-left focus-ring" onClick={() => fold(id)}>
        {system && <SystemMark system={system} />}
        <span className="min-w-0 truncate text-sm font-semibold">{name}</span>
        <Icon node={folded ? ChevronRight : ChevronDown} size={12} className={cn("shrink-0 text-ink-muted", !folded && "opacity-0 group-focus-within:opacity-100 group-hover:opacity-100")} />
      </button>
      {folded && <GroupAttention count={waiting} />}
      {children}
    </div>
  );
}

function PeerHeader({ peer, rows }: { peer: Peer; rows: RepositoryRow[] }) {
  const seen = peer.lastSeen ? `, last seen ${when(peer.lastSeen)}` : "";
  const status = peer.online ? "Online" : `Offline${seen}${peer.error ? ` (${peer.error})` : ""}`;
  return (
    <Tip label={status} side="right">
      <div data-peer={peer.id} data-online={peer.online || undefined} data-status={status} className="mt-3 border-t border-line/60 pt-1.5">
        <ComputerRow id={peer.id} name={peer.name} system={peer.system} rows={rows}>
          {peer.online ? (
            <>
              {peer.windows && <IconButton label="Show its screens" icon={Monitor} size="xs" tip={false} onClick={() => showScreens(peer)} />}
              <IconButton label="New workspace there" icon={Plus} size="xs" tip={false} onClick={() => newWorkspaceOn(peer.id)} />
            </>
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
  const [drop, setDrop] = useState<Drop | null>(null);
  const own = host ? repositoryGroups(host) : [];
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
        <ComputerRow id="self" name={host?.computer || "This computer"} system={host?.system} rows={own.flatMap((group) => group.rows)}>
          {host?.mine?.error && (
            <Tip side="right" label={`GitHub could not update pull requests${host.mine.at ? `, last checked ${clock(host.mine.at)}` : ""}. ${host.mine.error}`}>
              <span tabIndex={0} role="img" aria-label="GitHub could not update pull requests" className="shrink-0 rounded-sm text-warn focus-ring"><Icon node={CircleAlert} size={12} /></span>
            </Tip>
          )}
          <IconButton label="New workspace" icon={Plus} size="xs" tip={false} onClick={openLauncher} />
        </ComputerRow>
      </div>
      {!place.collapsed.includes("self") && (
        <div>
          <Repositories computer="self" groups={own} drop={drop} onDrop={setDrop} />
        </div>
      )}
      {host?.peers.map((peer) => {
        const theirs = repositoryGroups(host, peer.id);
        return (
          <Fragment key={peer.id}>
            <PeerHeader peer={peer} rows={theirs.flatMap((group) => group.rows)} />
            {!place.collapsed.includes(peer.id) && (
              <div>
                <Repositories computer={peer.id} groups={theirs} />
              </div>
            )}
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
          <Tip
            key={id}
            side="right"
            label={
              <>
                <div>{t.label}</div>
                <div className="font-mono text-micro text-ink-muted">{t.repo || "No repository"}</div>
                <div className="text-ink-muted">Show in the current pane</div>
              </>
            }
          >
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
      <WorkspaceList />
      <Detached />
      <UpdateBar />
      <AccountLimits />
      <div data-sidebar-bar className="flex h-titlebar shrink-0 items-center gap-1 border-t border-line px-2">
        <IconButton label="Settings" icon={Settings} tipSide="top" onClick={() => openSettings()} />
        <SleepSwitch />
        <UnattachedCalls />
        <div className="@container flex min-w-0 flex-1 justify-end pr-1">
          <ComputerLoad />
        </div>
      </div>
      <div className="absolute top-0 -right-1 layer-handle h-full w-1.5 cursor-col-resize" onPointerDown={resize} />
    </aside>
  );
}
