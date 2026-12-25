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

/** What closes with a workspace: how many subagents, how many of them work, and whether it works itself. */
export interface Closing {
  subagents: number;
  working: number;
  itself: boolean;
}

const below = (family: Family): Family[] => family.opened.flatMap((f) => [f, ...below(f)]);

export function closingWith(list: Workspace[], id: string): Closing {
  const family = families(list).flatMap((f) => [f, ...below(f)]).find((f) => f.ws.id === id);
  const subagents = family ? below(family) : [];
  return { subagents: subagents.length, working: subagents.filter((f) => f.ws.busy).length, itself: !!family?.ws.busy };
}

/** What "Close others" closes, each with its subagents: all but `id` and the pinned ones, and no session one of these stands under. */
export function othersOf(list: Workspace[], id: string): Workspace[] {
  const stays = (f: Family) => f.ws.id === id || f.ws.pinned;
  const topmost = (f: Family): Workspace[] => (stays(f) || below(f).some(stays) ? f.opened.flatMap(topmost) : [f.ws]);
  return families(list).flatMap(topmost);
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

/** The first steps of the stair, which are the widest. */
const STEPS = 3;

/** How far a row of `level` stands behind one of the first level: every level a step further, a smaller one on a narrow sidebar and far down, so that names keep their room. */
export function indent(level: number, narrow: boolean): number {
  const step = narrow ? 10 : 16;
  const below = Math.max(0, level - 1);
  return Math.min(below, STEPS) * step + Math.max(0, below - STEPS) * (step / 2);
}

/** Which of the lines with a repository carries the pull request: the one it is in, or else the first. */
export function pullRequestLine(repos: string[], pr: PullRequest): number {
  const at = repos.findIndex((repo) => pr.url.toLowerCase().includes(`/${repo.toLowerCase()}/pull/`));
  return Math.max(0, at);
}

/** The repositories of an opened workspace that its session is not in, without their owners. */
export function otherRepos(ws: Workspace, session: Session): string {
  return (ws.repos ?? [])
    .filter((repo) => !session.repos?.includes(repo))
    .map((repo) => repo.split("/").pop())
    .join(", ");
}
