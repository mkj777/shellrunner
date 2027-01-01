import { byAgent } from "./families.ts";
import type { Need, State, Workspace } from "./types";

const SAID: Record<Need["kind"], string> = {
  call: "Asks for your approval",
  question: "Has a question for you",
  fix: "Does not get on without you",
  blocked: "Was not merged",
  merge: "Is ready for you to merge",
  look: "Its draft is ready for your look",
};

export const needName = ({ kind, text }: Need) => (text ? `${SAID[kind]}: ${text}` : SAID[kind]);

export type RepositoryRow = { ws: Workspace };

interface RepositoryGroup {
  key: string;
  repo: string;
  name: string;
  rows: RepositoryRow[];
  mixedDevices: boolean;
}

const own = "workspaces";
const ungrouped = "no-repository";
const pinnedFirst = (a: Workspace, b: Workspace) => Number(!!b.pinned) - Number(!!a.pinned);

export function repositoryGroups(state: Pick<State, "workspaces">): RepositoryGroup[] {
  const groups = new Map<string, RepositoryGroup>();
  const group = (repo: string) => {
    const key = repo.toLowerCase();
    let found = groups.get(key);
    if (!found) {
      const name = key === own ? "Workspaces" : key === ungrouped ? "No repository" : repo.split("/").at(-1)!;
      found = { key, repo, name, rows: [], mixedDevices: false };
      groups.set(key, found);
    }
    return found;
  };
  const known = new Map(state.workspaces.map((ws) => [ws.id, ws]));
  const repoOf = (ws: Workspace | undefined): string | undefined => ws && (ws.taskRepo || ws.repos?.[0] || repoOf(known.get(ws.parent ?? "")));
  const keyOf = (ws: Workspace) => (byAgent(ws) || ws.task ? (repoOf(ws) ?? ungrouped) : own);
  for (const ws of [...state.workspaces].sort(pinnedFirst)) group(keyOf(ws)).rows.push({ ws });
  const position = (key: string) => key === own ? 0 : key === ungrouped ? 2 : 1;
  const list = [...groups.values()];
  const counts = new Map<string, number>();
  for (const { name } of list) counts.set(name.toLowerCase(), (counts.get(name.toLowerCase()) ?? 0) + 1);
  return list.sort((a, b) => position(a.key) - position(b.key) || a.name.localeCompare(b.name) || a.key.localeCompare(b.key))
    .map((g) => ({
      ...g,
      name: counts.get(g.name.toLowerCase())! > 1 && g.key.includes("/") ? g.repo : g.name,
      mixedDevices: new Set(g.rows.map(({ ws }) => ws.peer || "")).size > 1,
    }));
}

export const needsAttention = ({ ws }: RepositoryRow) => !!(ws.needs || ws.waiting);

export function inSidebarOrder(state: Pick<State, "workspaces">): Workspace[] {
  return repositoryGroups(state).flatMap((group) => group.rows.map(({ ws }) => ws));
}
