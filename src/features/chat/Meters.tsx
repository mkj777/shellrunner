import { X } from "lucide";
import { useEffect, useState, type ReactNode } from "react";
import { openDialog, useApp } from "../../app/store";
import { ago, level, resetIn, type Level } from "../../domain/limits";
import { hungriest, memoryPercent, size, usedOf } from "../../domain/load";
import type { Account, Usage } from "../../domain/types";
import { ProviderIcon } from "../../ui/brand/ProviderIcon";
import { SystemMark } from "../../ui/brand/SystemMark";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { limitsOf, percent } from "../sidebar/AccountLimits";
import { percent as share, useLoad } from "../sidebar/ComputerLoad";

const COLOR: Record<Level, string> = { ok: "var(--ok)", warn: "var(--warn)", danger: "var(--danger)" };
const TONE: Record<Level, string> = { ok: "tone-calm", warn: "tone-warn", danger: "tone-danger" };

const Bar = ({ value, tone, className, faint }: { value: number; tone: Level; className: string; faint?: boolean }) => (
  <span className={className}>
    <i style={{ width: `${Math.min(100, value)}%`, background: COLOR[tone], opacity: faint ? 0.5 : undefined }} />
  </span>
);

/** What a pointer or the keyboard opens beside the column, and a click holds open. */
function Flyout({ kind, label, title, sub, note, trigger, children, onOpen }: { kind: "limits" | "load"; label: string; title: string; sub: ReactNode; note: string; trigger: ReactNode; children: ReactNode; onOpen?: (open: boolean) => void }) {
  const [pinned, setPinned] = useState(false);
  const pin = (on: boolean) => {
    setPinned(on);
    onOpen?.(on);
  };
  return (
    <div
      className={cn(`${kind}-wrap`, pinned && "pinned")}
      onPointerEnter={() => onOpen?.(true)}
      onPointerLeave={() => !pinned && onOpen?.(false)}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || !pinned) return;
        e.stopPropagation();
        pin(false);
      }}
    >
      <div className={`${kind}-flyout`} role="dialog" aria-label={title}>
        <div className="lf-head">
          <div>
            <div className="lf-title">{title}</div>
            <div className="lf-sub">{sub}</div>
          </div>
          {pinned && (
            <button type="button" className="icon-btn" aria-label={`Close ${title}`} onClick={() => pin(false)}>
              <Icon node={X} size={13} />
            </button>
          )}
        </div>
        {children}
        <div className="lf-foot">
          <span>{note}</span>
          <span>{pinned ? "Pinned" : "Click to pin"}</span>
        </div>
      </div>
      <button type="button" className={`${kind}-trigger`} aria-label={label} aria-expanded={pinned} onClick={() => pin(!pinned)}>
        {trigger}
      </button>
    </div>
  );
}

function AccountDetails({ account, usage }: { account: Account; usage?: Usage }) {
  return (
    <div className="lf-acc">
      <div className="lf-acc-head">
        <ProviderIcon provider={account.kind} size={13} />
        <span className="lf-acc-name">{account.name}</span>
        <span className="lf-acc-role capitalize">{usage?.plan ?? account.subscription ?? ""}</span>
      </div>
      {limitsOf(usage).map(([label, window]) => {
        const pct = percent(window);
        const tone = level(pct ?? 0);
        return (
          <div key={label} className="lf-win-row">
            <span className="lf-win-lbl">{label}</span>
            <Bar className="lf-bar" value={pct ?? 0} tone={tone} faint={label !== "5h"} />
            <span className={cn("lf-pct", pct === null ? "muted" : TONE[tone])}>{pct === null ? "–" : `${pct}%`}</span>
            <span className="lf-reset">{pct === null ? "no data" : resetIn(window?.resetsAt ?? null) || "unused"}</span>
          </div>
        );
      })}
    </div>
  );
}

export function LimitsBand() {
  const { host } = useApp();
  const [, setMinute] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => setMinute((m) => m + 1), 60_000);
    return () => clearInterval(timer);
  }, []);
  const shown = host!.accounts.filter((a) => !a.hidden);
  if (!shown.length)
    return (
      <div className="limits-wrap">
        <p className="muted limits-none">No account yet</p>
        <button type="button" className="btn-sm btn-secondary" onClick={() => openDialog({ kind: "account" })}>
          Add account
        </button>
      </div>
    );
  const latest = Math.max(...shown.map((a) => host!.usage[a.id]?.fetchedAt ?? 0));
  const bars = (
    <span className="lim-bars-list">
      {shown.map((a) => {
        const [first, second] = limitsOf(host!.usage[a.id]).map(([, w]) => percent(w));
        return (
          <span key={a.id} className="lim-bar-row">
            <ProviderIcon provider={a.kind} size={12} />
            <span className="lim-bar-name">{a.name}</span>
            <span className="lim-dual-track">
              <Bar className="lim-track" value={first ?? 0} tone={level(first ?? 0)} />
              {second !== undefined && <Bar className="lim-track sub" value={second ?? 0} tone={level(second ?? 0)} faint />}
            </span>
            <span className={cn("lim-bar-pct", first == null ? "muted" : TONE[level(first)])}>{first == null ? "–" : `${first}%`}</span>
          </span>
        );
      })}
    </span>
  );
  return (
    <Flyout kind="limits" label="Account limits" title="Account limits" sub="5h session and 7d weekly usage" note={latest ? `Updated ${ago(latest)}` : "No reading yet"} trigger={bars}>
      <div className="lf-list">
        {shown.map((a) => (
          <AccountDetails key={a.id} account={a} usage={host!.usage[a.id]} />
        ))}
      </div>
    </Flyout>
  );
}

export function LoadStrip() {
  const { host } = useApp();
  const [open, setOpen] = useState(false);
  const { load, levels } = useLoad(open);
  if (!load) return null;
  const { memory, disk, terminals } = load;
  const mem = memoryPercent(load);
  const rows = [
    { key: "cpu", short: "CPU", name: "CPU", pct: load.cpu, tone: levels.cpu, text: share(load.cpu), long: share(load.cpu) },
    load.gpu != null && { key: "gpu", short: "GPU", name: "GPU", pct: load.gpu, tone: levels.gpu, text: share(load.gpu), long: share(load.gpu) },
    memory && { key: "mem", short: "MEM", name: "Memory", pct: mem, tone: levels.memory, text: share(mem), long: usedOf(memory.used, memory.total) },
    disk && { key: "disk", short: "DISK", name: disk.name ? `Drive ${disk.name}` : "Disk", pct: (1 - disk.free / disk.total) * 100, tone: levels.disk, text: size(disk.free).replace(" ", ""), long: `${size(disk.free)} free` },
  ].filter((r) => !!r);
  const named = (terminals?.workspaces ?? []).flatMap((w) => {
    const name = host?.workspaces.find((o) => o.id === w.id)?.name;
    return name ? [{ ...w, name }] : [];
  });
  const cells = rows.map((r) => (
    <span key={r.key} className="load-cell">
      <span className="load-lbl">{r.short}</span>
      <span className={cn("load-val", r.tone !== "ok" && r.tone)}>{r.text}</span>
      <span className={cn("load-bar", r.tone !== "ok" && r.tone)}>
        <i style={{ width: `${r.pct ?? 0}%` }} />
      </span>
    </span>
  ));
  const computer = (
    <span className="row">
      {host?.system && <SystemMark system={host.system} size={10} />}
      {host?.computer ? `${host.computer} (this device)` : "This device"}
    </span>
  );
  return (
    <Flyout kind="load" label={`Computer load: ${rows.map((r) => `${r.name} ${r.long}`).join(", ")}`} title="Computer load" sub={computer} note="Updated every 2s" trigger={cells} onOpen={setOpen}>
      <div className="ld-rows">
        {rows.map((r) => (
          <div key={r.key} className="ld-row">
            <span className="ld-name">{r.name}</span>
            <Bar className="lf-bar" value={r.pct ?? 0} tone={r.tone} />
            <span className={cn("ld-num", r.tone !== "ok" && r.tone)}>{r.long}</span>
          </div>
        ))}
      </div>
      {terminals && (
        <div className="ld-procs">
          <div className="ld-proc-row head">
            <span>Workspaces</span>
            <span className="r">CPU</span>
            <span className="r">Mem</span>
          </div>
          {[{ id: "", name: "All terminals", ...terminals }, ...hungriest(named, memory?.total)].map((w) => (
            <div key={w.id} className={cn("ld-proc-row", !w.id && "total")}>
              <span className="truncate">{w.name}</span>
              <span className="r">{share(w.cpu)}</span>
              <span className="r">{w.memory === null ? "–" : size(w.memory)}</span>
            </div>
          ))}
        </div>
      )}
    </Flyout>
  );
}
