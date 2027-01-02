import type { Companion } from "./chat";
import type { Voice } from "./voice";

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
  /** The login has to be renewed before new values can come from this computer. */
  expired?: boolean;
  loading: boolean;
}

export type Provider = "claude" | "codex" | "antigravity";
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

/** An agent CLI that is recognized when it is installed; not all of them are agents shellrunner works with. */
export type CliKind = AgentKind | "copilot" | "cursor" | "pi" | "hermes";

export interface Cli {
  kind: CliKind;
  version: string | null;
}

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

/** How much an agent's session holds, as its session file says. */
export interface Context {
  tokens: number;
  /** When its last turn was, in seconds. */
  at: number;
  /** Whether its prompt cache is gone, so that the next prompt pays for all of it again. */
  cold: boolean;
}

/** About how many percent of an account's limits something used. */
export interface Spent {
  account: string;
  fiveHour: number | null;
  sevenDay: number | null;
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
  /** Its task has a question for the user, also after a look at the terminal. */
  asks?: boolean;
  account: string;
  /** When it goes on after a full limit, in seconds since 1970; also while it sleeps. */
  goesOnAt?: number | null;
  /** The account it is switching to right now; it takes no input meanwhile. */
  switching?: string | null;
  closeAsked?: number | null;
  /** Other tabs the same caller asked to close at about the same time: one question for all. */
  closeWith?: string[];
  sleepAsked?: number | null;
  /** The account another agent asks to move it to. */
  switchAsked?: string | null;
  /** The workspace of the agent that started it. */
  startedBy?: string | null;
  size: [number, number] | null;
  /** Missing where no session says it, and from an older computer. */
  context?: Context | null;
  /** What its voice conversation does, while there is one. */
  voice?: { does: Voice; since: number } | null;
  /** The other computer it runs on; none for this one. */
  peer?: string;
}

export type Node =
  | { type: "pane"; id: string; tabs: string[]; active: string }
  | { type: "split"; id: string; dir: "row" | "col"; ratio: number; a: Node; b: Node };

export type Pane = Extract<Node, { type: "pane" }>;

/** The pull request of an agent, as GitHub last said. */
export interface PullRequest {
  number: number;
  url: string;
  draft: boolean;
  /** Set once it is over and the agent is still there. */
  over?: "merged" | "closed";
  /** Why the agent stays although it is over. */
  stays?: string;
  /** Where the checks and the review of its newest commit stand; missing without any. */
  checks?: Checks | null;
  /** The names of the checks that were cancelled and have no other result. */
  cancelled?: string[];
  /** The one that is merged before its merge conflict is solved, as both change `files`. */
  waitsFor?: { number: number; url: string; files: string[] };
}

export interface Checks {
  state: "running" | "passed" | "failed";
  /** The names of the checks that failed. */
  failed?: string[];
}

/** What the user has to do about a workspace or a pull request. */
export interface Need {
  /** `fix`: its agent does not get it green. `blocked`: its review ended without a merge. `merge`: it is ready and has no `auto-merge`. */
  kind: "call" | "question" | "fix" | "blocked" | "merge" | "look";
  text: string;
  since?: number | null;
  /** Where the question stands on GitHub. */
  url?: string | null;
}

/** An open pull request of the user on GitHub, whether or not an agent is here for it. */
export interface OpenPullRequest {
  number: number;
  url: string;
  title: string;
  project: string;
  draft: boolean;
  needs: Need | null;
}

export interface Workspace {
  id: string;
  name: string;
  renamed?: boolean;
  pinned: boolean;
  root: Node;
  waiting: number;
  busy: boolean;
  /** GitHub repositories its tabs are in, as `owner/repo`. */
  repos?: string[];
  /** When someone or an agent last worked in it, in seconds. */
  used?: number | null;
  /** The name of the workspace of the agent that started it, if an agent did. */
  startedBy?: string | null;
  /** The id of that workspace while it is open; it is on the same computer. */
  parent?: string | null;
  peer?: string;
  /** Whether the Claude desktop app started its agent. */
  desktop?: boolean;
  /** Whether an agent or the desktop app opened it, also when the session of that agent is gone; a computer with an older version does not say. */
  opened?: boolean;
  /** The pull request of its agent, open or over. */
  pullRequest?: PullRequest | null;
  /** Of all its terminals; an older computer does not say. */
  pullRequestUrls?: string[];
  task?: boolean;
  taskRepo?: string | null;
  needs?: Need | null;
  /** Until when its agent stands still because its account is full. */
  stuckUntil?: number | null;
  /** What its agents used of the limits, for each account. */
  spent?: Spent[];
}

/** The operating system of a computer. */
export type System = "macOS" | "Windows";

export interface Peer {
  id: string;
  name: string;
  /** Known also while it is offline; missing until it is known. */
  system?: System | null;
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

/** A tool call Claude Code holds until the user answers. */
export interface HeldCall {
  id: string;
  tab: string;
  workspace: string;
  kind: "prompt" | "blocked";
  tool: string;
  call: string;
  cut: boolean;
  cwd: string;
  about: string;
  reason: string;
  at: number;
}

/** An issue that waits for its start. */
export interface WaitingIssue {
  /** `owner/repo` */
  repo: string;
  number: number;
  title: string;
  url: string;
  why: string;
  /** Only the user can change what holds it up. */
  stuck: boolean;
}

export interface Queue {
  waiting: WaitingIssue[];
  /** Why GitHub could not be asked. */
  error: string | null;
}

export interface State {
  workspaces: Workspace[];
  tabs: Record<string, Tab>;
  accounts: Account[];
  usage: Record<string, Usage>;
  forecast: Forecast | null;
  /** The agent CLIs installed on this computer. */
  clis?: Cli[];
  remote: { enabled: boolean; address: string | null; error: string | null };
  settings: { startDir: string; autostart: boolean; consented: boolean; agentsFromOthers: boolean; awake: boolean; leanMcp: boolean; sharedMcp: string[]; mainAccount: string; cpuLimit: number | null; cpuAll: number; checkWatch: boolean; startIssues: number; chatView: boolean };
  /** The issues with the label `start`; none while they do not start by themselves or before GitHub answered. */
  queue?: Queue | null;
  calls?: HeldCall[];
  /** The names and figures of the user's chats; none while the chat view is off. */
  companions?: Companion[];
  /** The accounts whose programs said that they have no voice conversations. */
  voiceless?: string[];
  /** The open pull requests of the user, when GitHub last answered, and why it does not now. */
  mine?: { list: OpenPullRequest[]; at: number | null; error: string | null };
  /** The terminals do not answer; they may still run. */
  stuck?: boolean;
  home: string;
  /** The name of this computer. */
  computer?: string;
  system?: System | null;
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

export interface BackgroundStatus {
  /** Why the terminal keeper cannot be used. */
  error: string | null;
  host: { version: string; pid: number; since: number; terminals: number; agents: number; stays: string | null };
  keeper: { version?: string; pid?: number; since?: number; terminals?: { tab: string; alive: boolean }[]; error?: string } | null;
}

export interface TailscaleStatus {
  state: "ready" | "off" | "missing";
  install: string;
}
