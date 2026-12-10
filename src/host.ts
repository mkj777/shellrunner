import { Channel, invoke } from "@tauri-apps/api/core";

export const PROTOCOL = 1;

export interface UsageWindow {
  utilization: number | null;
  resetsAt: string | null;
}

export interface Usage {
  fiveHour: UsageWindow | null;
  sevenDay: UsageWindow | null;
  fetchedAt: number | null;
  error: string | null;
  loading: boolean;
}

export interface Account {
  id: string;
  name: string;
  kind: "claude" | "codex";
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
  agent: "claude" | "codex" | null;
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
}

export interface SyncNote {
  key: string;
  reason?: string;
  saved?: string;
}

export interface Sync {
  on: boolean;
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
  peers: Peer[];
  devices: Device[];
  sync: Sync;
}

export interface Handlers {
  event: (name: string, data: any) => void;
  output: (tab: string, data: Uint8Array) => void;
}

const waiting = new Map<number, { ok: (v: any) => void; fail: (e: string) => void }>();
let next = 0;

export function panes(node: Node): Pane[] {
  return node.type === "pane" ? [node] : [...panes(node.a), ...panes(node.b)];
}

/** Sends a request to the session host and waits for its answer. */
export function call<T = any>(method: string, params: object = {}): Promise<T> {
  const id = ++next;
  return new Promise<T>((ok, fail) => {
    waiting.set(id, { ok, fail });
    invoke("host_send", { message: { id, method, params } }).catch((e) => {
      waiting.delete(id);
      fail(String(e));
    });
  });
}

/** Connects to the session host, starting it if it is not running. */
export async function connect(handlers: Handlers): Promise<void> {
  for (const w of waiting.values()) w.fail("The connection to the session host was lost");
  waiting.clear();
  const messages = new Channel<any>();
  const output = new Channel<ArrayBuffer | number[]>();
  const text = new TextDecoder();
  messages.onmessage = (m) => {
    if (m.event) return handlers.event(m.event, m.data);
    const w = waiting.get(m.id);
    if (!w) return;
    waiting.delete(m.id);
    if (m.error !== undefined) w.fail(m.error);
    else w.ok(m.ok);
  };
  output.onmessage = (raw) => {
    const bytes = new Uint8Array(raw as ArrayBuffer);
    const end = 1 + bytes[0];
    handlers.output(text.decode(bytes.subarray(1, end)), bytes.subarray(end));
  };
  await invoke("host_connect", { messages, output });
}
