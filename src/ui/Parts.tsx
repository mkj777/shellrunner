import { Meter } from "@base-ui/react/meter";
import type { ReactNode } from "react";
import type { Level } from "../domain/limits";
import { cn } from "./cn";

export const SectionLabel = ({ children, className }: { children: ReactNode; className?: string }) => <h3 className={cn("m-0 label-mono font-normal", className)}>{children}</h3>;

const DOTS = { ok: "bg-ok", off: "bg-ink-faint", unread: "bg-accent", busy: "bg-claude animate-pulse" };

export const StatusDot = ({ tone, className }: { tone: keyof typeof DOTS; className?: string }) => <i data-tone={tone} className={cn("inline-block size-1.5 shrink-0 rounded-full", DOTS[tone], className)} />;

export const Badge = ({ children }: { children: ReactNode }) => (
  <span data-badge className="inline-block h-4 min-w-4 rounded-xs bg-danger px-1 text-center font-mono text-micro leading-4 font-bold text-danger-ink">
    {children}
  </span>
);

export const Kbd = ({ children }: { children: ReactNode }) => <kbd className="rounded-xs border border-line-strong bg-field px-1.5 py-0.5 font-mono text-micro whitespace-nowrap select-text">{children}</kbd>;

const FILL: Record<Level, string> = { ok: "bg-ok", warn: "bg-warn", danger: "bg-danger" };

/** The runway: how much of a limit is used, in segments of one size; a wider bar has more of them. */
export function Runway({ label, value, level }: { label: string; value: number; level: Level }) {
  const used = Math.min(100, Math.max(0, value));
  return (
    <Meter.Root value={used} aria-label={label} className="runway bg-track">
      <div className={cn("h-full", FILL[level])} style={{ width: `calc(round(nearest, ${used}%, var(--spacing-segment)) - var(--spacing-segment-gap) / 2)` }} />
    </Meter.Root>
  );
}

/** One setting: what it is, a short hint, and its control. */
export function SettingRow({ title, hint, children }: { title: ReactNode; hint?: ReactNode; children?: ReactNode }) {
  return (
    <div className="flex min-h-11 items-center justify-between gap-4 py-1.5">
      <div className="min-w-0">
        <div>{title}</div>
        {hint && <div className="text-sm text-ink-muted">{hint}</div>}
      </div>
      {children && <div className="flex shrink-0 items-center gap-2">{children}</div>}
    </div>
  );
}
