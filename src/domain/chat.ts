import type { ModelInfo } from "./models";
import type { AgentKind, Need, State, Tab, Workspace } from "./types";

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

export const SHAPES: { id: Shape; name: string }[] = [
  { id: "dome", name: "Beacon" },
  { id: "cuboid", name: "Cuboid" },
  { id: "clover", name: "Petal" },
  { id: "capsule", name: "Signal" },
  { id: "droplet", name: "Sprout" },
  { id: "ears", name: "Cushion" },
];

export const PALETTE = [
  { hex: "#e8c26a", name: "Gold" },
  { hex: "#7cb7ff", name: "Ice" },
  { hex: "#f29379", name: "Coral" },
  { hex: "#b89aff", name: "Violet" },
  { hex: "#66d9b3", name: "Mint" },
  { hex: "#e88db4", name: "Rose" },
];

/** What a program is told to shorten its own conversation. */
export const SUMMARIZE: Record<string, string> = { claude: "/compact", codex: "/compact", antigravity: "/compact" };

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
  runs?: Runs | null;
  /** The branch its project is on. */
  branch?: string | null;
  /** What keeps the agent from beginning. */
  hangs?: string | null;
}

/** What a chat runs with, as far as its program tells. */
export interface Runs {
  provider: AgentKind;
  model: string | null;
  effort: string | null;
  mode: string | null;
  modes: string[];
  /** Whether a change waits for the end of the turn. */
  waits: boolean;
}

export interface PermissionMode {
  label: string;
  says: string;
  warns?: boolean;
}

const FULL = { label: "Full access", warns: true };

export const PERMISSIONS: Record<string, Record<string, PermissionMode>> = {
  claude: {
    auto: { label: "Auto mode", says: "Runs safe actions automatically and checks risky steps" },
    edits: { label: "Accept edits", says: "Applies file edits directly and asks before shell commands" },
    plan: { label: "Plan mode", says: "Read-only exploration and planning before making changes" },
    manual: { label: "Manual mode", says: "Asks before edits and shell commands" },
    full: { ...FULL, says: "Skips all permission prompts (bypass permissions)" },
  },
  codex: {
    workspace: { label: "Workspace write", says: "Edits files in the workspace and asks before outside actions" },
    suggest: { label: "Suggest", says: "Asks before file writes and shell commands" },
    full: { ...FULL, says: "Unrestricted sandbox and approval bypass" },
  },
  antigravity: {
    auto: { label: "Auto", says: "Agent decides when to ask for confirmation" },
    ask: { label: "Ask before run", says: "Confirms terminal commands before execution" },
    full: { ...FULL, says: "Runs commands and edits without confirmation prompts" },
  },
};

/** The model of the guide that a session names, by its command name, its full id or its name. */
export function modelOf(models: ModelInfo[], provider: string, named: string | null | undefined): ModelInfo | undefined {
  if (!named) return undefined;
  const plain = (s: string) => s.toLowerCase().replace(/^claude-/, "").replace(/\[1m\]$/, "").replace(/[^a-z0-9]/g, "");
  const wanted = plain(named);
  const own = models.filter((m) => m.provider === provider);
  return own.find((m) => m.cli === named || plain(m.name) === wanted || (!!m.cli && plain(m.cli) === wanted)) ?? own.find((m) => wanted.startsWith(plain(m.name)));
}

export type Part = { kind: "text"; text: string } | { kind: "trace"; steps: ChatItem[] } | { kind: "diff"; diff: ChatDiff };

export type Turn =
  | { kind: "day"; key: string; at: number }
  | { kind: "user"; key: string; text: string; at: number | null }
  | { kind: "agent"; key: string; parts: Part[]; at: number | null };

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
    if (item.role === "output") return;
    const at = time(item.at);
    if (at !== null && dayOf(at) !== day) {
      day = dayOf(at);
      turns.push({ kind: "day", key: `day-${i}`, at });
    }
    if (item.role === "user") {
      turns.push({ kind: "user", key: `${i}`, text: item.text, at });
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

const bare = (text: string) => text.replace(/\s+/g, "");

export interface Sent {
  text: string;
  at: number;
}

/** Messages that are on their way: held by the host, or typed and not in the conversation yet. */
export function onTheirWay(items: ChatItem[], held: string[], sent: Sent[]): string[] {
  const said = items.filter((i) => i.role === "user").slice(-20);
  const there = (m: Sent) => said.some((i) => bare(i.text) === bare(m.text) && (time(i.at) ?? m.at) >= m.at - 5000);
  const open = sent.filter((m) => !held.includes(m.text) && !there(m)).map((m) => m.text);
  return [...open, ...held];
}

/** What is being written and does not stand in the conversation yet. */
export function unwritten(items: ChatItem[], live: string[]): string {
  if (!live.length) return "";
  const known = new Set(items.slice(-60).filter((i) => i.role === "agent").map((i) => bare(i.text)));
  return live.filter((text) => text.trim() && !known.has(bare(text)) && ![...known].some((k) => k.startsWith(bare(text)))).join("\n\n");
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

export const sameFolder = (a: string, b: string) => a.replaceAll("\\", "/").toLowerCase() === b.replaceAll("\\", "/").toLowerCase();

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
