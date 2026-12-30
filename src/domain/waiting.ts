import { byAgent, families, type Family } from "./families.ts";
import type { Need, OpenPullRequest, PullRequest, State, Workspace } from "./types";

/** Something the user has to do, with the workspace or the pull request it is about. */
export interface Waiting {
  key: string;
  name: string;
  need: Need;
  /** `owner/repo`; none if it is not known. */
  project?: string;
  pullRequest?: PullRequest | null;
  /** Where its agent is. */
  ws?: Workspace;
  /** Set if its row stands only here: with what its agents opened. */
  family?: Family;
}

/** What the user does about it, in one word. */
export const DO: Record<Need["kind"], string> = { call: "Approve", question: "Answer", fix: "Decide", blocked: "Decide", merge: "Merge", look: "Look" };

const SAID: Record<Need["kind"], string> = {
  call: "Asks for your approval",
  question: "Has a question for you",
  fix: "Does not get on without you",
  blocked: "Was not merged",
  merge: "Is ready for you to merge",
  look: "Its draft is ready for your look",
};

/** The same in a sentence, with the reason if there is one. */
export const needName = ({ kind, text }: Need) => (text ? `${SAID[kind]}: ${text}` : SAID[kind]);

/** How many stand in the sidebar before the rest folds away; one more than that is shown rather than folded. */
const SHOWN = 8;

export const shownOf = (list: Waiting[], all: boolean): Waiting[] => (all || list.length <= SHOWN + 1 ? list : list.slice(0, SHOWN));

/** Whether its row leaves its place for the top while it needs the user; a workspace of the user's own stays where they put it. */
const comesUp = (ws: Workspace) => !!ws.needs && byAgent(ws);

/** Whether it stands by where it goes, and not under the session that opened it. */
const apart = (ws: Workspace) => byAgent(ws) && (!!ws.needs || !!ws.flow);

export type SectionName = "Workspaces" | "Later for you" | "Autopilot" | "Tasks";

function sectionOf(ws: Workspace): SectionName {
  if (!byAgent(ws)) return "Workspaces";
  if (!ws.flow) return "Tasks";
  return ws.flow === "auto" ? "Autopilot" : "Later for you";
}

/** What stands under a computer: the user's workspaces, what will need them later, what goes on without them, and what builds nothing. */
export function sections(list: Workspace[]): { name: SectionName; list: Family[] }[] {
  const all = families(list, apart).filter((f) => !comesUp(f.ws));
  const names: SectionName[] = ["Workspaces", "Later for you", "Tasks", "Autopilot"];
  const pinnedFirst = (a: Family, b: Family) => Number(!!b.ws.pinned) - Number(!!a.ws.pinned);
  return names.map((name) => ({ name, list: all.filter((f) => sectionOf(f.ws) === name).sort(pinnedFirst) })).filter((s) => s.list.length > 0);
}

const rows = (family: Family): Workspace[] => [family.ws, ...family.opened.flatMap(rows)];

/** The workspaces from top to bottom as their rows stand in the sidebar, also the folded ones. */
export function inSidebarOrder(state: Pick<State, "workspaces" | "calls" | "mine" | "peers">): Workspace[] {
  const top = waitingFor(state).flatMap((w) => (w.family ? rows(w.family) : []));
  const computers = [undefined, ...(state.peers ?? []).map((p) => p.id)];
  const below = computers.flatMap((id) => sections(state.workspaces.filter((w) => (w.peer || undefined) === id)).flatMap((s) => s.list.flatMap(rows)));
  return [...top, ...below];
}

const asRow = (pr: OpenPullRequest): PullRequest => ({ number: pr.number, url: pr.url, draft: pr.draft });

/** All that waits for the user, on every computer and on GitHub, each once: what stops an agent first, then the latest. */
export function waitingFor(state: Pick<State, "workspaces" | "calls" | "mine">): Waiting[] {
  const { workspaces, calls = [], mine } = state;
  const byId = new Map(families(workspaces, apart).map((f) => [f.ws.id, f]));
  const here = workspaces.filter((w) => w.needs).map((ws): Waiting => ({ key: ws.id, name: ws.name, need: ws.needs!, project: ws.repos?.[0], pullRequest: ws.pullRequest, ws, family: comesUp(ws) ? byId.get(ws.id) : undefined }));
  const detached = calls.filter((c) => !c.workspace).map((c): Waiting => ({ key: c.id, name: c.tool, need: { kind: "call", text: c.tool, since: c.at } }));
  const known = new Set(workspaces.flatMap((w) => w.pullRequestUrls ?? [w.pullRequest?.url]));
  const left = (mine?.list ?? []).filter((pr) => pr.needs && !known.has(pr.url)).map((pr): Waiting => ({ key: pr.url, name: pr.title, need: pr.needs!, project: pr.project, pullRequest: asRow(pr) }));
  const later = ({ need }: Waiting) => (need.kind === "look" || need.kind === "merge" ? 1 : 0);
  return [...here, ...detached, ...left].sort((a, b) => later(a) - later(b) || (b.need.since ?? 0) - (a.need.since ?? 0));
}
