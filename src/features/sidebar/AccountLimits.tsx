import { ChevronDown, Gauge, RefreshCw } from "lucide";
import { useEffect, useState } from "react";
import { openDialog, useApp } from "../../app/store";
import { hitAt, level, limitPercent, resetIn, since } from "../../domain/limits";
import type { Account, Cli, CliKind, Usage, UsageWindow } from "../../domain/types";
import { Button } from "../../ui/Button";
import { NAMES, ProviderIcon } from "../../ui/brand/ProviderIcon";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { Runway } from "../../ui/Parts";
import { Tip } from "../../ui/Tooltip";

const TEXT = { ok: "text-ink-secondary", warn: "text-warn", danger: "font-bold text-danger" };
const SHUT = "invisible grid-rows-[0fr] group-hover:visible group-hover:grid-rows-[1fr] group-has-[:focus-visible]:visible group-has-[:focus-visible]:grid-rows-[1fr]";
const OPEN_ONLY = "hidden group-hover:inline group-has-[:focus-visible]:inline";
const CLOSED_ONLY = "group-hover:hidden group-has-[:focus-visible]:hidden";
/** One limit of the closed line, wide enough for "100%". */
const COLUMN = "w-[4ch] shrink-0 text-right";
const COLORED: CliKind[] = ["codex", "antigravity"];
// Heights of the closed limits, which the list below keeps free.
const [HEADER, ROW, PAD] = [24, 19, 5];

const expired = (usage?: Usage) => !!usage?.error?.startsWith("Token expired");

const percent = (window?: UsageWindow | null) => limitPercent(window?.utilization, window?.resetsAt);

/** The limits an account has, by name. */
function limitsOf(usage?: Usage): [string, UsageWindow | null | undefined][] {
  const monthly: [string, UsageWindow][] = usage?.monthly ? [["30d", usage.monthly]] : [];
  if (monthly.length && !usage!.fiveHour && !usage!.sevenDay) return monthly;
  return [["5h", usage?.fiveHour], ["7d", usage?.sevenDay], ...monthly];
}

/** What stands in for the time to reset while there is none. */
function idle(usage: Usage | undefined, pct: number | null): string {
  if (expired(usage)) return "expired";
  if (pct !== null) return "unused";
  return usage?.loading ? "loading" : "no data";
}

function Limit({ label, window, usage }: { label: string; window: UsageWindow | null | undefined; usage?: Usage }) {
  const pct = percent(window);
  const state = level(pct ?? 0);
  const reset = pct === null ? "" : resetIn(window?.resetsAt ?? null);
  return (
    <div className="flex items-center gap-2 font-mono text-micro whitespace-nowrap">
      <span className="w-[3ch] shrink-0 text-ink-muted">{label}</span>
      <div className="min-w-0 flex-1">
        <Runway label={`${label} limit`} value={pct ?? 0} level={state} />
      </div>
      <span className={cn(COLUMN, pct === null ? "text-ink-faint" : TEXT[state])}>{pct ?? 0}%</span>
      <span data-reset className="w-[7ch] shrink-0 text-right text-ink-muted @min-[240px]:w-[10ch]">
        {reset && reset !== "soon" && <span className="hidden @min-[240px]:inline">in </span>}
        {reset || idle(usage, pct)}
      </span>
    </div>
  );
}

function Columns({ usage }: { usage?: Usage }) {
  const limits = limitsOf(usage);
  return limits.slice(0, 2).map(([label, window]) => {
    const pct = percent(window);
    return (
      <span key={label} data-closed-limit={label} className={cn("flex items-baseline justify-end gap-1", limits.length > 1 && COLUMN, CLOSED_ONLY)}>
        <span className={limits.length > 1 ? "sr-only" : "text-ink-muted"}>{label}</span>
        <span title={pct === null ? "No reading yet" : undefined} className={pct === null || !!usage?.error ? "text-ink-faint" : TEXT[level(pct)]}>{pct ?? 0}%</span>
      </span>
    );
  });
}

/** When the 7-day limit will be used up; a narrow sidebar has room for the day only. */
function Hit({ at }: { at: number }) {
  const { day, time } = hitAt(at);
  return (
    <span data-hit className="text-danger">
      {day}
      <span className={cn(day && `@min-[220px]:inline ${OPEN_ONLY}`)}>{day && " "}{time}</span>
    </span>
  );
}

/** How old the values are; only in the open limits. */
function Age({ at }: { at: number }) {
  return (
    <span data-age className={cn("text-ink-muted", OPEN_ONLY)}>
      <span className="flex items-center gap-1">
        <span role="img" aria-label="Last update" className="flex">
          <Icon node={RefreshCw} size={10} />
        </span>
        {since(at) || "now"}
      </span>
    </span>
  );
}

function AccountRow({ account, usage }: { account: Account; usage?: Usage }) {
  const plan = usage?.plan ?? account.subscription;
  const hit = !expired(usage) && account.forecast?.at;
  return (
    <div data-account={account.id} className={cn("@container w-full px-3", usage?.loading && "opacity-70")}>
      <div className="flex h-[19px] items-center gap-1.5 text-xs">
        <ProviderIcon provider={account.kind} size={11} plain className="shrink-0 text-ink-faint" />
        <span className="flex min-w-0 flex-1 items-baseline gap-1.5">
          <span className="truncate">{account.name}</span>
          {plan && (
            <span data-plan className="hidden shrink-0 text-xs text-ink-faint capitalize @min-[240px]:group-hover:inline @min-[240px]:group-has-[:focus-visible]:inline">
              {plan}
            </span>
          )}
        </span>
        <span className="flex shrink-0 gap-3 font-mono text-micro whitespace-nowrap">
          {hit && <Hit at={hit} />}
          <Columns usage={usage} />
          {usage?.fetchedAt && <Age at={usage.fetchedAt} />}
        </span>
      </div>
      <div className={cn("grid transition-[grid-template-rows,visibility] duration-200 motion-reduce:transition-none", SHUT)}>
        <div className="min-h-0 overflow-hidden">
          <div data-detail className="flex flex-col gap-1 pb-2">
            {limitsOf(usage).map(([label, window]) => (
              <Limit key={label} label={label} window={window} usage={usage} />
            ))}
            {usage?.error && (
              <div data-problem className={cn("text-xs [overflow-wrap:anywhere]", expired(usage) ? "text-warn" : "text-ink-faint")}>
                {usage.error}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

/** The agent CLIs installed on this computer; only in the open limits. */
function Installed({ clis }: { clis: Cli[] }) {
  return (
    <div className={cn("grid transition-[grid-template-rows,visibility] duration-200 motion-reduce:transition-none", SHUT)}>
      <div className="min-h-0 overflow-hidden">
        <div data-clis className="flex items-center gap-2 border-t border-line px-3 py-2">
          <span className="flex-1 shrink-0 text-xs text-ink-muted">Installed</span>
          <div className="flex min-w-0 flex-wrap justify-end gap-2">
            {clis.map(({ kind, version }) => {
              const name = [kind === "claude" ? "Claude Code" : NAMES[kind], version].filter(Boolean).join(" ");
              return (
                <Tip key={kind} label={name}>
                  <span tabIndex={0} role="img" aria-label={name} data-cli={kind} className="inline-flex rounded-xs focus-ring">
                    <ProviderIcon provider={kind} size={12} className={cn("opacity-50", !COLORED.includes(kind) && "brightness-0 invert")} />
                  </span>
                </Tip>
              );
            })}
          </div>
        </div>
      </div>
    </div>
  );
}

/** The limits of all accounts that are shown, closed until the pointer or the keyboard is on them. */
export function AccountLimits() {
  const { host } = useApp();
  const [, setMinute] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => setMinute((m) => m + 1), 60_000);
    return () => clearInterval(timer);
  }, []);
  if (!host) return null;
  const shown = host.accounts.filter((a) => !a.hidden);
  if (!shown.length)
    return (
      <section className="flex flex-col items-start gap-1.5 border-t border-line bg-chrome px-3 py-3">
        <div className="font-semibold">No account yet</div>
        <div className="mb-1 text-sm text-ink-muted">Add one and log in to see its limits here.</div>
        <Button variant="primary" size="sm" onClick={() => openDialog({ kind: "account" })}>
          Add account
        </Button>
      </section>
    );
  return (
    <div className="relative shrink-0" style={{ height: HEADER + shown.length * ROW + PAD }}>
      <section data-limits className="group absolute inset-x-0 bottom-0 layer-notice max-h-[min(70vh,540px)] overflow-y-auto scroll-thin border-t border-line bg-chrome pb-1">
        <div tabIndex={0} className="flex h-[24px] items-center gap-1.5 px-3 focus-ring">
          <Icon node={Gauge} size={12} className="shrink-0 text-ink-muted" />
          <span className="label-mono">Limits</span>
          <Icon node={ChevronDown} size={12} className="shrink-0 text-ink-muted rotate-180 group-hover:rotate-0 group-has-[:focus-visible]:rotate-0" />
          <span aria-hidden className={cn("ml-auto flex gap-3 font-mono text-micro text-ink-muted", CLOSED_ONLY)}>
            {["5h", "7d"].map((label) => (
              <span key={label} className={cn("text-right", COLUMN)}>
                {label}
              </span>
            ))}
          </span>
        </div>
        <div>
          {shown.map((a) => (
            <AccountRow key={a.id} account={a} usage={host.usage[a.id]} />
          ))}
        </div>
        {!!host.clis?.length && <Installed clis={host.clis} />}
      </section>
    </div>
  );
}
