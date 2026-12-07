import { invoke } from "@tauri-apps/api/core";

export interface Account {
  id: string;
  name: string;
  configDir: string;
  /** CLAUDE_CONFIG_DIR in WSL; null = Linux default (~/.claude) */
  linuxConfigDir: string | null;
  isDefault: boolean;
  subscription: string | null;
}

interface UsageWindow {
  utilization: number | null;
  resetsAt: string | null;
}

interface Usage {
  fiveHour: UsageWindow | null;
  sevenDay: UsageWindow | null;
}

export interface UsageState {
  data?: Usage;
  error?: string;
  fetchedAt?: number;
  /** When a request was rejected as too many requests (429), for the pause */
  limitedAt?: number;
  loading?: boolean;
}

export async function fetchUsage(acc: Account, prev?: UsageState): Promise<UsageState> {
  try {
    const data = await invoke<Usage>("fetch_usage", { configDir: acc.configDir });
    return { data, fetchedAt: Date.now() };
  } catch (e) {
    // keep the old values, only add the error
    const error = String(e);
    const limitedAt = error.includes("Too many requests") ? Date.now() : undefined;
    return { data: prev?.data, fetchedAt: prev?.fetchedAt, error, limitedAt };
  }
}

interface StatuslineWindow {
  used_percentage?: number;
  /** Unix seconds */
  resets_at?: number;
}

/**
 * Limits from `wslmux-limits.json`, which the statusline writes from the JSON Claude Code
 * passes it: `{"at": <unix seconds>, "rate_limits": {"five_hour": …, "seven_day": …}}`.
 */
export function statuslineUsage(v: unknown): { data: Usage; fetchedAt: number } | null {
  const o = v as { at?: number; rate_limits?: { five_hour?: StatuslineWindow; seven_day?: StatuslineWindow } } | null;
  if (!o?.at || !o.rate_limits) return null;
  const win = (w?: StatuslineWindow): UsageWindow | null =>
    w && typeof w.used_percentage === "number"
      ? { utilization: w.used_percentage, resetsAt: w.resets_at ? new Date(w.resets_at * 1000).toISOString() : null }
      : null;
  return { data: { fiveHour: win(o.rate_limits.five_hour), sevenDay: win(o.rate_limits.seven_day) }, fetchedAt: o.at * 1000 };
}

/** Sidebar without any account: explain and offer to add one */
export function renderNoAccount(): string {
  return `<div class="card empty">
    <div class="card-name">No Claude account yet</div>
    <div class="card-hint">Add one and log in to see its limits here.</div>
    <button class="btn primary sm" data-add-account>Add account</button>
  </div>`;
}

const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

function level(pct: number): string {
  if (pct >= 85) return "red";
  if (pct >= 50) return "amber";
  return "green";
}

function ago(ts?: number): string {
  if (!ts) return "";
  const m = Math.floor((Date.now() - ts) / 60_000);
  if (m < 1) return "just now";
  if (m < 60) return `${m} min ago`;
  return `${Math.floor(m / 60)} h ago`;
}

function resetIn(iso: string | null): string {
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

function bar(pct: number): string {
  const n = 20;
  const filled = Math.round((Math.min(100, Math.max(0, pct)) / 100) * n);
  const cls = level(pct);
  let out = "";
  for (let i = 0; i < n; i++) out += `<i class="${i < filled ? cls : ""}"></i>`;
  return `<div class="bar">${out}</div>`;
}

function row(label: string, w: UsageWindow | null | undefined): string {
  if (!w || w.utilization == null) {
    return `<div class="u-row"><span class="u-label">${label}</span><span class="u-pct muted">–</span><span class="u-reset"></span></div>${bar(0)}`;
  }
  const pct = Math.round(w.utilization);
  return `<div class="u-row"><span class="u-label">${label}</span><span class="u-pct">${pct}%</span><span class="u-reset">${resetIn(w.resetsAt)}</span></div>${bar(pct)}`;
}

const WEEK = 7 * 86_400_000;
/** Below this much of the week, usage so far says little about the pace */
const MIN_ELAPSED = 6 * 3_600_000;

export interface WeekForecast {
  /** Share of the pooled weekly limit used so far */
  pct: number;
  /** When it runs out, or that it lasts */
  text: string;
  /** green: lasts until a reset, amber: runs out before, red: within a day or used up */
  level: "green" | "amber" | "red";
  accounts: number;
}

/**
 * When the 7-day limit of all accounts together runs out at the current pace: each account
 * burns its weekly share at the rate it used so far in its window; the remaining shares are
 * pooled. It "lasts" when that is after the first account's reset. Null without data.
 */
export function weeklyForecast(states: (UsageState | undefined)[], now = Date.now()): WeekForecast | null {
  let remaining = 0;
  let used = 0;
  let rate = 0;
  let n = 0;
  let firstReset = Infinity;
  for (const st of states) {
    const w = st?.data?.sevenDay;
    if (!w || w.utilization == null || !w.resetsAt) continue;
    const reset = new Date(w.resetsAt).getTime();
    if (!(reset > now)) continue;
    const elapsed = Math.max(MIN_ELAPSED, now - (reset - WEEK));
    remaining += Math.max(0, 100 - w.utilization);
    used += Math.min(100, w.utilization);
    rate += w.utilization / elapsed;
    firstReset = Math.min(firstReset, reset);
    n++;
  }
  if (!n) return null;
  const pct = used / n;
  const base = { pct, accounts: n };
  if (remaining <= 0) return { ...base, text: "Used up", level: "red" };
  const empty = rate > 0 ? now + remaining / rate : Infinity;
  if (empty >= firstReset) return { ...base, text: "Lasts until reset", level: "green" };
  const h = (empty - now) / 3_600_000;
  if (h < 24) return { ...base, text: `Runs out in ~${Math.max(1, Math.round(h))} h`, level: "red" };
  const at = new Date(empty).toLocaleString("en-GB", { weekday: "short", hour: "2-digit", minute: "2-digit" });
  return { ...base, text: `Runs out ~${at.replace(",", "")}`, level: "amber" };
}

/** Card above the accounts: the weekly limit of all of them together and how long it lasts */
export function renderForecast(f: WeekForecast | null): string {
  if (!f) return "";
  const pct = Math.round(f.pct);
  return `<div class="card week" title="Estimate at the pace of this week so far">
    <div class="card-head"><span class="dot ${f.level}"></span><span class="card-name">This week</span><span class="card-meta">${f.accounts > 1 ? `${f.accounts} accounts` : ""}</span></div>
    <div class="week-text ${f.level}">${esc(f.text)}</div>
    <div class="u-row"><span class="u-label">7d</span><span class="u-pct">${pct}%</span><span class="u-reset">${f.accounts > 1 ? "of all accounts" : ""}</span></div>
    ${bar(pct)}
  </div>`;
}

export function renderUsageCard(acc: Account, st?: UsageState): string {
  const five = st?.data?.fiveHour?.utilization;
  const dot = five == null ? "grey" : level(five);
  const meta = st?.loading && !st.data ? "loading…" : ago(st?.fetchedAt);
  // No text below the limits: a failed refresh only shows in the tooltip, the last values stay
  const tip = st?.error ? `${st.error} · Click to refresh` : "Click to refresh";
  return `<div class="card${st?.loading ? " loading" : ""}" data-acc="${esc(acc.id)}" title="${esc(tip)}">
    <div class="card-head"><span class="dot ${dot}"></span><span class="card-name">${esc(acc.name)}</span><span class="card-meta">${meta}</span></div>
    ${row("5h", st?.data?.fiveHour)}
    ${row("7d", st?.data?.sevenDay)}
  </div>`;
}
