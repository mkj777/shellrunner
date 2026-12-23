import type { PullRequest, Workspace } from "./types";

/** What agents stand under: a workspace, or the Claude desktop app, which has none. */
export type Session = Pick<Workspace, "id" | "name" | "repos">;

/** The Claude desktop app on a computer. Its chats cannot be told apart, so they are one session. */
export const desktopSession = (peer?: string): Session => ({ id: peer ? `desktop/${peer}` : "desktop", name: "Desktop Session" });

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

/** The families of the user's own sessions, and those the Claude desktop app started. */
export function bySession(list: Workspace[]): { own: Family[]; desktop: Family[] } {
  const all = families(list);
  return { own: all.filter((f) => !f.ws.desktop), desktop: all.filter((f) => f.ws.desktop) };
}

/** Whether a workspace stands under "Desktop Session", itself or through the session that started it. */
export function underDesktop(list: Workspace[], id: string): boolean {
  const holds = (f: Family): boolean => f.ws.id === id || f.opened.some(holds);
  return bySession(list).desktop.some(holds);
}

const OVER = { merged: "merged", closed: "closed without a merge" };

/** What a pull request is called, with what the user can do with it, or why its agent is still there once it is over. */
export function pullRequestName(pr: PullRequest): string {
  const stand = pr.over ? OVER[pr.over] : pr.draft ? "draft" : "ready for review";
  return `Pull request #${pr.number}, ${stand}${pr.stays ? `. Agent stays: ${pr.stays}` : ""}`;
}

/** How many digits of a pull request the sidebar keeps room for: all it shows, and three before there is one, so that names stay where they are. */
export const numberWidth = (list: Workspace[]): number => Math.max(3, ...list.map((ws) => `${ws.pullRequest?.number ?? ""}`.length));

/** The repositories of an opened workspace that its session is not in, without their owners. */
export function otherRepos(ws: Workspace, session: Session): string {
  return (ws.repos ?? [])
    .filter((repo) => !session.repos?.includes(repo))
    .map((repo) => repo.split("/").pop())
    .join(", ");
}
