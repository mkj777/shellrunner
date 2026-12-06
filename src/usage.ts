import { invoke } from "@tauri-apps/api/core";

export interface Account {
  id: string;
  name: string;
  configDir: string;
  /** CLAUDE_CONFIG_DIR in WSL; null = Linux-Standard (~/.claude) */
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
  /** Zeitpunkt einer Abweisung wegen zu vieler Abfragen (429), für die Pause */
  limitedAt?: number;
  loading?: boolean;
}

export async function fetchUsage(acc: Account, prev?: UsageState): Promise<UsageState> {
  try {
    const data = await invoke<Usage>("fetch_usage", { configDir: acc.configDir });
    return { data, fetchedAt: Date.now() };
  } catch (e) {
    // alte Werte behalten, Fehler nur dazuschreiben
    const error = String(e);
    const limitedAt = error.includes("Zu viele") ? Date.now() : undefined;
    return { data: prev?.data, fetchedAt: prev?.fetchedAt, error, limitedAt };
  }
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
  if (m < 1) return "gerade eben";
  if (m < 60) return `vor ${m} min`;
  return `vor ${Math.floor(m / 60)} h`;
}

function resetIn(iso: string | null): string {
  if (!iso) return "";
  const ms = new Date(iso).getTime() - Date.now();
  if (!(ms > 0)) return "Reset gleich";
  const min = Math.round(ms / 60_000);
  const d = Math.floor(min / 1440);
  const h = Math.floor((min % 1440) / 60);
  const m = min % 60;
  if (d > 0) return `Reset in ${d} T ${h} h`;
  if (h > 0) return `Reset in ${h} h ${m} min`;
  return `Reset in ${m} min`;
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

export function renderUsageCard(acc: Account, st?: UsageState): string {
  const five = st?.data?.fiveHour?.utilization;
  const dot = five == null ? "grey" : level(five);
  const meta = st?.loading && !st.data ? "lädt…" : ago(st?.fetchedAt);
  return `<div class="card${st?.loading ? " loading" : ""}" data-acc="${esc(acc.id)}" title="Klicken zum Aktualisieren">
    <div class="card-head"><span class="dot ${dot}"></span><span class="card-name">${esc(acc.name)}</span><span class="card-meta">${meta}</span></div>
    ${row("5h", st?.data?.fiveHour)}
    ${row("7d", st?.data?.sevenDay)}
    ${st?.error ? `<div class="card-err">${esc(st.error)}</div>` : ""}
  </div>`;
}
