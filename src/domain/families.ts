import type { PullRequest, Workspace } from "./types";

/** What agents stand under. */
export type Session = Pick<Workspace, "id" | "name">;

/** A workspace and what its agents opened with `start_agent`. */
export interface Family {
  ws: Workspace;
  opened: Family[];
}

/** The workspaces as families, in their order; one whose parent is not in the list, or that is `apart`, stands on its own. */
export function families(list: Workspace[], apart: (ws: Workspace) => boolean = () => false): Family[] {
  const known = new Map(list.map((ws) => [ws.id, { ws, opened: [] } as Family]));
  const roots: Family[] = [];
  for (const family of known.values()) ((apart(family.ws) ? undefined : known.get(family.ws.parent ?? "")?.opened) ?? roots).push(family);
  return roots;
}

/** What the row of a task or subagent is called: the name the user typed, else its GitHub repository, else its own name. */
export const openedName = (ws: Pick<Workspace, "name" | "renamed" | "repos">) => (ws.renamed ? ws.name : (ws.repos?.[0]?.split("/")[1] ?? ws.name));

/** Whether an agent or the Claude desktop app opened it; an older computer says only by whom. */
export const byAgent = (ws: Workspace) => ws.opened ?? (ws.desktop || !!ws.startedBy);

/** What stands under a workspace that closes: how many subagents, how many of them work, and whether it works itself. */
export interface Closing {
  subagents: number;
  working: number;
  itself: boolean;
}

/** What the user closes: the workspace with its subagents, only the workspace, or nothing. */
export type CloseAnswer = "all" | "alone" | null;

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

const OVER = { merged: "merged", closed: "closed without a merge" };

/** What a pull request is called, with what the user can do with it, or why its agent is still there once it is over. */
export function pullRequestName(pr: PullRequest): string {
  const stand = pr.over ? OVER[pr.over] : pr.draft ? "draft" : "ready for review";
  return `Pull request #${pr.number}, ${stand}${pr.stays ? `. Agent stays: ${pr.stays}` : ""}`;
}

/** What the sign of a pull request says by its color: a running check before draft or ready, a failed or cancelled one only where it is ready, as the agent takes care of a draft. */
export function pullRequestLook(pr: PullRequest) {
  if (pr.over) return pr.over;
  if (pr.checks?.state === "running") return "running";
  if (pr.draft) return "draft";
  if (pr.checks?.state === "failed") return "failed";
  return pr.cancelled?.length ? "cancelled" : "ready";
}

/** What the checks and the review of an open pull request came to, in words; empty where there is nothing to say. */
export function checksName(pr: PullRequest): string {
  if (pr.over) return "";
  if (!pr.checks) return pr.cancelled?.length ? `Cancelled: ${pr.cancelled.join(", ")}` : "";
  const { state, failed = [] } = pr.checks;
  if (state === "running") return "Checks or review running";
  if (state === "failed") return `Failed: ${failed.join(", ")}`;
  return pr.draft ? "Checks passed. A draft has no review yet." : "All checks passed";
}

/** Why nobody solves the merge conflict of a pull request yet; empty where it waits for no other. */
export function turnName(pr: PullRequest): string {
  if (pr.over || !pr.waitsFor) return "";
  const { number, files } = pr.waitsFor;
  const more = files.length > 1 ? ` and ${files.length - 1} more` : "";
  return `Merge conflict, solved after #${number} is merged. Both change ${files[0]}${more}`;
}

/** How many digits the numbers of the pull requests have in the sidebar: those of the longest, and at least four, so that names stay where they are. */
export const numberWidth = (list: Pick<Workspace, "pullRequest">[]): number => Math.max(4, ...list.map((ws) => `${ws.pullRequest?.number ?? ""}`.length));

/** The first steps of the stair, which are the widest. */
const STEPS = 3;

/** How far a row of `level` stands behind one of the first level: every level a step further, a smaller one on a narrow sidebar and far down, so that names keep their room. */
export function indent(level: number, narrow: boolean): number {
  const step = narrow ? 10 : 16;
  const below = Math.max(0, level - 1);
  return Math.min(below, STEPS) * step + Math.max(0, below - STEPS) * (step / 2);
}
