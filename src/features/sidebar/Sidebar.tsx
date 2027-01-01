import { ChevronDown, ChevronRight, Eye, FastForward, GitMerge, GitPullRequest, GitPullRequestClosed, GitPullRequestDraft, Laptop, Monitor, Plus, Settings, ShieldAlert, Terminal, X } from "lucide";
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
import { app, changed, keepPlace, openDialog, openMenu, useApp, type MenuEntry } from "../../app/store";
import { contextLook, shortTokens, spentName } from "../../domain/context";
import { byAgent, checksName, pullRequestLook, pullRequestName, turnName } from "../../domain/families";
import { agentsIn, contextOf, focusedPane, panes, shownAgents, type AgentGroup } from "../../domain/layout";
import { when } from "../../domain/limits";
import type { Need, Peer, PullRequest, Workspace } from "../../domain/types";
import { needName, needsAttention, repositoryGroups } from "../../domain/waiting";
import { IconButton } from "../../ui/Button";
import { GithubMark } from "../../ui/brand/GithubMark";
import { NAMES, ProviderIcon } from "../../ui/brand/ProviderIcon";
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
  const beside = (f: Element): f is HTMLElement => {
    if (f === family || !(f instanceof HTMLElement) || !!f.dataset.first !== !!ws.pinned) return false;
    const other = findWs(f.dataset.family);
    return !!other && other.peer === ws.peer && other.parent === ws.parent;
  };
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
const PR_DONE = { merged: GitMerge, closed: GitPullRequestClosed };

function PullRequestLink({ pr }: { pr: PullRequest }) {
  const look = pullRequestLook(pr);
  const icon = pr.over ? PR_DONE[pr.over] : pr.draft ? GitPullRequestDraft : GitPullRequest;
  const label = [pullRequestName(pr), checksName(pr), turnName(pr)].filter(Boolean).join(". ");
  return (
    <button
      type="button"
      data-pull-request={look}
      aria-label={label}
      className={cn("-ml-1 inline-flex shrink-0 items-center gap-0.5 rounded-xs px-1 py-0.5 font-mono text-micro font-medium focus-ring hover:bg-selected", PR_TONE[look])}
      onClick={(event) => {
        event.stopPropagation();
        void openUrl(pr.url);
      }}
      onDoubleClick={(event) => event.stopPropagation()}
    >
      <Icon node={icon} size={11} />
      {pr.number}
    </button>
  );
}

const CONTEXT_TONE = { calm: "text-ink-muted", large: "text-warn", "too-large": "text-danger" };

/** How large the context of a row's agent is, once it is large enough to do something about it. */
function ContextSize({ ws }: { ws: Workspace }) {
  const context = contextOf(ws, app.host?.tabs ?? {});
  const look = context && contextLook(context);
  if (!look || look === "calm") return null;
  const size = shortTokens(context.tokens);
  return (
    <span data-context={look} role="img" aria-label={`Context ${size}`} className={cn("shrink-0 font-mono text-micro font-normal", CONTEXT_TONE[look])}>
      {size}
    </span>
  );
}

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
      {(pr || byAgent(ws)) && <div className={pr ? PR_TONE[pullRequestLook(pr)] : "text-ink-muted"}>{pr ? pullRequestName(pr) : "No pull request"}</div>}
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

function AttentionDot({ need }: { need?: Need | null }) {
  return (
    <span
      data-waiting
      data-need={need?.kind}
      role="img"
      aria-label={need ? needName(need) : "Waits for you"}
      className="size-[7px] shrink-0 rounded-full bg-accent ring-1 ring-chrome"
    />
  );
}

function AgentMarks({ ws }: { ws: Workspace }) {
  const tabs = app.host?.tabs ?? {};
  const groups = agentsIn(ws.root, tabs);
  const held = ws.needs?.kind === "call" && !ws.peer;
  const waiting = !held && !!(ws.needs || ws.waiting);
  const marked = groups.find((agent) => agent.waiting) ?? groups[0];
  const { shown, more } = shownAgents(groups, 3);
  const hiddenNeeds = waiting && more.includes(marked);
  if (!groups.length && !waiting) return null;
  return (
    <span data-agents className="flex shrink-0 items-center justify-end gap-2">
      {more.length > 0 && (
        <span className={cn("relative font-mono text-micro text-ink-muted", more.some((g) => g.working) && "text-working")}>
          +{more.length}
          {hiddenNeeds && <span className="absolute -top-0.5 -right-0.5"><AttentionDot need={ws.needs} /></span>}
        </span>
      )}
      {waiting && !marked && <AttentionDot need={ws.needs} />}
      {shown.map((group) => {
        const { agent, working } = group;
        const needs = waiting && (group.waiting > 0 || group === marked);
        return (
          <span key={agent ?? "terminal"} data-agent={agent ?? "terminal"} className="relative inline-flex">
            {working > 0 && <span data-working role="img" aria-label="Working" className="working-ring motion-safe:animate-working" />}
            <span className={cn("inline-flex", !working && !needs && "opacity-45")}>
              {agent ? (
                <ProviderIcon provider={agent} size={12} plain className={working ? "text-working" : "text-ink-muted"} />
              ) : (
                <Icon node={Terminal} size={12} className={working ? "text-working" : "text-ink-muted"} />
              )}
            </span>
            {needs && <span className="absolute -top-[3px] -right-[3px] flex"><AttentionDot need={ws.needs} /></span>}
          </span>
        );
      })}
    </span>
  );
}

function WorkspaceRow({ ws, child, mixedDevices, prDigits, onDrag }: { ws: Workspace; child: boolean; mixedDevices: boolean; prDigits: number; onDrag?: OnDrag }) {
  const { host, place } = useApp();
  const peer = ws.peer ? host?.peers.find((computer) => computer.id === ws.peer) : undefined;
  const device = ws.peer ? peer?.name : host?.computer;
  const system = ws.peer ? peer?.system : host?.system;
  const active = ws.id === place.active;
  const start = ws.desktop ? "Claude desktop" : (findWs(ws.parent ?? undefined)?.name ?? ws.startedBy);
  const stale = !ws.needs && isStale(ws);
  const held = ws.needs?.kind === "call" && !ws.peer;
  return (
    <Tip label={<><About ws={ws} startedBy={start} />{device && <div className="text-ink-muted">{device}</div>}</>} side="right">
      <Row
        {...rowActions(ws, onDrag)}
        active={active}
        data-opened={byAgent(ws) || undefined}
        data-level={child ? 2 : 1}
        data-stale={stale || undefined}
        className={cn("gap-1.5 py-0.5 pl-4 text-base", child && "pl-6", stale && STALE)}
      >
        <span className="flex shrink-0 font-mono text-micro" style={{ width: `calc(13px + ${prDigits}ch)` }}>
          {ws.pullRequest ? (
            <PullRequestLink pr={ws.pullRequest} />
          ) : (
            <span data-no-pull-request role="img" aria-label="No pull request" className="flex items-center gap-0.5 text-ink-faint opacity-60">
              <Icon node={GitPullRequest} size={11} />
              {"–".repeat(prDigits)}
            </span>
          )}
        </span>
        <Name ws={ws} className="text-base">
          <span data-ws-name className="min-w-0 flex-1 truncate">{ws.name}</span>
        </Name>
        <ContextSize ws={ws} />
        {held ? (
          <button
            type="button"
            data-todo="call"
            aria-label="Approve held call"
            title="Approve held call"
            className="inline-flex shrink-0 rounded-xs text-accent focus-ring hover:text-ink"
            onClick={(event) => {
              event.stopPropagation();
              openDialog({ kind: "calls" });
            }}
            onDoubleClick={(event) => event.stopPropagation()}
          >
            <Icon node={ShieldAlert} size={13} />
          </button>
        ) : ws.flow && (
          <span data-flow={ws.flow} role="img" aria-label={ws.flow === "auto" ? "Autopilot" : "Needs your look later"} className="flex shrink-0 text-ink-faint">
            <Icon node={ws.flow === "auto" ? FastForward : Eye} size={11} />
          </span>
        )}
        <AgentMarks ws={ws} />
        {mixedDevices && (
          <span data-workspace-device title={device} aria-label={device} className="flex w-3 shrink-0 text-ink-muted">
            {system ? <SystemMark system={system} /> : <Icon node={Monitor} size={12} />}
          </span>
        )}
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

function Repositories({ groups, drop, onDrop }: { groups: ReturnType<typeof repositoryGroups>; drop?: Drop | null; onDrop?: (drop: Drop | null) => void }) {
  const { place } = useApp();
  const prDigits = Math.max(1, ...groups.flatMap(({ rows }) => rows.map(({ ws }) => String(ws.pullRequest?.number ?? "").length)));
  return (
    <div className="pb-1">
      {groups.map(({ key, name, rows, mixedDevices }) => {
        const id = `repository ${key}`;
        const folded = place.collapsed.includes(id);
        const here = drop?.zone === id ? drop : null;
        return (
          <section aria-label={name} data-repository={key} key={key} className="mb-2">
            <button type="button" aria-expanded={!folded} title={key.includes("/") ? key : undefined} onClick={() => fold(id)} className="group flex h-7 w-full items-center gap-1.5 px-3 text-left text-sm font-medium text-ink-muted focus-ring hover:text-ink">
              <Icon node={folded ? ChevronRight : ChevronDown} size={11} className="shrink-0 text-ink-faint" />
              {key.includes("/") && <GithubMark />}
              <span className="min-w-0 flex-1 truncate">{name}</span>
              {folded && <GroupAttention count={rows.filter(needsAttention).length} />}
            </button>
            {!folded && <div>
              {rows.map(({ ws, child }) => (
                <Fragment key={ws.id}>
                  {here?.line === ws.id && <DropLine />}
                  <div data-family={ws.id} data-first={ws.pinned || undefined}>
                    <WorkspaceRow
                      ws={ws}
                      child={child}
                      mixedDevices={mixedDevices}
                      prDigits={prDigits}
                      onDrag={!ws.peer && onDrop ? (event) => drag(event, ws, id, onDrop) : undefined}
                    />
                  </div>
                </Fragment>
              ))}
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

function ComputerActions({ peers }: { peers: Peer[] }) {
  if (!peers.length) return null;
  const open = (event: React.MouseEvent<HTMLButtonElement>) => {
    const { left, bottom } = event.currentTarget.getBoundingClientRect();
    const items = peers.flatMap((peer): MenuEntry[] => {
      if (!peer.online) return [{ text: `${peer.name} · offline`, icon: Monitor, enabled: false, action: () => {} }];
      return [
        { text: `New workspace on ${peer.name}`, icon: Plus, action: () => newWorkspaceOn(peer.id) },
        ...(peer.windows ? [{ text: `Show screens on ${peer.name}`, icon: Monitor, action: () => showScreens(peer) }] : []),
      ];
    });
    openMenu(items, { x: left, y: bottom });
  };
  return <IconButton label="Computers" icon={Laptop} size="xs" onClick={open} />;
}

function WorkspaceList() {
  const { host } = useApp();
  const [drop, setDrop] = useState<Drop | null>(null);
  const groups = host ? repositoryGroups(host) : [];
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
      <div data-workspace-list-header className="flex h-9 items-center gap-1 px-2.5">
        <span className="flex-1 text-sm font-semibold">Sessions</span>
        <ComputerActions peers={host?.peers ?? []} />
        <IconButton label="New workspace" icon={Plus} size="xs" onClick={() => (host?.peers.length ? openDialog({ kind: "device" }) : openLauncher())} />
      </div>
      <Repositories groups={groups} drop={drop} onDrop={setDrop} />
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
