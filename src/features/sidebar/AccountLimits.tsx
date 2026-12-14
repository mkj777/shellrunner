import { ChevronDown, Gauge } from "lucide";
import { request } from "../../app/commands";
import { openDialog, useApp } from "../../app/store";
import { ago, forecastText, level, resetIn } from "../../domain/limits";
import type { Account, Usage, UsageWindow } from "../../domain/types";
import { Button } from "../../ui/Button";
import { ProviderIcon } from "../../ui/brand/ProviderIcon";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { Runway } from "../../ui/Parts";
import { Tip } from "../../ui/Tooltip";
import type { ReactNode } from "react";

const TEXT = { ok: "text-ink", warn: "text-warn", danger: "text-danger" };
const COLOR = { green: "text-ink", amber: "text-warn", red: "text-danger" };
const SHUT = "invisible grid-rows-[0fr] group-hover:visible group-hover:grid-rows-[1fr] group-has-[:focus-visible]:visible group-has-[:focus-visible]:grid-rows-[1fr]";
const OPEN_ONLY = "hidden group-hover:inline group-has-[:focus-visible]:inline";
const CLOSED_ONLY = "group-hover:hidden group-has-[:focus-visible]:hidden";
const STALE = 10 * 60_000;
// Heights of the closed limits, which the list below keeps free.
const [HEADER, ROW, FOOT] = [36, 28, -6];

function Limit({ label, window }: { label: string; window: UsageWindow | null | undefined }) {
  const pct = window?.utilization == null ? null : Math.round(window.utilization);
  const state = level(pct ?? 0);
  return (
    <div className="flex items-center gap-2 font-mono text-micro">
      <span className="w-6 shrink-0 text-ink-muted">{label}</span>
      <div className="min-w-0 flex-1">
        <Runway label={`${label} limit`} value={pct ?? 0} level={state} />
      </div>
      <span className={cn("w-8 shrink-0 text-right font-bold", pct === null ? "text-ink-muted" : TEXT[state])}>{pct === null ? "–" : `${pct}%`}</span>
      <span className="min-w-12 shrink-0 text-right whitespace-nowrap text-ink-faint">{pct === null ? "" : resetIn(window!.resetsAt)}</span>
    </div>
  );
}

/** Takes no room until the limits are open, unless it is `shown` while they are closed. */
function Grow({ shown, children }: { shown?: boolean; children: ReactNode }) {
  return (
    <div className={cn("grid transition-[grid-template-rows,visibility] duration-200 motion-reduce:transition-none", shown ? "grid-rows-[1fr]" : SHUT)}>
      <div className="min-h-0 overflow-hidden">{children}</div>
    </div>
  );
}

function AccountRow({ account, usage }: { account: Account; usage?: Usage }) {
  const plan = usage?.plan ?? account.subscription;
  const monthlyOnly = !!usage?.monthly && !usage.fiveHour && !usage.sevenDay;
  const near = nearLimit(usage);
  const tight = account.forecast && account.forecast.level !== "green" ? account.forecast : null;
  const old = !!usage?.fetchedAt && Date.now() - usage.fetchedAt > STALE;
  const meta = usage?.loading && !usage.fetchedAt ? "loading…" : old ? ago(usage!.fetchedAt) : "";
  return (
    <Tip label={usage?.error ? `${usage.error} · Click to refresh` : "Click to refresh"} side="right">
      <button type="button" data-account={account.id} className={cn("block w-full px-3 text-left hover:bg-hover focus-ring", usage?.loading && "opacity-70")} onClick={() => request("usage.refresh", { account: account.id })}>
        <Grow shown={!!near.length || !!tight}>
          <div className="flex h-[28px] items-center gap-1.5 text-sm">
            <ProviderIcon provider={account.kind} />
            <span className="flex min-w-0 flex-1 items-baseline gap-1.5">
              <span className="truncate">{account.name}</span>
              {plan && (
                <span data-plan className={cn("shrink-0 text-xs text-ink-faint capitalize", OPEN_ONLY)}>
                  {plan}
                </span>
              )}
            </span>
            <span className="flex shrink-0 gap-2 font-mono text-micro">
              {meta && <span className={cn("text-ink-faint", OPEN_ONLY)}>{meta}</span>}
              {near.length > 0 && (
                <span data-near className={cn("font-bold text-danger", CLOSED_ONLY)}>
                  {near.join(" · ")}
                </span>
              )}
              {tight && (
                <span data-tight className={COLOR[tight.level]}>
                  {forecastText(tight)}
                </span>
              )}
            </span>
          </div>
        </Grow>
        <Grow>
          <div data-detail className="flex flex-col gap-1 pb-2">
            {!monthlyOnly && <Limit label="5h" window={usage?.fiveHour} />}
            {!monthlyOnly && <Limit label="7d" window={usage?.sevenDay} />}
            {usage?.monthly && <Limit label="30d" window={usage.monthly} />}
          </div>
        </Grow>
      </button>
    </Tip>
  );
}

/** The limits of an account that are nearly used up. */
function nearLimit(usage?: Usage) {
  const windows = [["5h", usage?.fiveHour], ["7d", usage?.sevenDay], ["30d", usage?.monthly]] as const;
  return windows.flatMap(([label, w]) => {
    const pct = Math.round(w?.utilization ?? 0);
    return level(pct) === "danger" ? [`${label} ${pct}%`] : [];
  });
}

/** The limits of all accounts that are shown, closed until the pointer or the keyboard is on them. */
export function AccountLimits() {
  const { host } = useApp();
  if (!host) return null;
  const shown = host.accounts.filter((a) => !a.hidden);
  if (!shown.length)
    return (
      <section className="flex flex-col items-start gap-1.5 border-b border-line-strong bg-canvas px-3 py-3">
        <div className="font-semibold">No account yet</div>
        <div className="mb-1 text-sm text-ink-muted">Add one and log in to see its limits here.</div>
        <Button variant="primary" size="sm" onClick={() => openDialog({ kind: "account" })}>
          Add account
        </Button>
      </section>
    );
  const closed = shown.filter((a) => nearLimit(host.usage[a.id]).length > 0 || (a.forecast && a.forecast.level !== "green")).length;
  return (
    <div className="relative shrink-0" style={{ height: HEADER + (closed ? closed * ROW + FOOT : 0) + 1 }}>
      <section data-limits className="group absolute inset-x-0 top-0 layer-popup max-h-[80vh] overflow-y-auto scroll-thin border-b border-line-strong bg-canvas">
        <div tabIndex={0} className="flex h-titlebar items-center gap-2 px-3 focus-ring">
          <Icon node={Gauge} size={13} className="shrink-0 text-ink-muted" />
          <span className="flex-1 label-mono">Limits</span>
          <Icon node={ChevronDown} size={12} className="shrink-0 text-ink-muted group-hover:rotate-180" />
        </div>
        <div className={cn(closed > 0 ? "-mt-[10px] pb-[4px]" : "group-hover:-mt-[10px] group-hover:pb-[4px] group-has-[:focus-visible]:-mt-[10px]")}>
          {shown.map((a) => (
            <AccountRow key={a.id} account={a} usage={host.usage[a.id]} />
          ))}
        </div>
      </section>
    </div>
  );
}
