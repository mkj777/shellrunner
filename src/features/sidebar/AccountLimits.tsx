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

function Limit({ label, window }: { label: string; window: UsageWindow | null | undefined }) {
  const pct = window?.utilization == null ? null : Math.round(window.utilization);
  const state = level(pct ?? 0);
  return (
    <div className="mt-1.5">
      <div className="mb-1 flex items-baseline gap-2 font-mono text-micro">
        <span className="w-5 text-ink-muted">{label}</span>
        <span className={cn("font-bold", pct === null ? "text-ink-muted" : TEXT[state])}>{pct === null ? "–" : `${pct}%`}</span>
        <span className="ml-auto text-ink-muted">{pct === null ? "" : resetIn(window!.resetsAt)}</span>
      </div>
      <Runway label={`${label} limit`} value={pct ?? 0} level={state} />
    </div>
  );
}

function AccountRow({ account, usage }: { account: Account; usage?: Usage }) {
  const meta = usage?.loading && !usage.fetchedAt ? "loading…" : ago(usage?.fetchedAt);
  const plan = usage?.plan ?? account.subscription;
  const monthlyOnly = !!usage?.monthly && !usage.fiveHour && !usage.sevenDay;
  return (
    <Tip label={usage?.error ? `${usage.error} · Click to refresh` : "Click to refresh"} side="right">
      <button
        type="button"
        data-account={account.id}
        className={cn("block w-full border-t border-line px-3 pt-2.5 pb-3 text-left first:border-t-0 hover:bg-hover focus-ring", usage?.loading && "opacity-70")}
        onClick={() => request("usage.refresh", { account: account.id })}
      >
        <div className="flex items-center gap-2">
          <ProviderIcon provider={account.kind} />
          <span className="flex min-w-0 flex-1 items-baseline gap-1.5">
            <span className="truncate text-lg font-semibold">{account.name}</span>
            {plan && <span data-plan className="shrink-0 text-xs text-ink-muted capitalize">{plan}</span>}
          </span>
          <span className="font-mono text-micro text-ink-faint">{meta}</span>
        </div>
        {!monthlyOnly && <Limit label="5h" window={usage?.fiveHour} />}
        {!monthlyOnly && <Limit label="7d" window={usage?.sevenDay} />}
        {usage?.monthly && <Limit label="30d" window={usage.monthly} />}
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

function AccountLine({ account, children }: { account: Account; children: ReactNode }) {
  return (
    <div className="flex items-center gap-1.5 text-sm">
      <ProviderIcon provider={account.kind} />
      <span className="min-w-0 flex-1 truncate">{account.name}</span>
      <span className="flex shrink-0 gap-2 font-mono text-micro">{children}</span>
    </div>
  );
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
  const forecasts = shown.flatMap((a) => (a.forecast ? [{ account: a, forecast: a.forecast }] : []));
  const fine = forecasts.filter((f) => f.forecast.level === "green");
  const closed = shown.flatMap((a) => {
    const near = nearLimit(host.usage[a.id]);
    const tight = a.forecast && a.forecast.level !== "green" ? a.forecast : null;
    return near.length || tight ? [{ account: a, near, tight }] : [];
  });
  return (
    <section data-limits className="group relative shrink-0 border-b border-line-strong bg-canvas">
      <div tabIndex={0} className="flex min-h-titlebar flex-col justify-center px-3 py-2 focus-ring">
        <div className="flex items-center gap-2">
          <Icon node={Gauge} size={13} className="shrink-0 text-ink-muted" />
          <span className="flex-1 label-mono">Limits</span>
          <Icon node={ChevronDown} size={12} className="shrink-0 text-ink-muted group-hover:rotate-180" />
        </div>
        {closed.length > 0 && (
          <div className="mt-1.5 flex flex-col gap-1">
            {closed.map(({ account, near, tight }) => (
              <AccountLine key={account.id} account={account}>
                {near.length > 0 && (
                  <span data-near className="font-bold text-danger">
                    {near.join(" · ")}
                  </span>
                )}
                {tight && (
                  <span data-tight className={COLOR[tight.level]}>
                    {forecastText(tight)}
                  </span>
                )}
              </AccountLine>
            ))}
          </div>
        )}
      </div>
      <div className="absolute inset-x-0 top-full layer-popup hidden max-h-[70vh] overflow-y-auto scroll-thin border-y border-line-strong bg-canvas group-hover:block group-has-[:focus-visible]:block">
        {fine.length > 0 && (
          <Tip label="At this week's pace" side="right">
            <div className="flex flex-col gap-1 border-b border-line px-3 py-2">
              {fine.map(({ account, forecast }) => (
                <div key={account.id} data-forecast>
                  <AccountLine account={account}>
                    <span className="text-ink-muted">{forecastText(forecast)}</span>
                  </AccountLine>
                </div>
              ))}
            </div>
          </Tip>
        )}
        {shown.map((a) => (
          <AccountRow key={a.id} account={a} usage={host.usage[a.id]} />
        ))}
      </div>
    </section>
  );
}
