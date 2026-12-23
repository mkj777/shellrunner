export type ModelProvider = "claude" | "codex" | "antigravity";

export interface ModelSource {
  name: string;
  url: string | null;
  date: string;
  kind: "independent" | "vendor" | "experience";
}

/** A model for a task, resolved for the accounts here. */
export interface ModelPick {
  model: string;
  name: string;
  provider: ModelProvider;
  effort: string;
  accounts: string[];
  free: string[];
  blocked: string | null;
  own: boolean;
}

export interface OwnModel {
  name: string | null;
  model: string;
  effort: string;
  note: string;
}

export interface ModelTask {
  id: string;
  name: string;
  why: string;
  sources: ModelSource[];
  picks: ModelPick[];
  own: OwnModel | null;
  /** A task the user added. */
  added: boolean;
  /** Why the user's own choice does not count any more. */
  lost: string | null;
}

export interface ModelInfo {
  id: string;
  provider: ModelProvider;
  name: string;
  cli: string | null;
  good: string;
  bad: string;
  efforts: string[];
  effort: string;
  usage: string;
  sources: ModelSource[];
  blocked: string | null;
}

export interface ModelGuide {
  updated: string;
  old: boolean;
  checked: number | null;
  error: string | null;
  loading: boolean;
  tasks: ModelTask[];
  models: ModelInfo[];
  providers: { id: ModelProvider; name: string; best: string; plans: { name: string; has: string }[]; sources: ModelSource[] }[];
}

/** The pick an agent is told: the first with room, else the first that runs here, else the first. */
export const bestPick = (picks: ModelPick[]): ModelPick | undefined => picks.find((p) => p.free.length) ?? picks.find((p) => p.accounts.length) ?? picks[0];

export function pickPlace({ accounts, free, blocked }: ModelPick): string {
  if (blocked) return blocked;
  return free.length ? free.join(", ") : `${accounts.join(", ")} – no room now`;
}

/** The effort that stays when another model is chosen. */
export function effortFor(efforts: string[], wanted: string): string {
  if (!efforts.length) return "";
  return efforts.includes(wanted) ? wanted : efforts.includes("medium") ? "medium" : efforts[0];
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** "2026-12-23" as "23 Dec 2026". */
export function shortDate(date: string): string {
  const [year, month, day] = date.split("-");
  return `${Number(day)} ${MONTHS[Number(month) - 1]} ${year}`;
}
