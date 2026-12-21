import type { Workspace } from "./types";

/** A workspace and what its agents opened with `start_agent`. */
export interface Family {
  ws: Workspace;
  opened: Family[];
}

/** The workspaces as families, in their order; one whose parent is not in the list stands on its own. */
export function families(list: Workspace[]): Family[] {
  const known = new Map(list.map((ws) => [ws.id, { ws, opened: [] } as Family]));
  const roots: Family[] = [];
  for (const family of known.values()) (known.get(family.ws.parent ?? "")?.opened ?? roots).push(family);
  return roots;
}

/** The repositories of an opened workspace that its session is not in, without their owners. */
export function otherRepos(ws: Workspace, session: Workspace): string {
  return (ws.repos ?? [])
    .filter((repo) => !session.repos?.includes(repo))
    .map((repo) => repo.split("/").pop())
    .join(", ");
}
