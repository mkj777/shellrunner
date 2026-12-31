import { byAgent, families, type Family } from "./families.ts";
import type { Need, OpenPullRequest, State, Workspace } from "./types";

export const DO: Record<Need["kind"], string> = { call: "Approve", question: "Answer", fix: "Decide", blocked: "Decide", merge: "Merge", look: "Look" };

const SAID: Record<Need["kind"], string> = {
  call: "Asks for your approval",
  question: "Has a question for you",
  fix: "Does not get on without you",
  blocked: "Was not merged",
  merge: "Is ready for you to merge",
  look: "Its draft is ready for your look",
};

export const needName = ({ kind, text }: Need) => (text ? `${SAID[kind]}: ${text}` : SAID[kind]);

export type RepositoryRow = { ws: Workspace; child: boolean } | { pr: OpenPullRequest };

interface RepositoryGroup {
  key: string;
  name: string;
  rows: RepositoryRow[];
}

const own = "workspaces";
const ungrouped = "no-repository";
const pinnedFirst = (a: Family, b: Family) => Number(!!b.ws.pinned) - Number(!!a.ws.pinned);
const rows = ({ ws, opened }: Family, child = false): RepositoryRow[] => [
  { ws, child },
  ...opened.sort(pinnedFirst).flatMap((family) => rows(family, true)),
];

export function repositoryGroups(state: Pick<State, "workspaces" | "mine">, peer?: string): RepositoryGroup[] {
  const local = state.workspaces.filter((ws) => (ws.peer || undefined) === peer);
  const groups = new Map<string, RepositoryGroup>();
  const group = (key: string) => {
    let found = groups.get(key);
    if (!found) {
      const name = key === own ? "Workspaces" : key === ungrouped ? "No repository" : key.split("/").at(-1)!;
      found = { key, name, rows: [] };
      groups.set(key, found);
    }
    return found;
  };
  const keyOf = (ws: Workspace) => byAgent(ws) || ws.task ? (ws.taskRepo || ws.repos?.[0])?.toLowerCase() || ungrouped : own;
  for (const family of families(local, (ws) => !!ws.task || (byAgent(ws) && !!(ws.flow || ws.pullRequest?.over))).sort(pinnedFirst)) {
    group(keyOf(family.ws)).rows.push(...rows(family));
  }
  if (!peer && state.mine?.list.length) {
    const known = new Set(state.workspaces.flatMap((ws) => [...(ws.pullRequestUrls ?? []), ws.pullRequest?.url]));
    for (const pr of state.mine.list) {
      if (pr.needs && !known.has(pr.url)) group(pr.project?.toLowerCase() || ungrouped).rows.push({ pr });
    }
  }
  const position = (key: string) => key === own ? 0 : key === ungrouped ? 2 : 1;
  const list = [...groups.values()];
  const counts = new Map<string, number>();
  for (const { name } of list) counts.set(name, (counts.get(name) ?? 0) + 1);
  return list.sort((a, b) => position(a.key) - position(b.key) || a.name.localeCompare(b.name) || a.key.localeCompare(b.key))
    .map((g) => counts.get(g.name)! > 1 && g.key.includes("/") ? { ...g, name: g.key } : g);
}

export const needsAttention = (row: RepositoryRow) => "ws" in row ? !!(row.ws.needs || row.ws.waiting) : !!row.pr.needs;

export function inSidebarOrder(state: Pick<State, "workspaces" | "mine" | "peers">): Workspace[] {
  return [undefined, ...(state.peers ?? []).map((p) => p.id)].flatMap((peer) =>
    repositoryGroups(state, peer).flatMap((group) => group.rows.flatMap((row) => "ws" in row ? [row.ws] : [])),
  );
}
