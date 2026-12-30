import { ChevronDown, ChevronRight, GitMerge, GitPullRequest, GitPullRequestClosed, GitPullRequestDraft, Hourglass, Monitor, Plus, Settings, Terminal, X } from "lucide";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Fragment, useEffect, useState, type ReactNode } from "react";
import {
  activate,
  activeWs,
  closeTab,
  closeWorkspace,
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
import { app, changed, keepPlace, useApp } from "../../app/store";
import { contextLook, shortTokens, spentName } from "../../domain/context";
import { checksName, indent, numberWidth, pullRequestLook, pullRequestName, turnName, type Family, type Session } from "../../domain/families";
import { agentsIn, contextOf, focusedPane, panes, shownAgents, type AgentGroup } from "../../domain/layout";
import { hitAt, when } from "../../domain/limits";
import type { Need, Peer, PullRequest, State, System, Workspace } from "../../domain/types";
import { needName, sections } from "../../domain/waiting";
import { IconButton } from "../../ui/Button";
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
import { ForYou } from "./ForYou";

/** Below this width of the sidebar rows show fewer agents and smaller steps. */
const NARROW = 270;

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
function PullRequestLink({ pr, digits }: { pr: PullRequest; digits: number }) {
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
      onAuxClick={stop}
    >
      <Icon node={icon} size={10} />
      {`${pr.number}`.padStart(digits, "0")}
    </button>
  );
}

/** Stands in the place of a pull request while there is none, as wide as its sign and number. */
function NoPullRequest({ digits }: { digits: number }) {
  return (
    <span data-no-pull-request role="img" aria-label="No pull request" className="flex shrink-0 items-center gap-0.5 self-center font-normal text-ink-faint opacity-60">
      <Icon node={GitPullRequest} size={10} />
      {"–".repeat(digits)}
    </span>
  );
}

/** The column before the name that signs and names line up by; a workspace of the user's own has it only with a pull request. */
export function PullRequestColumn({ pr, always }: { pr: PullRequest | null | undefined; always?: boolean }) {
  const digits = numberWidth(rowsWithNumbers(useApp().host));
  if (!pr && !always) return null;
  return (
    <span className="flex shrink-0 font-mono text-micro" style={{ width: `calc(12px + ${digits}ch)` }}>
      {pr ? <PullRequestLink pr={pr} digits={digits} /> : <NoPullRequest digits={digits} />}
    </span>
  );
}

/** Every pull request that may stand in the sidebar, so that all numbers have the same width. */
const rowsWithNumbers = (host: State | null) => [...(host?.workspaces ?? []), ...(host?.mine?.list ?? []).filter((pr) => pr.needs).map((pr) => ({ pullRequest: pr }))];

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

function WaitsForReset({ ws }: { ws: Workspace }) {
  const at = goesOn(ws);
  if (at === null) return null;
  const { day, time } = hitAt(at);
  return (
    <span data-goes-on role="img" aria-label={`Waits for its limit to reset, goes on ${when(at)}`} className="flex shrink-0 items-center gap-0.5 font-mono text-micro font-normal text-ink-muted">
      <Icon node={Hourglass} size={10} />
      {day || time}
    </span>
  );
}

/** Which pull request is merged before the conflict of this row's is solved. */
function WaitsForTurn({ ws }: { ws: Workspace }) {
  const pr = ws.pullRequest;
  if (!pr || !turnName(pr)) return null;
  return (
    <span data-waits-for role="img" aria-label={turnName(pr)} className="shrink-0 font-mono text-micro font-normal text-ink-muted">
      after #{pr.waitsFor!.number}
    </span>
  );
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

/** Whose agents work here, at the right end of every row so that the icons stand under each other; a ring turns around each that works, and one that waits for the user has a dot. */
function Agents({ ws }: { ws: Workspace }) {
  const { shown, more } = shownAgents(groupsOf(ws), app.place.sidebarWidth < NARROW ? 2 : 3);
  return (
    <span data-agents className="flex min-w-3 shrink-0 items-center justify-end gap-2">
      {more.length > 0 && <span className={cn("font-mono text-micro font-normal", more.some((g) => g.working) ? "text-accent" : "text-ink-muted")}>+{more.length}</span>}
      {shown.map(({ agent, account, working, waiting }) => (
        <span key={`${agent} ${account}`} data-agent={agent ?? "terminal"} className={cn("relative flex", working ? "text-working" : "text-ink-muted", !working && !waiting && "opacity-45")}>
          {working > 0 && <span data-working role="img" aria-label="Working" className="working-ring motion-safe:animate-working" />}
          {agent ? <ProviderIcon provider={agent} size={12} plain className={working ? "text-working" : "text-ink-muted"} /> : <Icon node={Terminal} size={12} />}
          {waiting > 0 && <span data-waiting role="img" aria-label="Waits for you" className="absolute -top-[3px] -right-[3px] size-[7px] rounded-full bg-accent ring-1 ring-chrome" />}
        </span>
      ))}
    </span>
  );
}

/** One line of the tooltip for a group of agents. */
function agentLine({ agent, account, open, working, waiting }: AgentGroup) {
  const name = [...new Set([agent ? NAMES[agent] : "Terminal", account])].filter(Boolean).join(", ");
  const said = [waiting && `${open > 1 ? `${waiting} of ${open} ` : ""}waiting for you`, working && `${open > 1 ? `${working} of ${open} ` : ""}working`].filter(Boolean).join(", ");
  return said || open > 1 ? `${name}: ${said || `${open} open`}` : name;
}

/** What the user has to do, why, and since when it waits. */
export const AboutNeed = ({ need }: { need: Need }) => (
  <>
    <div className="[overflow-wrap:anywhere] text-accent">{needName(need)}</div>
    {need.since && <div className="text-ink-muted">Waits since {when(need.since)}</div>}
  </>
);

/** What a row says when pointed at: all it has no room for. */
export function About({ ws, startedBy, none }: { ws: Workspace; startedBy?: string | null; none?: boolean }) {
  const pr = ws.pullRequest;
  const checks = pr ? checksName(pr) : "";
  const turn = pr ? turnName(pr) : "";
  const waits = goesOn(ws);
  return (
    <>
      <div>{ws.name}</div>
      {ws.needs && <AboutNeed need={ws.needs} />}
      {!ws.needs && ws.flow && <div className="text-ink-muted">{ws.flow === "auto" ? "Goes to the merge without you" : "Will need your look"}</div>}
      {ws.stuckUntil && waits === null && <div className="text-warn">Limit is full until {when(ws.stuckUntil)}</div>}
      {ws.pinned && <div className="text-ink-muted">Pinned</div>}
      {startedBy && <div className="text-ink-muted">Started by {startedBy}</div>}
      <div className="font-mono text-micro text-ink-muted">{ws.repos?.join(", ") || "No repository"}</div>
      {(pr || none) && <div className="text-ink-muted">{pr ? pullRequestName(pr) : "No pull request"}</div>}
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

function WorkspaceRow({ ws, onDrag }: { ws: Workspace; onDrag?: OnDrag }) {
  const { place } = useApp();
  const stale = isStale(ws);
  return (
    <Tip label={<About ws={ws} />} side="right">
      <Row {...rowActions(ws, onDrag)} active={ws.id === place.active} data-stale={stale || undefined} className={cn(stale && STALE)}>
        <PullRequestColumn pr={ws.pullRequest} />
        <Name ws={ws} className="text-lg">
          <span data-ws-name className="min-w-0 flex-1 truncate text-lg">
            {ws.name}
          </span>
        </Name>
        {!ws.pinned && <CloseWorkspace ws={ws} />}
        <WaitsForTurn ws={ws} />
        <WaitsForReset ws={ws} />
        <ContextSize ws={ws} />
        <Agents ws={ws} />
      </Row>
    </Tip>
  );
}

/** When the full account of a row's agent has room again, with the day if that is not today. */
function StuckUntil({ at }: { at: number }) {
  const { day, time } = hitAt(at);
  return (
    <span data-stuck className="shrink-0 font-mono text-micro text-warn">
      until {day && `${day} `}
      {time}
    </span>
  );
}

/** A workspace an agent or the Claude desktop app opened: one short line, under its session if that one is here. `quiet` steps back, `todo` says what the user does about it. */
export function OpenedRow({ ws, session, level, quiet, todo, onDrag }: { ws: Workspace; session: Session; level: number; quiet?: boolean; todo?: ReactNode; onDrag?: OnDrag }) {
  const { place } = useApp();
  const stale = !todo && isStale(ws);
  const active = ws.id === place.active;
  const narrow = place.sidebarWidth < NARROW;
  return (
    <Tip label={<About ws={ws} startedBy={session.name} none />} side="right">
      <Row
        {...rowActions(ws, onDrag)}
        active={active}
        short
        data-opened
        data-level={level}
        data-stale={stale || undefined}
        style={{ paddingLeft: `calc(var(--spacing) * 3 + ${indent(level, narrow)}px)` }}
        className={cn(!active && (todo ? "text-ink" : "text-ink-secondary"), (stale || (quiet && !active && !ws.stuckUntil && goesOn(ws) === null)) && STALE)}
      >
        <PullRequestColumn pr={ws.pullRequest} always />
        <Name ws={ws} className="text-xs">
          <span data-ws-name className="min-w-0 flex-1 truncate">
            {ws.name}
          </span>
        </Name>
        {!ws.pinned && <CloseWorkspace ws={ws} />}
        <WaitsForTurn ws={ws} />
        <WaitsForReset ws={ws} />
        <ContextSize ws={ws} />
        {ws.stuckUntil && goesOn(ws) === null && <StuckUntil at={ws.stuckUntil} />}
        {todo}
        <Agents ws={ws} />
      </Row>
    </Tip>
  );
}

/** Whom a task without a session over it names as the one that started it. */
export const starterOf = (ws: Workspace): Session => ({ id: "", name: ws.desktop ? "Claude desktop" : (ws.startedBy ?? "another agent") });

/** Workspaces that stand beside each other, each with what it opened under it. */
export function Families({ list, zone, session, level = 0, tasks, quiet, drop, onDrop }: { list: Family[]; zone: string; session?: Session; level?: number; tasks?: boolean; quiet?: boolean; drop?: Drop | null; onDrop?: (drop: Drop | null) => void }) {
  const here = drop && drop.zone === zone ? drop : null;
  return (
    <>
      {list.map(({ ws, opened }) => {
        const onDrag: OnDrag | undefined = onDrop && ((e) => drag(e, ws, zone, onDrop));
        const task = tasks ? starterOf(ws) : undefined;
        const under = session ?? task;
        const at = task ? 1 : level;
        return (
          <Fragment key={ws.id}>
            {here?.line === ws.id && <DropLine />}
            <div data-family={ws.id} data-first={ws.pinned || undefined}>
              {under ? <OpenedRow ws={ws} session={under} level={at} quiet={quiet} onDrag={onDrag} /> : <WorkspaceRow ws={ws} onDrag={onDrag} />}
              {opened.length > 0 && (
                <div role="group" aria-label={`Started by ${ws.name}`} className="bg-canvas">
                  <Families list={opened} zone={ws.id} session={ws} level={at + 1} quiet={quiet} drop={drop} onDrop={onDrop} />
                </div>
              )}
            </div>
          </Fragment>
        );
      })}
      {here && here.line === null && <DropLine />}
    </>
  );
}

/** What stands under a computer, each kind below its heading; what goes on without the user steps back and folds away. */
function Sections({ computer, workspaces, drop, onDrop }: { computer: string; workspaces: Workspace[]; drop?: Drop | null; onDrop?: (drop: Drop | null) => void }) {
  const { place } = useApp();
  const id = `autopilot ${computer}`;
  return sections(workspaces).map(({ name, list }) => {
    const auto = name === "Autopilot";
    const folded = auto && place.collapsed.includes(id);
    const label = "label-mono px-3 pt-1.5 pb-0.5 text-ink-faint";
    return (
      <section key={name} aria-label={name} data-section={name}>
        {auto ? (
          <button type="button" aria-expanded={!folded} className={cn(label, "group flex w-full items-center gap-2 text-left focus-ring hover:text-ink-muted")} onClick={() => fold(id)}>
            {name}
            <span>{list.length}</span>
            <Icon node={folded ? ChevronRight : ChevronDown} size={12} className={cn(!folded && "opacity-0 group-focus-visible:opacity-100 group-hover:opacity-100")} />
          </button>
        ) : (
          <div aria-hidden className={label}>
            {name}
          </div>
        )}
        {!folded && (
          <div>
            <Families list={list} zone={name} tasks={name !== "Workspaces"} quiet={auto} drop={drop} onDrop={onDrop} />
          </div>
        )}
      </section>
    );
  });
}

/** A computer's line: folds its workspaces away, and keeps saying what needs the user while they are. */
function ComputerRow({ id, name, system, workspaces, children }: { id: string; name: string; system?: System | null; workspaces: Workspace[]; children: ReactNode }) {
  const { place } = useApp();
  const folded = place.collapsed.includes(id);
  const waiting = workspaces.some((w) => w.waiting > 0);
  return (
    <div data-computer className="group flex h-7 items-center gap-2 border-b border-line-strong bg-overlay pr-2 pl-3">
      <button type="button" aria-expanded={!folded} className="flex min-w-0 flex-1 items-center gap-2 self-stretch text-left focus-ring" onClick={() => fold(id)}>
        {system && <SystemMark system={system} />}
        <span className="label-mono min-w-0 truncate">{name}</span>
        <Icon node={folded ? ChevronRight : ChevronDown} size={12} className={cn("shrink-0 text-ink-muted", !folded && "opacity-0 group-focus-within:opacity-100 group-hover:opacity-100")} />
      </button>
      {folded && workspaces.some((w) => w.busy) && <StatusDot tone="busy" />}
      {folded && waiting && <StatusDot tone="unread" className="size-2" />}
      {children}
    </div>
  );
}

function PeerHeader({ peer, workspaces }: { peer: Peer; workspaces: Workspace[] }) {
  const seen = peer.lastSeen ? `, last seen ${when(peer.lastSeen)}` : "";
  const status = peer.online ? "Online" : `Offline${seen}${peer.error ? ` (${peer.error})` : ""}`;
  return (
    <Tip label={status} side="right">
      <div data-peer={peer.id} data-online={peer.online || undefined} data-status={status} className="mt-4 border-t border-line-strong">
        <ComputerRow id={peer.id} name={peer.name} system={peer.system} workspaces={workspaces}>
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
      <ForYou />
      <div data-own-computer>
        <ComputerRow id="self" name={host?.computer || "This computer"} system={host?.system} workspaces={own}>
          <IconButton label="New workspace" icon={Plus} size="xs" tip={false} onClick={openLauncher} />
        </ComputerRow>
      </div>
      {!place.collapsed.includes("self") && (
        <div>
          <Sections computer="self" workspaces={own} drop={drop} onDrop={setDrop} />
        </div>
      )}
      {host?.peers.map((peer) => {
        const theirs = host.workspaces.filter((w) => w.peer === peer.id);
        return (
          <Fragment key={peer.id}>
            <PeerHeader peer={peer} workspaces={theirs} />
            {!place.collapsed.includes(peer.id) && (
              <div>
                <Sections computer={peer.id} workspaces={theirs} />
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
      <AccountLimits />
      <WorkspaceList />
      <Detached />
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
