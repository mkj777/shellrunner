import type { HostInfo } from "./lifecycle.ts";

/** What a release changed, as `scripts/releases.mjs` writes it into `latest.json`. */
export interface Release {
  version: string;
  app: string[];
  terminals: string[];
  /** Whether the terminal keeper is another one than in the release before. */
  keeper: boolean;
}

/** The fields of `latest.json` that say what an update means here. */
export interface Announced {
  keeper_protocol?: unknown;
  releases?: unknown;
}

export interface Keeper {
  protocol?: number;
  version?: string;
}

/**
 * What an update does to the terminals: `stay` when only the app is new, `partly` when they stay but a part of
 * the update waits for a restart of everything, `end` when they cannot stay and `unknown` when the running
 * keeper does not say what it is.
 */
export type Terminals = "stay" | "partly" | "end" | "unknown";

export interface Offer {
  version: string;
  terminals: Terminals;
  /** What is new in the app and in the terminals since the versions that run now. */
  news: { app: string[]; terminals: string[] };
}

function compare(a: string, b: string): number {
  const [x, y] = [a, b].map((v) => v.split(".").map(Number));
  return x[0] - y[0] || x[1] - y[1] || x[2] - y[2];
}

const isRelease = (r: Partial<Release> | null) => typeof r?.version === "string" && Array.isArray(r.app) && Array.isArray(r.terminals) && typeof r.keeper === "boolean";

/** The terminal keeper of the new version works with the running one only if the release says so with the same protocol. */
export function keeperCompatible(running: unknown, announced: unknown): boolean {
  return typeof running === "number" && typeof announced === "number" && running === announced;
}

/** Compares an update with what runs: the app of version `current` and a keeper that may be older. */
export function offerOf(version: string, announced: Announced, current: string, keeper: Keeper | null): Offer {
  const listed = Array.isArray(announced.releases) && announced.releases.every(isRelease) ? (announced.releases as Release[]) : [];
  const since = (from: string) => listed.filter((r) => compare(r.version, from) > 0 && compare(r.version, version) <= 0);
  const notes = (from: string, part: "app" | "terminals") => [...new Set(since(from).flatMap((r) => r[part]))];
  const running = keeper?.version;
  const news = { app: notes(current, "app"), terminals: running ? notes(running, "terminals") : [] };
  if (!keeper || keeper.protocol === undefined) return { version, terminals: "unknown", news };
  if (!keeperCompatible(keeper.protocol, announced.keeper_protocol)) return { version, terminals: "end", news };
  const known = !!running && listed.some((r) => r.version === version) && listed.some((r) => compare(r.version, running) <= 0);
  return { version, terminals: known && !since(running!).some((r) => r.keeper) ? "stay" : "partly", news };
}

/** What the update does to the terminals, in two words. */
export const FATE: Record<Terminals, string> = { stay: "keeps running", partly: "keeps running", end: "will end", unknown: "may end" };

/** What becomes of the terminals when everything restarts, with numbers if the host knows them. */
export function endOf(terminals: Terminals, info: HostInfo | null): string {
  if (!info || info.stuck) return FATE[terminals];
  const agents = info.agents.length;
  const parts = [info.terminals && `${info.terminals} will end`, agents && `${agents} ${agents === 1 ? "agent continues" : "agents continue"}`];
  return parts.filter(Boolean).join(", ") || "none open";
}

/** What "Restart everything" costs when the terminals could stay. */
export function costOf(info: HostInfo | null): string {
  if (!info || info.stuck) return "It ends your terminals.";
  const count = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`;
  const parts = [info.terminals && `ends ${count(info.terminals, "terminal")}`, info.working && `interrupts ${count(info.working, "agent")}`];
  const cost = parts.filter(Boolean).join(" and ");
  return cost && `It ${cost}.`;
}

/** The first notes and how many are left out. */
export const shorten = (notes: string[], most: number) => ({ shown: notes.slice(0, most), more: Math.max(0, notes.length - most) });
