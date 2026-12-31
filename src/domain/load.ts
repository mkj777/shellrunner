import type { Level } from "./limits.ts";

/** Percent of the whole CPU and bytes of memory; what could not be read is null. */
export interface Need {
  cpu: number | null;
  memory: number | null;
}

/** How busy this computer is, as the host measures it. */
export interface Load {
  cpu: number | null;
  gpu?: number | null;
  memory: { used: number; total: number } | null;
  /** The drive of the projects with the least space left. */
  disk: { name: string | null; free: number; total: number } | null;
  /** Only when asked for. */
  terminals?: Need & { workspaces: (Need & { id: string })[] };
}

export interface Levels {
  cpu: Level;
  gpu: Level;
  memory: Level;
  disk: Level;
}

const GB = 1024 ** 3;
const ORDER: Level[] = ["ok", "warn", "danger"];

const above = (value: number, warn: number, danger: number): Level => (value >= danger ? "danger" : value >= warn ? "warn" : "ok");

/** How long the looks have to agree before the level of the CPU or the memory changes. */
export const STEADY = 10_000;

export const memoryPercent = (load: Load) => load.memory && (load.memory.used / load.memory.total) * 100;

/** The levels of one look. */
export function levelsOf(load: Load): Levels {
  return {
    cpu: above(load.cpu ?? 0, 85, 95),
    gpu: above(load.gpu ?? 0, 85, 95),
    memory: above(memoryPercent(load) ?? 0, 80, 90),
    disk: load.disk ? above(-load.disk.free / GB, -30, -10) : "ok",
  };
}

/** The looks that cover the last `STEADY` milliseconds: from the newest one that is that old on; none older. */
export function recent<T extends { at: number }>(looks: T[]): T[] {
  const now = looks.at(-1)?.at ?? 0;
  return looks.slice(Math.max(looks.filter((l) => now - l.at >= STEADY).length - 1, 0));
}

/** The level to show: it moves only as far as all looks of the last `STEADY` milliseconds agree, so a short peak changes nothing. */
export function settle(shown: Level, looks: { at: number; level: Level }[]): Level {
  const covered = recent(looks);
  if (!covered.length || covered.at(-1)!.at - covered[0].at < STEADY) return shown;
  const last = covered.map((l) => ORDER.indexOf(l.level));
  const now = ORDER.indexOf(shown);
  return ORDER[Math.min(Math.max(now, Math.min(...last)), Math.max(...last))];
}

/** The workspaces that need the most, by the larger of their shares of CPU and memory. */
export function hungriest<T extends Need>(workspaces: T[], total: number | undefined, count = 3): T[] {
  const share = (n: Need) => Math.max(n.cpu ?? 0, total ? ((n.memory ?? 0) / total) * 100 : 0);
  return workspaces
    .filter((w) => share(w) >= 0.5)
    .sort((a, b) => share(b) - share(a))
    .slice(0, count);
}

/** Bytes in the unit the systems use, short: `7.9 GB`, `64 GB`, `1.8 TB`. */
export function size(bytes: number): string {
  const gb = bytes / GB;
  const [value, unit] = gb >= 1000 ? [gb / 1024, "TB"] : [gb, "GB"];
  return `${value < 9.95 ? value.toFixed(1).replace(/\.0$/, "") : Math.round(value)} ${unit}`;
}

/** `19 of 32 GB`, with the unit twice only where it differs. */
export function usedOf(used: number, total: number): string {
  const [part, whole] = [size(used), size(total)];
  return `${part.slice(-2) === whole.slice(-2) ? part.slice(0, -3) : part} of ${whole}`;
}
