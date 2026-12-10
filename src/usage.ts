import { invoke } from "@tauri-apps/api/core";

export interface Account {
  id: string;
  name: string;
  /** Missing in accounts cached by older versions: Claude */
  kind?: "claude" | "codex";
  /** Where the folder lives; sessions are shared between the accounts of one home */
  home?: "windows" | "wsl";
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
    const data = await invoke<Usage>(acc.kind === "codex" ? "fetch_codex_usage" : "fetch_usage", { configDir: acc.configDir });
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
 * Limits from `shellrunner-limits.json`, which the statusline writes from the JSON Claude Code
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
    <div class="card-name">No account yet</div>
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
  text: string;
  /** green: lasts until a reset, amber: runs out before, red: within a day or used up */
  level: "green" | "amber" | "red";
}

/**
 * Whether the 7-day limit of all accounts together lasts at the current pace: each account
 * burns its weekly share at the rate it used so far in its window; the remaining shares are
 * pooled. It "lasts" when that is after the first account's reset. Null without data.
 */
export function weeklyForecast(states: (UsageState | undefined)[], now = Date.now()): WeekForecast | null {
  let remaining = 0;
  let rate = 0;
  let firstReset = Infinity;
  for (const st of states) {
    const w = st?.data?.sevenDay;
    if (!w || w.utilization == null || !w.resetsAt) continue;
    const reset = new Date(w.resetsAt).getTime();
    if (!(reset > now)) continue;
    const elapsed = Math.max(MIN_ELAPSED, now - (reset - WEEK));
    remaining += Math.max(0, 100 - w.utilization);
    rate += w.utilization / elapsed;
    firstReset = Math.min(firstReset, reset);
  }
  if (firstReset === Infinity) return null;
  if (remaining <= 0) return { text: "You have hit your limit", level: "red" };
  const empty = rate > 0 ? now + remaining / rate : Infinity;
  if (empty >= firstReset) return { text: "You will have room to spare until your reset", level: "green" };
  const d = new Date(empty);
  const sameDay = d.toDateString() === new Date(now).toDateString();
  const at = d.toLocaleString("en-GB", sameDay ? { hour: "2-digit", minute: "2-digit" } : { weekday: "short", hour: "2-digit", minute: "2-digit" });
  return { text: `You will hit your limit at ${at.replace(",", "")}`, level: empty - now < 86_400_000 ? "red" : "amber" };
}

/** Frame around the account cards, with one line on whether the weekly limit lasts */
export function renderLimits(f: WeekForecast | null, cards: string): string {
  const note = f ? `<div class="limits-note ${f.level}" title="Estimate for all accounts together, at this week's pace">${esc(f.text)}</div>` : "";
  return `<div class="limits">${note}${cards}</div>`;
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
