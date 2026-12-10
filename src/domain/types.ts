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

export interface Account {
  id: string;
  name: string;
  kind: Provider;
  isDefault: boolean;
  subscription: string | null;
  hidden: boolean;
  takesOver: boolean;
}

export interface Tab {
  kind: "term" | "browser";
  name: string | null;
  label: string;
  cwd: string;
  url: string;
  agent: Provider | null;
  status: string | null;
  busy: boolean;
  waiting: boolean;
  account: string;
  size: [number, number] | null;
  /** The paired computer it runs on; none for this one. */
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
  peer?: string;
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

export interface Device {
  id: string;
  name: string;
  kind: "phone" | "computer";
  online: boolean;
  lastUsed: number;
  /** Whether this computer can be used from here as well. */
  linked: boolean;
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
  on: boolean;
  auto: boolean;
  last: number | null;
  error: string | null;
  conflicts: SyncNote[];
  skipped: SyncNote[];
}

export interface State {
  workspaces: Workspace[];
  tabs: Record<string, Tab>;
  detached: string[];
  accounts: Account[];
  usage: Record<string, Usage>;
  forecast: { level: "green" | "amber" | "red"; text: string; at: number | null } | null;
  remote: { enabled: boolean; address: string | null; error: string | null };
  settings: { startDir: string; autostart: boolean; consented: boolean };
  home: string;
  /** The name of this computer. */
  computer?: string;
  peers: Peer[];
  devices: Device[];
  sync: Sync;
}

export interface SetupStatus {
  consented: boolean;
  allowTools: boolean;
  changes: string[];
  requirements: { name: string; found: boolean; install: string }[];
}
