export type Level = "ok" | "warn" | "danger";

export function level(pct: number): Level {
  if (pct >= 85) return "danger";
  if (pct >= 50) return "warn";
  return "ok";
}

/** How many of the ten boxes of a bar are filled: one for every 10 %, and one as soon as anything is used. */
export const boxes = (pct: number) => (pct > 0 ? Math.min(10, Math.max(1, Math.round(pct / 10))) : 0);

/** How much time has passed since a moment given in milliseconds, such as "25 min"; empty in the first minute. */
export function since(ts: number): string {
  const m = Math.floor((Date.now() - ts) / 60_000);
  if (m < 1) return "";
  if (m < 60) return `${m} min`;
  return m < 2880 ? `${Math.floor(m / 60)} h` : `${Math.floor(m / 1440)} d`;
}

export function ago(ts?: number | null): string {
  if (!ts) return "";
  const passed = since(ts);
  return passed ? `${passed} ago` : "just now";
}

/** How long until a window resets, as short as it gets. */
export function resetIn(iso: string | null): string {
  if (!iso) return "";
  const ms = new Date(iso).getTime() - Date.now();
  if (!(ms > 0)) return "soon";
  const min = Math.round(ms / 60_000);
  const d = Math.floor(min / 1440);
  const h = Math.floor((min % 1440) / 60);
  const m = min % 60;
  if (d > 0) return `${d}d ${h}h`;
  return h > 0 ? `${h}h ${m}m` : `${m}m`;
}

/** A moment given in seconds, as day and time. */
export const clock = (at: number) => new Date(at * 1000).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });

export const when = (at: number) => new Date(at * 1000).toLocaleString("en-GB", { day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit" });

/** When the 7-day limit will be used up, short enough to stand beside a name; `day` alone where even that is too long. */
export function hitAt(at: number): { day: string; time: string } {
  const d = new Date(at * 1000);
  const sameDay = d.toDateString() === new Date().toDateString();
  return {
    day: sameDay ? "" : d.toLocaleString("en-GB", { weekday: "short" }),
    time: d.toLocaleString("en-GB", { hour: "2-digit", minute: "2-digit" }),
  };
}

export function limitPercent(utilization?: number | null, resetsAt?: string | null, now = Date.now()): number | null {
  if (utilization == null || !Number.isFinite(utilization)) return null;
  if (resetsAt && Date.parse(resetsAt) <= now) return 0;
  return Math.round(Math.min(100, Math.max(0, utilization)));
}
