import { Columns2, Globe, Rows2, SquareTerminal, X } from "lucide";
import { useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { closeTab, finishRename, focusPane, newTab, request, selectTab, split, startRename } from "../../app/commands";
import { app, changed, useApp } from "../../app/store";
import { focusedPane, panes } from "../../domain/layout";
import type { Node, Pane, Workspace } from "../../domain/types";
import { BrandMark } from "../../ui/brand/BrandMark";
import { Button, IconButton } from "../../ui/Button";
import { ProviderIcon } from "../../ui/brand/ProviderIcon";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { StatusDot } from "../../ui/Parts";
import { RenameInput } from "../../ui/RenameInput";
import { Tip } from "../../ui/Tooltip";
import { BrowserBar } from "../browser/BrowserBar";
import { syncBrowsers } from "../browser/BrowserView";
import { WaitingPage } from "../waiting/Prototype";
import { Launcher } from "./Launcher";
import { tabMenu } from "./menus";
import { Trouble } from "./Trouble";
import { pruneViews, viewFor, views } from "./views";

export function Stages() {
  const { host, place, launcher } = useApp();
  useLayoutEffect(pruneViews);
  return (
    <div className="relative min-h-0 flex-1">
      {host?.workspaces.map((ws) => (
        <div key={ws.id} data-stage={ws.id} data-visible={ws.id === place.active || undefined} className={cn("absolute inset-0", ws.id === place.active ? "flex" : "hidden")}>
          <Branch key={ws.root.id} ws={ws} node={ws.root} />
        </div>
      ))}
      <Trouble />
      <WaitingPage />
      {launcher && <Launcher />}
      {[...views].map(([tab, view]) => (view.kind === "browser" ? createPortal(<BrowserBar view={view} onClose={() => closeTab(tab)} />, view.bar, tab) : null))}
    </div>
  );
}

function Branch({ ws, node }: { ws: Workspace; node: Node }) {
  return node.type === "pane" ? <PaneGroup ws={ws} pane={node} /> : <Split ws={ws} node={node} />;
}

function Split({ ws, node }: { ws: Workspace; node: Extract<Node, { type: "split" }> }) {
  const box = useRef<HTMLDivElement>(null);
  const [dragged, setDragged] = useState<number | null>(null);
  const ratio = dragged ?? node.ratio;
  const row = node.dir === "row";

  const drag = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const handle = e.currentTarget;
    handle.setPointerCapture(e.pointerId);
    const rect = box.current!.getBoundingClientRect();
    let next: number | null = null;
    const move = (ev: PointerEvent) => {
      const r = row ? (ev.clientX - rect.left) / rect.width : (ev.clientY - rect.top) / rect.height;
      next = Math.min(0.85, Math.max(0.15, r));
      setDragged(next);
      syncBrowsers();
    };
    const up = async () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("lostpointercapture", up);
      if (next === null) return;
      node.ratio = next;
      setDragged(null);
      await request("split.ratio", { workspace: ws.id, split: node.id, ratio: next });
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("lostpointercapture", up);
  };

  return (
    <div ref={box} className={cn("flex min-h-0 min-w-0 flex-1", row ? "flex-row" : "flex-col")}>
      <div className="flex min-h-0 min-w-0" style={{ flex: `${ratio} 1 0` }}>
        <Branch key={node.a.id} ws={ws} node={node.a} />
      </div>
      <div
        onPointerDown={drag}
        className={cn(
          "relative layer-raised shrink-0 bg-line-strong before:absolute before:inset-0",
          row ? "w-px cursor-col-resize before:-inset-x-1" : "h-px cursor-row-resize before:-inset-y-1",
          ws.peer && "pointer-events-none",
        )}
      />
      <div className="flex min-h-0 min-w-0" style={{ flex: `${1 - ratio} 1 0` }}>
        <Branch key={node.b.id} ws={ws} node={node.b} />
      </div>
    </div>
  );
}

function PaneGroup({ ws, pane }: { ws: Workspace; pane: Pane }) {
  const { place } = useApp();
  const body = useRef<HTMLDivElement>(null);
  const several = panes(ws.root).length > 1;
  const unfocused = several && focusedPane(ws, place.focused).id !== pane.id;
  const shown = ws.id === place.active;

  useLayoutEffect(() => {
    if (shown) viewFor(pane.active);
    for (const tab of pane.tabs) {
      const view = views.get(tab);
      if (!view) continue;
      if (view.el.parentElement !== body.current) body.current!.append(view.el);
      view.el.classList.toggle("visible", tab === pane.active);
      view.el.classList.toggle("dim", unfocused && view.kind === "term");
      if (view.kind === "term" && app.host?.tabs[tab]?.peer) view.scheduleFit();
    }
    if (shown) views.get(pane.active)?.mount();
  });

  return (
    <section data-pane={pane.id} className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden" onPointerDown={() => focusPane(ws.id, pane.id)}>
      <div
        className="flex h-tabbar shrink-0 items-center border-b border-line bg-chrome pr-1.5"
        onContextMenu={(e) => {
          e.preventDefault();
          const tab = (e.target as HTMLElement).closest<HTMLElement>("[data-tab-id]")?.dataset.tabId;
          if (tab) tabMenu(tab);
        }}
      >
        <div role="tablist" className="flex h-full min-w-0 flex-1 overflow-hidden">
          {pane.tabs.map((id) => (
            <PaneTab key={id} ws={ws} pane={pane} id={id} unfocused={unfocused} />
          ))}
        </div>
        <IconButton label="New terminal" icon={SquareTerminal} size="sm" onClick={() => newTab(ws, pane)} />
        {!ws.peer && <IconButton label="Open browser" icon={Globe} size="sm" onClick={() => newTab(ws, pane, "browser")} />}
        <IconButton label="Split right" icon={Columns2} size="sm" onClick={() => split("row", pane.active)} />
        <IconButton label="Split down" icon={Rows2} size="sm" onClick={() => split("col", pane.active)} />
      </div>
      <div className="relative flex min-h-0 min-w-0 flex-1">
        <div ref={body} className="flex min-h-0 min-w-0 flex-1" />
        <Switching to={app.host?.tabs[pane.active]?.switching} />
        <CloseAsked tab={pane.active} asked={app.host?.tabs[pane.active]?.closeAsked} with={(app.host?.tabs[pane.active]?.closeWith ?? []).map((t) => app.host?.tabs[t]?.label ?? t)} />
        <SleepAsked tab={pane.active} asked={app.host?.tabs[pane.active]?.sleepAsked} />
        <SwitchAsked tab={pane.active} to={app.host?.tabs[pane.active]?.switchAsked} />
      </div>
    </section>
  );
}

/** Says that another agent asks to close this one, with the others it asked for at the same time, and lets the user decide for all. */
function CloseAsked({ tab, asked, with: others }: { tab: string; asked?: number | null; with: string[] }) {
  if (!asked) return null;
  const all = others.length > 0;
  return (
    <div data-close-asked role="alertdialog" aria-label={all ? "Close these agents?" : "Close this agent?"} className="absolute top-2 left-3 layer-raised flex max-w-[calc(100%-1.5rem)] items-center gap-3 rounded-sm border border-line-strong bg-chrome py-1.5 pr-1.5 pl-3 text-sm shadow-lg motion-safe:animate-cover-in">
      <span className="min-w-0 truncate">{all ? `Another agent asks to close this one and ${others.join(", ")}` : "Another agent asks to close this one"}</span>
      <Button size="sm" onClick={() => request("term.closeask", { tab, close: true, all })}>
        {all ? `Close ${others.length + 1}` : "Close"}
      </Button>
      <Button size="sm" variant="quiet" onClick={() => request("term.closeask", { tab, all })}>
        Keep
      </Button>
    </div>
  );
}

/** Says that another agent asks to put this one to sleep, and lets the user decide. */
function SleepAsked({ tab, asked }: { tab: string; asked?: number | null }) {
  if (!asked) return null;
  return (
    <div data-sleep-asked role="alertdialog" aria-label="Put this agent to sleep?" className="absolute top-2 left-3 layer-raised flex items-center gap-3 rounded-sm border border-line-strong bg-chrome py-1.5 pr-1.5 pl-3 text-sm shadow-lg motion-safe:animate-cover-in">
      <span>Another agent asks to put this one to sleep</span>
      <Button size="sm" onClick={() => request("term.sleepask", { tab, sleep: true })}>
        Sleep
      </Button>
      <Button size="sm" variant="quiet" onClick={() => request("term.sleepask", { tab })}>
        Keep awake
      </Button>
    </div>
  );
}

/** Says that another agent asks to move this one to another account, and lets the user decide. */
function SwitchAsked({ tab, to }: { tab: string; to?: string | null }) {
  if (!to) return null;
  return (
    <div data-switch-asked role="alertdialog" aria-label="Move this agent to another account?" className="absolute top-2 left-3 layer-raised flex max-w-[calc(100%-1.5rem)] items-center gap-3 rounded-sm border border-line-strong bg-chrome py-1.5 pr-1.5 pl-3 text-sm shadow-lg motion-safe:animate-cover-in">
      <span className="min-w-0 truncate">Another agent asks to move this one to {to}</span>
      <Button size="sm" onClick={() => request("term.switchask", { tab, switch: true })}>
        Move
      </Button>
      <Button size="sm" variant="quiet" onClick={() => request("term.switchask", { tab })}>
        Stay
      </Button>
    </div>
  );
}

/** Covers a terminal while shellrunner moves its session to another account. */
function Switching({ to }: { to?: string | null }) {
  if (!to) return null;
  return (
    <div data-switching role="status" className="absolute inset-0 layer-raised flex cursor-wait flex-col items-center justify-center gap-4 bg-canvas/90 px-6 text-center motion-safe:animate-cover-in">
      <BrandMark size={48} className="motion-safe:[&>rect]:animate-cursor" />
      <p className="m-0 text-lg font-semibold">Switching to {to}</p>
      <div className="h-0.5 w-40 overflow-hidden rounded-full bg-line-strong">
        <div className="h-full w-1/3 rounded-full bg-accent motion-safe:animate-run" />
      </div>
    </div>
  );
}

function PaneTab({ ws, pane, id, unfocused }: { ws: Workspace; pane: Pane; id: string; unfocused: boolean }) {
  const { host, renaming } = useApp();
  const t = host!.tabs[id];
  if (!t) return null;
  const active = id === pane.active;
  const editing = renaming?.kind === "tab" && renaming.id === id;
  return (
    <div
      role="tab"
      aria-selected={active}
      data-tab-id={id}
      className={cn(
        "group flex h-full min-w-14 flex-[0_1_200px] items-center gap-2 border-r border-line pr-1.5 pl-3 text-sm",
        active ? cn("bg-canvas shadow-[inset_0_2px_0_var(--accent)]", unfocused ? "text-ink-muted shadow-[inset_0_2px_0_var(--line-strong)]" : "text-ink") : "text-ink-muted hover:bg-hover hover:text-ink",
      )}
      onClick={() => selectTab(ws, pane, id)}
      onDoubleClick={() => startRename("tab", id)}
      onAuxClick={(e) => e.button === 1 && closeTab(id)}
    >
      {t.kind === "browser" ? (
        <Icon node={Globe} size={14} />
      ) : t.agent ? (
        <ProviderIcon provider={t.agent} size={13} className={t.busy ? "animate-pulse" : undefined} />
      ) : (
        <Icon node={SquareTerminal} size={14} />
      )}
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
        <Tip label={t.label}>
          <span className="min-w-0 flex-1 truncate">{t.label}</span>
        </Tip>
      )}
      {t.waiting && <StatusDot tone="unread" />}
      <IconButton
        label={`Close ${t.label}`}
        icon={X}
        size="xs"
        tip={false}
        className={cn(!active && "invisible group-hover:visible")}
        onClick={(e) => {
          e.stopPropagation();
          closeTab(id);
        }}
      />
    </div>
  );
}
