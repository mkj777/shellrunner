import type { Forecast } from "./types";
export type Level = "ok" | "warn" | "danger";

export function level(pct: number): Level {
  if (pct >= 85) return "danger";
  if (pct >= 50) return "warn";
  return "ok";
}

export function ago(ts?: number | null): string {
  if (!ts) return "";
  const m = Math.floor((Date.now() - ts) / 60_000);
  if (m < 1) return "just now";
  if (m < 60) return `${m} min ago`;
  if (m < 2880) return `${Math.floor(m / 60)} h ago`;
  return `${Math.floor(m / 1440)} d ago`;
}

/** How long ago a moment given in seconds was, as short as it gets. */
export function age(at: number): string {
  const m = Math.floor((Date.now() / 1000 - at) / 60);
  if (m < 1) return "now";
  if (m < 60) return `${m}m`;
  return m < 1440 ? `${Math.floor(m / 60)}h` : `${Math.floor(m / 1440)}d`;
}

export function resetIn(iso: string | null): string {
  if (!iso) return "";
  const ms = new Date(iso).getTime() - Date.now();
  if (!(ms > 0)) return "Resets soon";
  const min = Math.round(ms / 60_000);
  const d = Math.floor(min / 1440);
  const h = Math.floor((min % 1440) / 60);
  const m = min % 60;
  if (d > 0) return `Resets in ${d} d ${h} h`;
  if (h > 0) return `Resets in ${h} h ${m} min`;
  return `Resets in ${m} min`;
}

/** A moment given in seconds, as day and time. */
export const when = (at: number) => new Date(at * 1000).toLocaleString("en-GB", { day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit" });

/** An account's weekly forecast as one sentence that names it. */
export function forecastText(name: string, { level, at }: Forecast): string {
  if (!at) return level === "green" ? `${name} has room to spare until its reset` : `You have hit your limit on ${name}`;
  const d = new Date(at * 1000);
  const sameDay = d.toDateString() === new Date().toDateString();
  const time = d.toLocaleString("en-GB", sameDay ? { hour: "2-digit", minute: "2-digit" } : { weekday: "short", hour: "2-digit", minute: "2-digit" });
  return `You will hit your limit on ${name} at\u00a0${time.replace(",", "").replaceAll(" ", "\u00a0")}`;
}
