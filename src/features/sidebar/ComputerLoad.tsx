import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import { useApp } from "../../app/store";
import type { Level } from "../../domain/limits";
import { HOLD, hungriest, levelsOf, memoryPercent, raise, size, usedOf, type Levels, type Load, type Need } from "../../domain/load";
import { call } from "../../infra/host";
import { cn } from "../../ui/cn";
import { Runway } from "../../ui/Parts";
import { Tip } from "../../ui/Tooltip";
import { setOccluder } from "../browser/BrowserView";

const EVERY = 2000;
/** The first share of the CPU needs a second look. */
const SOON = 1000;
const COLOR: Record<Level, string> = { ok: "", warn: "text-warn", danger: "font-bold text-danger" };
const CALM: Levels = { cpu: "ok", gpu: "ok", memory: "ok", disk: "ok" };

export const percent = (value: number | null) => (value === null ? "–" : `${Math.round(value)}%`);

/** Whether anybody can see the window. The page itself does not learn on Windows that its window was hidden. */
async function visible() {
  if (document.hidden) return false;
  const win = getCurrentWindow();
  const [shown, minimized] = await Promise.all([win.isVisible(), win.isMinimized()]);
  return shown && !minimized;
}

/** Asks the host again and again while the window can be seen; for the terminals only with `details`. */
export function useLoad(details: boolean) {
  const [state, setState] = useState<{ load: Load | null; levels: Levels }>({ load: null, levels: CALM });
  useEffect(() => {
    let over = false;
    let timer = 0;
    let held = 0;
    let hurried = false;
    const look = async () => {
      let next = EVERY;
      try {
        if (await visible()) {
          const load = await call<Load | null>("load.get", { details });
          if (over) return;
          if (load) {
            const now = levelsOf(load);
            clearTimeout(held);
            setState(({ levels }) => ({ load, levels: raise(levels, now) }));
            held = window.setTimeout(() => setState({ load, levels: now }), HOLD);
            if (!hurried && (load.cpu === null || (load.terminals && load.terminals.cpu === null))) {
              next = SOON;
              hurried = true;
            }
          }
        }
      } catch {
        clearTimeout(held);
        if (!over) setState({ load: null, levels: CALM });
      }
      if (!over) timer = window.setTimeout(look, next);
    };
    look();
    return () => {
      over = true;
      clearTimeout(timer);
      clearTimeout(held);
    };
  }, [details]);
  return state;
}

/** One resource of the computer: its name, how much of it is in use and the figure. */
function Gauge({ name, used, level, value }: { name: string; used: number; level: Level; value: string }) {
  return (
    <>
      <span>{name}</span>
      <Runway label={`${name} used`} value={used} level={level} />
      <span className={cn("text-right font-mono text-xs", COLOR[level])}>{value}</span>
    </>
  );
}

function Row({ name, need, className }: { name: string; need: Need; className?: string }) {
  return (
    <>
      <span className={cn("truncate", className)}>{name}</span>
      <span className={cn("text-right font-mono text-xs", className)}>{percent(need.cpu)}</span>
      <span className={cn("text-right font-mono text-xs", className)}>{need.memory === null ? "–" : size(need.memory)}</span>
    </>
  );
}

function Details({ load, levels }: { load: Load; levels: Levels }) {
  const { host } = useApp();
  const { memory, disk, terminals } = load;
  const named = (terminals?.workspaces ?? []).flatMap((w) => {
    const name = host?.workspaces.find((o) => o.id === w.id)?.name;
    return name ? [{ ...w, name }] : [];
  });
  return (
    <div data-load-details className="flex w-66 flex-col gap-2 py-1">
      <div className="grid grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-3 gap-y-1.5">
        <Gauge name="CPU" used={load.cpu ?? 0} level={levels.cpu} value={percent(load.cpu)} />
        {memory && <Gauge name="Memory" used={memoryPercent(load)!} level={levels.memory} value={usedOf(memory.used, memory.total)} />}
        {load.gpu != null && <Gauge name="GPU" used={load.gpu} level={levels.gpu} value={percent(load.gpu)} />}
        {disk && <Gauge name={disk.name ? `Drive ${disk.name}` : "Disk"} used={(1 - disk.free / disk.total) * 100} level={levels.disk} value={`${size(disk.free)} free`} />}
      </div>
      {terminals && (
        <div className="grid grid-cols-[minmax(0,1fr)_3rem_4rem] items-baseline gap-x-3 gap-y-1.5 border-t border-line pt-2">
          <span />
          <span className="text-right label-mono">CPU</span>
          <span className="text-right label-mono">Memory</span>
          <Row name="All terminals" need={terminals} />
          {hungriest(named, memory?.total).map((w) => (
            <Row key={w.id} name={w.name} need={w} className="text-ink-muted" />
          ))}
        </div>
      )}
    </div>
  );
}

function Value({ label, value, level, width }: { label: string; value: string; level: Level; width: string }) {
  return (
    <span data-level={level} className={cn("flex justify-between gap-1.5", COLOR[level])}>
      <span>{label}</span>
      <span className={cn("text-right", width)}>{value}</span>
    </span>
  );
}

/** How busy this computer is and the free disk space; pointing at it explains more. */
export function ComputerLoad() {
  const [open, setOpen] = useState(false);
  const { load, levels } = useLoad(open);
  const shown = !!load && (load.cpu !== null || load.gpu != null || !!load.memory || !!load.disk);
  useEffect(() => {
    if (!shown) setOpen(false);
  }, [shown]);
  if (!load || !shown) return null;
  const memory = memoryPercent(load);
  return (
    <Tip side="top" label={<Details load={load} levels={levels} />} onOpenChange={setOpen} onPlace={setOccluder}>
      <div data-load tabIndex={0} role="group" aria-label="Load of this computer" className="grid grid-flow-col grid-rows-2 gap-x-3 rounded-sm font-mono text-micro leading-[13px] whitespace-nowrap text-ink-muted hover:text-ink-secondary focus-ring">
        <Value label="CPU" value={percent(load.cpu)} level={levels.cpu} width="min-w-[4ch]" />
        {load.gpu != null && <Value label="GPU" value={percent(load.gpu)} level={levels.gpu} width="min-w-[4ch]" />}
        {memory !== null && <Value label="MEM" value={percent(memory)} level={levels.memory} width="min-w-[5ch]" />}
        {load.disk && <Value label="DISK" value={size(load.disk.free).replace(" ", "")} level={levels.disk} width="min-w-[5ch]" />}
      </div>
    </Tip>
  );
}
