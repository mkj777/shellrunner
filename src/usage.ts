import type { Account, State, Usage, UsageWindow } from "./host";

const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

function level(pct: number): string {
  if (pct >= 85) return "red";
  if (pct >= 50) return "amber";
  return "green";
}

function ago(ts?: number | null): string {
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

function note(f: State["forecast"]): string {
  if (!f) return "";
  let text = f.text;
  if (f.at) {
    const d = new Date(f.at * 1000);
    const sameDay = d.toDateString() === new Date().toDateString();
    const at = d.toLocaleString("en-GB", sameDay ? { hour: "2-digit", minute: "2-digit" } : { weekday: "short", hour: "2-digit", minute: "2-digit" });
    text = `${text} ${at.replace(",", "")}`;
  }
  return `<div class="limits-note ${f.level}" title="Estimate for all accounts together, at this week's pace">${esc(text)}</div>`;
}

function card(acc: Account, u?: Usage): string {
  const five = u?.fiveHour?.utilization;
  const dot = five == null ? "grey" : level(five);
  const meta = u?.loading && !u.fetchedAt ? "loading…" : ago(u?.fetchedAt);
  const tip = u?.error ? `${u.error} · Click to refresh` : "Click to refresh";
  return `<div class="card${u?.loading ? " loading" : ""}" data-acc="${esc(acc.id)}" title="${esc(tip)}">
    <div class="card-head"><span class="dot ${dot}"></span><span class="card-name">${esc(acc.name)}</span><span class="card-meta">${meta}</span></div>
    ${row("5h", u?.fiveHour)}
    ${row("7d", u?.sevenDay)}
  </div>`;
}

/** The limits of all accounts that are shown, with the weekly forecast. */
export function renderLimits(state: State): string {
  const shown = state.accounts.filter((a) => !a.hidden);
  if (!shown.length)
    return `<div class="card empty">
    <div class="card-name">No account yet</div>
    <div class="card-hint">Add one and log in to see its limits here.</div>
    <button class="btn primary sm" data-add-account>Add account</button>
  </div>`;
  return `<div class="limits">${note(state.forecast)}${shown.map((a) => card(a, state.usage[a.id])).join("")}</div>`;
}
