import { ChevronsRight, Eye, GitPullRequestDraft, Hourglass, MessageCircleQuestionMark, ShieldQuestionMark, TriangleAlert, X } from "lucide";
import type { IconNode } from "lucide";
import { useRef } from "react";
import { activate } from "../../app/commands";
import { app, changed, useApp } from "../../app/store";
import type { Workspace } from "../../domain/types";
import { IconButton } from "../../ui/Button";
import { cn } from "../../ui/cn";
import { Dialog, DialogBody } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";

/* Prototype for the choice of a design, fed only by the sample data of `pnpm shots`. */

type Kind = "draft" | "question" | "call" | "finding" | "tries" | "limit" | "review" | "auto";
export interface Item {
  kind: Kind;
  title: string;
  at: string;
  number?: number;
  say: string;
  since: string;
  ws?: string;
  computer?: string;
}
export interface Proto {
  variant: "a" | "b" | "c";
  open?: boolean;
  wait: Item[];
  stuck: Item[];
  running: Item[];
}
export type Flow = "review" | "auto";

export const proto = (): Proto | undefined => (app.host as unknown as { proto?: Proto })?.proto;
export const flowOf = (ws: Workspace) => (ws as Workspace & { flow?: Flow }).flow;
export const needsUser = (ws: Workspace) => !!(ws as Workspace & { needs?: boolean }).needs;

const toggle = (open: boolean) => {
  const p = proto();
  if (p) p.open = open;
  changed();
};

const SIGN: Record<Kind, IconNode> = { draft: GitPullRequestDraft, question: MessageCircleQuestionMark, call: ShieldQuestionMark, finding: TriangleAlert, tries: TriangleAlert, limit: Hourglass, review: Eye, auto: ChevronsRight };

/** Whether a task will wait for the user or goes on to main by itself. */
export function FlowMark({ ws }: { ws: Workspace }) {
  const flow = flowOf(ws);
  if (proto()?.variant !== "b" || !flow) return null;
  const now = needsUser(ws);
  return (
    <span role="img" aria-label={flow === "auto" && !now ? "Goes to main by itself" : now ? "Waits for you" : "Will need your review"} className={cn("flex shrink-0", now ? "text-accent" : "text-ink-faint")}>
      <Icon node={flow === "auto" && !now ? ChevronsRight : Eye} size={12} />
    </span>
  );
}

/** The count, always there; quiet while nothing waits. */
export function WaitingBar({ at }: { at: "top" | "bottom" }) {
  useApp();
  const p = proto();
  if (!p || p.variant === "c" || (p.variant === "a") !== (at === "bottom")) return null;
  const n = p.wait.length;
  return (
    <button
      type="button"
      className={cn("flex h-8 shrink-0 items-center gap-2 border-line pr-2 pl-3 text-left hover:bg-hover focus-ring", at === "top" ? "border-b" : "border-t", p.variant === "b" && p.open && "cursor-bar bg-selected", !n && "text-ink-faint")}
      onClick={() => toggle(!p.open)}
    >
      <span className="min-w-0 flex-1 truncate">{n ? "Waiting for you" : "Nothing waits for you"}</span>
      {n > 0 && <Count n={n} />}
    </button>
  );
}

const Count = ({ n }: { n: number }) => <span className="min-w-5 rounded-xs bg-accent px-1 text-center font-mono text-xs leading-4.5 font-bold text-accent-ink">{n}</span>;

export function Switcher() {
  useApp();
  const p = proto();
  if (p?.variant !== "c") return null;
  const tab = "flex flex-1 items-center justify-center gap-2 focus-ring hover:bg-hover";
  const on = "bg-selected text-ink shadow-[inset_0_-2px_0_var(--accent)]";
  return (
    <div role="tablist" className="flex h-8 shrink-0 border-b border-line text-ink-muted">
      <button type="button" role="tab" aria-selected={!p.open} className={cn(tab, !p.open && on)} onClick={() => toggle(false)}>
        Sessions
      </button>
      <button type="button" role="tab" aria-selected={!!p.open} className={cn(tab, "border-l border-line", p.open && on)} onClick={() => toggle(true)}>
        For you {p.wait.length > 0 && <Count n={p.wait.length} />}
      </button>
    </div>
  );
}

const place = (i: Item) => [`${i.at.split("/")[1]}${i.number ? ` #${i.number}` : ""}`, i.computer].filter(Boolean).join(", ");
const go = (i: Item) => {
  if (i.ws) activate(i.ws);
};

function Wide({ item, calm }: { item: Item; calm?: boolean }) {
  return (
    <li>
      <button type="button" className="flex w-full items-center gap-3 px-3 py-1.5 text-left hover:bg-hover focus-ring" onClick={() => go(item)}>
        <span className={cn("flex shrink-0", calm ? "text-ink-muted" : item.kind === "limit" ? "text-warn" : "text-accent")}>
          <Icon node={SIGN[item.kind]} size={15} />
        </span>
        <span className="min-w-0 flex-1">
          <span className={cn("block truncate", calm ? "text-ink-secondary" : "text-lg font-medium")}>{item.title}</span>
          <span className="block truncate text-sm text-ink-muted">{item.say}</span>
        </span>
        <span className="shrink-0 text-right font-mono text-micro text-ink-muted">
          <span className="block">{place(item)}</span>
          <span className="block text-ink-faint">{item.since}</span>
        </span>
      </button>
    </li>
  );
}

function Tight({ item, calm }: { item: Item; calm?: boolean }) {
  return (
    <li>
      <button type="button" className={cn("flex w-full gap-2 py-1 pr-2 pl-3 text-left hover:bg-hover focus-ring", item.ws && item.ws === app.place.active && "cursor-bar bg-selected")} onClick={() => go(item)}>
        <span className={cn("mt-0.5 flex shrink-0", calm ? "text-ink-faint" : item.kind === "limit" ? "text-warn" : "text-accent")}>
          <Icon node={SIGN[item.kind]} size={13} />
        </span>
        <span className="min-w-0 flex-1">
          <span className="flex items-baseline gap-2">
            <span className={cn("min-w-0 flex-1 truncate", calm && "text-sm text-ink-secondary")}>{item.title}</span>
            <span className="shrink-0 font-mono text-micro text-ink-faint">{item.since}</span>
          </span>
          {!calm && <span className="block truncate text-xs text-ink-muted">{item.say}</span>}
          {!calm && <span className="block truncate font-mono text-micro text-ink-faint">{place(item)}</span>}
        </span>
      </button>
    </li>
  );
}

function Groups({ tight }: { tight?: boolean }) {
  const p = proto()!;
  const Entry = tight ? Tight : Wide;
  const groups = [
    { name: "Waiting for you", list: p.wait, calm: false },
    { name: "Stuck", list: p.stuck, calm: false },
    { name: "Running, will need you", list: p.running.filter((i) => i.kind === "review"), calm: true },
    { name: "Running, goes to main by itself", list: p.running.filter((i) => i.kind === "auto"), calm: true },
  ];
  return (
    <>
      {!p.wait.length && <p className={cn("m-0 px-3 text-ink-muted", tight ? "py-3" : "pb-4")}>Nothing waits for you.</p>}
      {groups
        .filter((g) => g.list.length)
        .map((g) => (
          <section key={g.name} className={tight ? "pb-2" : "pb-4"}>
            <h3 className="m-0 flex gap-2 px-3 pt-1.5 pb-1 label-mono font-normal text-ink-faint">
              <span className="flex-1">{g.name}</span>
              <span>{g.list.length}</span>
            </h3>
            <ul className={cn("m-0 list-none p-0", !tight && "divide-y divide-line border-y border-line")}>
              {g.list.map((i) => (
                <Entry key={i.title} item={i} calm={g.calm} />
              ))}
            </ul>
          </section>
        ))}
    </>
  );
}

/** Variant A: a dialog. */
export function WaitingDialog() {
  const body = useRef<HTMLDivElement>(null);
  useApp();
  const p = proto();
  if (p?.variant !== "a" || !p.open) return null;
  return (
    <Dialog title="Tasks" onClose={() => toggle(false)} initialFocus={body} className="w-170">
      <DialogBody>
        <div ref={body} tabIndex={-1} className="outline-none">
          <Groups />
        </div>
      </DialogBody>
    </Dialog>
  );
}

/** Variant B: a page over the terminals. */
export function WaitingPage() {
  useApp();
  const p = proto();
  if (p?.variant !== "b" || !p.open) return null;
  return (
    <div className="absolute inset-0 layer-notice overflow-y-auto bg-canvas scroll-thin">
      <div className="mx-auto w-full max-w-[820px] px-6 py-6">
        <header className="flex items-center pb-4 pl-3">
          <h2 className="m-0 flex-1 text-title font-semibold">Tasks</h2>
          <IconButton label="Close" icon={X} size="sm" tip={false} onClick={() => toggle(false)} />
        </header>
        <Groups />
      </div>
    </div>
  );
}

/** Variant C: the list in the sidebar, beside the terminal. */
export const WaitingList = () => (
  <div className="min-h-0 flex-1 overflow-y-auto scroll-thin">
    <Groups tight />
  </div>
);
