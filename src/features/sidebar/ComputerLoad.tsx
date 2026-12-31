import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState } from "react";
import { useApp } from "../../app/store";
import type { Level } from "../../domain/limits";
import { hungriest, levelsOf, memoryPercent, recent, settle, size, usedOf, type Levels, type Load, type Need } from "../../domain/load";
import { call } from "../../infra/host";
import { cn } from "../../ui/cn";
import { Tip } from "../../ui/Tooltip";
import { setOccluder } from "../browser/BrowserView";

const EVERY = 2000;
/** The first share of the CPU needs a second look. */
const SOON = 1000;
const COLOR: Record<Level, string> = { ok: "", warn: "text-warn", danger: "font-bold text-danger" };
const CALM: Levels = { cpu: "ok", gpu: "ok", memory: "ok", disk: "ok" };

const percent = (value: number | null) => (value === null ? "–" : `${Math.round(value)}%`);

/** Whether anybody can see the window. The page itself does not learn on Windows that its window was hidden. */
async function visible() {
  if (document.hidden) return false;
  const win = getCurrentWindow();
  const [shown, minimized] = await Promise.all([win.isVisible(), win.isMinimized()]);
  return shown && !minimized;
}

/** Asks the host again and again while the window can be seen; for the terminals only with `details`. */
function useLoad(details: boolean) {
  const [state, setState] = useState<{ load: Load | null; levels: Levels }>({ load: null, levels: CALM });
  const looks = useRef<{ at: number; levels: Levels }[]>([]);
  useEffect(() => {
    let over = false;
    let timer = 0;
    let hurried = false;
    const look = async () => {
      let next = EVERY;
      try {
        if (await visible()) {
          const load = await call<Load | null>("load.get", { details });
          if (over) return;
          if (load) {
            looks.current = recent([...looks.current, { at: performance.now(), levels: levelsOf(load) }]);
            const of = (key: keyof Levels) => looks.current.map((l) => ({ at: l.at, level: l.levels[key] }));
            setState(({ levels }) => ({ load, levels: { cpu: settle(levels.cpu, of("cpu")), gpu: settle(levels.gpu, of("gpu")), memory: settle(levels.memory, of("memory")), disk: of("disk").at(-1)!.level } }));
            if (!hurried && (load.cpu === null || (load.terminals && load.terminals.cpu === null))) {
              next = SOON;
              hurried = true;
            }
          }
        } else looks.current = [];
      } catch {
        if (!over) setState({ load: null, levels: CALM });
        looks.current = [];
      }
      if (!over) timer = window.setTimeout(look, next);
    };
    look();
    return () => {
      over = true;
      clearTimeout(timer);
    };
  }, [details]);
  return state;
}

function Row({ name, need, memory, className, levels = CALM }: { name: string; need: Need; memory?: string; className?: string; levels?: Levels }) {
  return (
    <>
      <span className={cn("truncate", className)}>{name}</span>
      <span className={cn("text-right font-mono text-xs", className, COLOR[levels.cpu])}>{percent(need.cpu)}</span>
      <span className={cn("text-right font-mono text-xs", className, COLOR[levels.memory])}>{memory ?? (need.memory === null ? "–" : size(need.memory))}</span>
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
    <div data-load-details className="grid w-66 grid-cols-[minmax(0,1fr)_auto_auto] items-baseline gap-x-3 gap-y-1 py-1">
      <span />
      <span className="text-right label-mono">CPU</span>
      <span className="text-right label-mono">Memory</span>
      <Row name="Computer" need={{ cpu: load.cpu, memory: memory?.used ?? null }} memory={memory ? usedOf(memory.used, memory.total) : undefined} levels={levels} />
      {load.gpu != null && <div className="col-span-3 flex justify-between"><span>GPU</span><span className={cn("font-mono text-xs", COLOR[levels.gpu])}>{percent(load.gpu)}</span></div>}
      {terminals && <Row name="Terminals" need={terminals} />}
      {hungriest(named, memory?.total).map((w) => (
        <Row key={w.id} name={w.name} need={w} className="text-ink-muted" />
      ))}
      {disk && (
        <div className="col-span-3 mt-1 flex justify-between gap-3 border-t border-line pt-1.5">
          <span>{disk.name ? `Drive ${disk.name}` : "Disk"}</span>
          <span className={cn("font-mono text-xs", COLOR[levels.disk])}>
            {size(disk.free)} free of {size(disk.total)}
          </span>
        </div>
      )}
    </div>
  );
}

function Value({ label, value, level }: { label: string; value: string; level: Level }) {
  return (
    <span data-level={level} className={cn("flex justify-between gap-1", COLOR[level])}>
      <span>{label}</span>
      <span className="min-w-[3ch] text-right">{value}</span>
    </span>
  );
}

/** How busy this computer is: CPU and memory; pointing at it explains more. */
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
      <div data-load tabIndex={0} role="group" aria-label="Load of this computer" className="flex w-full flex-wrap items-center justify-end gap-x-3 gap-y-0 rounded-sm font-mono text-micro leading-[13px] whitespace-nowrap text-ink-muted hover:text-ink-secondary focus-ring">
        <Value label="CPU" value={percent(load.cpu)} level={levels.cpu} />
        {memory !== null && <Value label="MEM" value={percent(memory)} level={levels.memory} />}
        {load.gpu != null && <Value label="GPU" value={percent(load.gpu)} level={levels.gpu} />}
      </div>
    </Tip>
  );
}
