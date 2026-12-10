import { request } from "../../app/commands";
import { openDialog, useApp } from "../../app/store";
import { ago, forecastText, level, resetIn } from "../../domain/limits";
import type { Account, Usage, UsageWindow } from "../../domain/types";
import { Button } from "../../ui/Button";
import { ProviderIcon } from "../../ui/brand/ProviderIcon";
import { cn } from "../../ui/cn";
import { Runway } from "../../ui/Parts";
import { Tip } from "../../ui/Tooltip";

const TEXT = { ok: "text-ink", warn: "text-warn", danger: "text-danger" };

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

/** The limits of all accounts that are shown, with the weekly forecast. */
export function AccountLimits() {
  const { host } = useApp();
  if (!host) return null;
  const shown = host.accounts.filter((a) => !a.hidden);
  const f = host.forecast;
  if (!shown.length)
    return (
      <section className="flex flex-col items-start gap-1.5 border-b border-line px-3 py-3">
        <div className="font-semibold">No account yet</div>
        <div className="mb-1 text-sm text-ink-muted">Add one and log in to see its limits here.</div>
        <Button variant="primary" size="sm" onClick={() => openDialog({ kind: "account" })}>
          Add account
        </Button>
      </section>
    );
  return (
    <section className="shrink-0 border-b border-line">
      {f && (
        <Tip label="Estimate for all accounts together, at this week's pace" side="right">
          <div data-forecast className={cn("border-b border-line px-3 py-2 text-sm font-semibold", f.level === "amber" && "text-warn", f.level === "red" && "text-danger")}>
            {forecastText(f.text, f.at)}
          </div>
        </Tip>
      )}
      {shown.map((a) => (
        <AccountRow key={a.id} account={a} usage={host.usage[a.id]} />
      ))}
    </section>
  );
}
