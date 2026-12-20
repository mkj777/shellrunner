import type { TaskRow } from "./types";

export const MOST_ROWS = 8;
export const NARROW = 230;

export type TaskTone = "unread" | "busy" | "off" | "ok";

const TONES: Record<string, TaskTone> = { "needs you": "unread", working: "busy", checking: "off", done: "ok", stopped: "off" };
const ORDER = ["needs you", "working", "checking"];

export const toneOf = (task: TaskRow): TaskTone => TONES[task.state] ?? "off";

export const isOpen = (task: TaskRow) => ORDER.includes(task.state);

/** The open tasks in the order the sidebar shows them, and the finished ones apart. */
export function groups(tasks: TaskRow[]): { open: TaskRow[]; done: TaskRow[] } {
  const rank = (t: TaskRow) => ORDER.indexOf(t.state);
  const open = tasks.filter(isOpen).sort((a, b) => rank(a) - rank(b) || b.changed - a.changed);
  const done = tasks.filter((t) => !isOpen(t)).sort((a, b) => b.changed - a.changed);
  return { open, done };
}

/** At most eight rows; the rest is one line, "+ N more", until it is unfolded. */
export function cut<T>(rows: T[], unfolded: boolean): { shown: T[]; more: number } {
  if (unfolded || rows.length <= MOST_ROWS) return { shown: rows, more: 0 };
  return { shown: rows.slice(0, MOST_ROWS), more: rows.length - MOST_ROWS };
}

export const titleCase = (word: string) => word.charAt(0).toUpperCase() + word.slice(1);

/** The model and effort a task runs with, as the user reads them. */
export const runsOn = (task: TaskRow) => `${titleCase(task.model)}, ${task.effort ? `${task.effort} effort` : "default effort"}`;
