export interface UsageWindow {
  utilization: number | null;
  resetsAt: string | null;
}

export interface Usage {
  fiveHour: UsageWindow | null;
  sevenDay: UsageWindow | null;
  monthly?: UsageWindow | null;
  plan?: string | null;
  fetchedAt: number | null;
  error: string | null;
  loading: boolean;
}

export type Provider = "claude" | "codex";
/** A project or folder a terminal of this computer has worked in. */
export interface Recent {
  path: string;
  name: string;
  kind: "github" | "git" | "folder";
  repo: string | null;
  lastUsed: number;
}

/** What a terminal can run; OpenCode brings no accounts of its own. */
export type AgentKind = Provider | "opencode";

export interface Account {
  id: string;
  name: string;
  kind: Provider;
  isDefault: boolean;
  subscription: string | null;
  hidden: boolean;
  takesOver: boolean;
  forecast: Forecast | null;
}

export interface Forecast {
  level: "green" | "amber" | "red";
  text: string;
  at: number | null;
}

export interface Tab {
  kind: "term" | "browser";
  name: string | null;
  label: string;
  cwd: string;
  /** The GitHub repository it is in, as `owner/repo`. */
  repo?: string | null;
  url: string;
  agent: AgentKind | null;
  status: string | null;
  busy: boolean;
  waiting: boolean;
  account: string;
  /** The account it is switching to right now; it takes no input meanwhile. */
  switching?: string | null;
  /** Until when a prompt waits for the limit to end, in seconds. */
  held?: number | null;
  closeAsked?: number | null;
  sleepAsked?: number | null;
  /** The workspace of the agent that started it. */
  startedBy?: string | null;
  /** For an agent the chef steers: 1 read, 2 build. */
  level?: number | null;
  task?: string | null;
  size: [number, number] | null;
  /** The other computer it runs on; none for this one. */
  peer?: string;
}

export type Node =
  | { type: "pane"; id: string; tabs: string[]; active: string }
  | { type: "split"; id: string; dir: "row" | "col"; ratio: number; a: Node; b: Node };

export type Pane = Extract<Node, { type: "pane" }>;

export interface Workspace {
  id: string;
  name: string;
  pinned: boolean;
  account: string;
  root: Node;
  waiting: number;
  busy: boolean;
  /** GitHub repositories its tabs are in, as `owner/repo`. */
  repos?: string[];
  /** When someone or an agent last worked in it, in seconds. */
  used?: number | null;
  /** The workspace of the agent that started it, if an agent did. */
  startedBy?: string | null;
  peer?: string;
  /** The task whose agent runs in it; such a workspace is not listed with the others. */
  task?: string | null;
  /** The chef runs in it. */
  chef?: boolean;
}

export interface TaskRow {
  id: string;
  title: string;
  kind: string;
  project: string;
  state: "working" | "checking" | "needs you" | "done" | "stopped";
  model: string;
  effort: string | null;
  question: { text: string; options: string[]; kind: string } | null;
  result: { summary: string; decided: string; verified: string; minor: string[]; notes: string[] } | null;
  link: string | null;
  /** The terminal of its agent while there is one. */
  tab: string | null;
  conversation: boolean;
  note: string | null;
  error: string | null;
  tookOver: boolean;
  release: boolean;
  changed: number;
}

export interface Peer {
  id: string;
  name: string;
  online: boolean;
  windows: boolean;
  lastSeen: number;
  error: string | null;
  workspaces: Workspace[];
}

/** Another device of the group. */
export interface Member {
  id: string;
  name: string;
  kind: "phone" | "computer";
  address: string;
  online: boolean;
  lastSeen: number;
  error: string | null;
}

export interface SyncNote {
  key: string;
  reason?: string;
  saved?: string;
}

export interface SetupEntry {
  key: string;
  status: "same" | "new" | "newer" | "removed" | "here" | "conflict" | "blocked";
  mine: string | null;
  theirs: string | null;
  newer: "here" | "there" | null;
  reason: string | null;
}

export interface Ignored {
  name: string;
  place: string;
  reason: string;
}

export interface Comparison {
  entries: SetupEntry[];
  error: string | null;
  ignored: Ignored[];
  theirIgnored: Ignored[] | null;
}

export interface Sync {
  auto: boolean;
  last: number | null;
  error: string | null;
  conflicts: SyncNote[];
  skipped: SyncNote[];
}

/** Something an agent may not do by itself, waiting for the user or decided by them. */
export interface Approval {
  id: string;
  agent: string;
  workspace: string;
  project: string;
  action: string;
  commands: string[];
  reason: string;
  ci: string | null;
  at: number;
  /** "" for what an agent asked for, else an open permission prompt or an auto mode block. */
  kind: "" | "prompt" | "blocked";
  state: "open" | "approved" | "denied" | "done" | "expired";
  by: string | null;
  note: string | null;
}

export interface ChefEntry {
  at: number;
  by: "user" | "chef" | "rule";
  agent: string;
  project: string;
  what: string;
}

export interface Chef {
  on: boolean;
  tab: string | null;
  /** On, and an agent runs in the chosen terminal. */
  active: boolean;
  record: ChefEntry[];
  approvals: Approval[];
}

export interface State {
  workspaces: Workspace[];
  tabs: Record<string, Tab>;
  detached: string[];
  accounts: Account[];
  usage: Record<string, Usage>;
  forecast: Forecast | null;
  remote: { enabled: boolean; address: string | null; error: string | null };
  settings: { startDir: string; autostart: boolean; consented: boolean; agentsFromOthers: boolean; awake: boolean; leanMcp: boolean; sharedMcp: string[]; mainAccount: string; reserve: number };
  chef?: Chef;
  tasks: TaskRow[];
  home: string;
  /** The name of this computer. */
  computer?: string;
  peers: Peer[];
  members: Member[];
  sync: Sync;
}

export interface DesktopStatus {
  found: boolean;
  added: boolean;
  state: "absent" | "off" | "disconnected" | "failing" | "waiting" | "connected";
  reason: string | null;
  confirmed: boolean;
  disconnected: boolean;
  switchGone: boolean;
}

export interface SetupStatus {
  consented: boolean;
  allowTools: boolean;
  missing: string[];
  desktop: DesktopStatus;
  changes: string[];
  requirements: { name: string; found: boolean; install: string; optional: boolean }[];
}
