import { Meter } from "@base-ui/react/meter";
import type { ReactNode } from "react";
import { boxes, type Level } from "../domain/limits";
import { cn } from "./cn";
import { InfoMark } from "./Tooltip";

export const SectionLabel = ({ children, className }: { children: ReactNode; className?: string }) => <h3 className={cn("m-0 label-mono font-normal", className)}>{children}</h3>;

const DOTS = { ok: "bg-ok", off: "bg-ink-faint", unread: "bg-accent", busy: "bg-claude animate-pulse", warn: "bg-warn" };

export const StatusDot = ({ tone, className }: { tone: keyof typeof DOTS; className?: string }) => <i data-tone={tone} className={cn("inline-block size-1.5 shrink-0 rounded-full", DOTS[tone], className)} />;

export const Badge = ({ children }: { children: ReactNode }) => (
  <span data-badge className="inline-block h-4 min-w-4 rounded-xs bg-danger px-1 text-center font-mono text-micro leading-4 font-bold text-danger-ink">
    {children}
  </span>
);

export const Kbd = ({ children }: { children: ReactNode }) => <kbd className="rounded-xs border border-line-strong bg-field px-1.5 py-0.5 font-mono text-micro whitespace-nowrap select-text">{children}</kbd>;

const FILL: Record<Level, string> = { ok: "bg-ok", warn: "bg-warn", danger: "bg-danger" };

/** The runway: how much of a limit is used, in ten boxes of one size; a wider bar has wider ones. */
export function Runway({ label, value, level }: { label: string; value: number; level: Level }) {
  const used = Math.min(100, Math.max(0, value));
  return (
    <Meter.Root value={used} aria-label={label} className="runway">
      {Array.from({ length: 10 }, (_, i) => (
        <i key={i} data-filled={i < boxes(used) || undefined} className={i < boxes(used) ? FILL[level] : "bg-track"} />
      ))}
    </Meter.Root>
  );
}

/** Marks a closed part that holds a warning. */
export const WarningDot = () => (
  <span data-warns className="inline-flex items-center">
    <StatusDot tone="warn" />
    <span className="sr-only">needs attention</span>
  </span>
);

export const Warning = ({ children }: { children: ReactNode }) => <p className="m-0 text-sm text-warn [overflow-wrap:anywhere] select-text">{children}</p>;

interface SettingRowProps {
  title: ReactNode;
  /** What the info mark explains. */
  info?: string;
  /** Read off, so always visible. */
  value?: ReactNode;
  warning?: ReactNode;
  children?: ReactNode;
}

/** One setting: what it is, its value or warning, and its control; the explanation waits behind the info mark. */
export function SettingRow({ title, info, value, warning, children }: SettingRowProps) {
  return (
    <div className="flex min-h-10 items-center justify-between gap-4 py-1">
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-x-2">
          <span className="min-w-0">{title}</span>
          {info && <InfoMark about={typeof title === "string" ? title : "this"} text={info} />}
          {value && <span className="min-w-0 text-sm text-ink-muted [overflow-wrap:anywhere]">{value}</span>}
        </div>
        {warning && <Warning>{warning}</Warning>}
      </div>
      {children && <div className="flex shrink-0 items-center gap-2">{children}</div>}
    </div>
  );
}
