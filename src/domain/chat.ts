import type { Need, State, Tab, Workspace } from "./types";

export type Shape = "dome" | "cuboid" | "clover" | "capsule" | "droplet" | "ears";

/** The name and figure of one of the user's own chats. */
export interface Companion {
  id: string;
  name: string;
  role: string;
  scope: string;
  shape: Shape;
  color: string;
  /** The folder of its project; none for a chat without one. */
  project: string | null;
  main: boolean;
  tab: string | null;
  used: number;
}

export interface ChatDiff {
  file: string;
  added: number;
  removed: number;
  lines: string[];
}

export interface ChatItem {
  role: "user" | "agent" | "tool" | "output";
  text: string;
  detail: string | null;
  at?: string;
  does?: "read" | "edit" | "run" | "search" | "web" | "other";
  target?: string;
  diff?: ChatDiff;
}

export interface ChatQuestion {
  text: string;
  choices: { key: string; label: string; selected: boolean; detail?: string }[];
}

export interface Chat {
  tab: string;
  items: ChatItem[];
  question: ChatQuestion | null;
  busy: boolean;
  asleep?: boolean;
  /** Messages that wait until the agent can take them. */
  sending?: string[];
}

export type Part = { kind: "text"; text: string } | { kind: "trace"; steps: ChatItem[] } | { kind: "diff"; diff: ChatDiff };

export type Turn =
  | { kind: "day"; key: string; at: number }
  | { kind: "user"; key: string; text: string; at: number | null }
  | { kind: "agent"; key: string; parts: Part[]; at: number | null }
  | { kind: "output"; key: string; text: string };

const time = (at?: string): number | null => {
  const ms = at ? Date.parse(at) : NaN;
  return Number.isNaN(ms) ? null : ms;
};

const dayOf = (ms: number) => new Date(ms).toDateString();

/** The conversation as it is shown: days, messages, and tool calls folded between the texts of an agent. */
export function turnsOf(items: ChatItem[]): Turn[] {
  const turns: Turn[] = [];
  let day = "";
  items.forEach((item, i) => {
    const at = time(item.at);
    if (at !== null && dayOf(at) !== day) {
      day = dayOf(at);
      turns.push({ kind: "day", key: `day-${i}`, at });
    }
    if (item.role === "user") {
      turns.push({ kind: "user", key: `${i}`, text: item.text, at });
      return;
    }
    if (item.role === "output") {
      turns.push({ kind: "output", key: `${i}`, text: item.text });
      return;
    }
    let turn = turns.at(-1);
    if (turn?.kind !== "agent") {
      turn = { kind: "agent", key: `${i}`, parts: [], at };
      turns.push(turn);
    }
    const last = turn.parts.at(-1);
    if (item.role === "agent") turn.parts.push({ kind: "text", text: item.text });
    else if (last?.kind === "trace") last.steps.push(item);
    else if (last?.kind === "diff" && turn.parts.at(-2)?.kind === "trace") (turn.parts.at(-2) as { steps: ChatItem[] }).steps.push(item);
    else turn.parts.push({ kind: "trace", steps: [item] });
    if (item.diff) turn.parts.push({ kind: "diff", diff: item.diff });
  });
  return turns;
}

const SAID: Record<NonNullable<ChatItem["does"]>, (n: number) => string> = {
  read: (n) => `read ${n} ${n === 1 ? "file" : "files"}`,
  edit: (n) => `changed ${n} ${n === 1 ? "file" : "files"}`,
  run: (n) => `ran ${n} ${n === 1 ? "command" : "commands"}`,
  search: (n) => `searched ${n} ${n === 1 ? "time" : "times"}`,
  web: (n) => `looked at ${n} web ${n === 1 ? "page" : "pages"}`,
  other: (n) => `used ${n} ${n === 1 ? "tool" : "tools"}`,
};

/** One line for the folded tool calls, like "Read 2 files, ran 1 command". */
export function traceLine(steps: ChatItem[]): string {
  const seen = new Map<NonNullable<ChatItem["does"]>, Set<string>>();
  steps.forEach((step, i) => {
    const does = step.does ?? "other";
    const counted = does === "read" || does === "edit" ? (step.target ?? `${i}`) : `${i}`;
    seen.set(does, (seen.get(does) ?? new Set()).add(counted));
  });
  const line = [...seen].map(([does, of]) => SAID[does](of.size)).join(", ");
  return line.charAt(0).toUpperCase() + line.slice(1);
}

/** What one step did, like "read src/app.ts"; paths inside the project are shortened. */
export function stepLine(step: ChatItem, folder: string): string {
  const verb = { read: "read", edit: "edit", run: "run", search: "search", web: "open", other: "" }[step.does ?? "other"];
  if (!step.target || !verb) return step.text;
  const plain = (path: string) => path.replaceAll("\\", "/");
  const inside = folder && plain(step.target).toLowerCase().startsWith(`${plain(folder).toLowerCase().replace(/\/$/, "")}/`);
  return `${verb} ${inside ? plain(step.target).slice(plain(folder).replace(/\/$/, "").length + 1) : step.target}`;
}

const sameFolder = (a: string, b: string) => a.replaceAll("\\", "/").toLowerCase() === b.replaceAll("\\", "/").toLowerCase();

export const folderName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;

export interface Project {
  path: string;
  name: string;
  chats: Companion[];
  /** Workspaces of tasks and agents in this project, not of its chats. */
  tasks: Workspace[];
  /** Whether something in it waits for the user. */
  waits: boolean;
  asks: boolean;
  used: number;
}

const needsUser = (need?: Need | null) => !!need;

function tabsIn(ws: Workspace, tabs: Record<string, Tab>): [string, Tab][] {
  const ids: string[] = [];
  const walk = (node: Workspace["root"]): unknown => (node.type === "pane" ? ids.push(...node.tabs) : (walk(node.a), walk(node.b)));
  walk(ws.root);
  return ids.flatMap((id) => (tabs[id] ? [[id, tabs[id]] as [string, Tab]] : []));
}

/** The projects with a chat, each with its chats (latest first) and the tasks that run in it. */
export function projectsOf(state: Pick<State, "workspaces" | "tabs">, companions: Companion[]): Project[] {
  const projects: Project[] = [];
  for (const c of companions) {
    if (!c.project || c.main) continue;
    let project = projects.find((p) => sameFolder(p.path, c.project!));
    if (!project) projects.push((project = { path: c.project, name: folderName(c.project), chats: [], tasks: [], waits: false, asks: false, used: 0 }));
    project.chats.push(c);
    project.used = Math.max(project.used, c.used);
  }
  for (const project of projects) {
    project.chats.sort((a, b) => Number(!!b.tab) - Number(!!a.tab) || b.used - a.used);
    const repos = new Set(project.chats.flatMap((c) => (c.tab && state.tabs[c.tab]?.repo) || []));
    project.tasks = state.workspaces.filter((ws) => ws.task && !!ws.taskRepo && repos.has(ws.taskRepo));
    const waiting = project.chats.some((c) => c.tab && state.tabs[c.tab]?.waiting);
    project.asks = waiting || project.tasks.some((ws) => ws.needs?.kind === "question" || ws.needs?.kind === "call");
    project.waits = project.asks || project.tasks.some((ws) => needsUser(ws.needs));
  }
  return projects;
}

/** The workspace a chat's terminal stands in. */
export const workspaceOf = (state: Pick<State, "workspaces" | "tabs">, tab: string) => state.workspaces.find((ws) => tabsIn(ws, state.tabs).some(([id]) => id === tab));

export const DOCK_MOST = 3;

/** The projects in the dock once `path` was opened: it stays where it is, else it comes last and the one opened longest ago leaves. */
export function docked(open: string[], path: string): string[] {
  if (open.some((p) => sameFolder(p, path))) return open;
  return [...open, path].slice(-DOCK_MOST);
}

/** How many tokens of a session are worth a hint that the chat got long. */
export const LONG_CHAT = 120_000;
