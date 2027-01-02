import { folderName, sameFolder, type Companion } from "./chat.ts";
import type { Need, System } from "./types";

/** A task as its computer lists it. */
export interface WorkTask {
  key: string;
  title: string;
  /** `owner/repo`, a folder that is not on GitHub, or nothing for work outside of any project. */
  repository: string;
  state: "working" | "needs you" | "done" | "stopped";
  model: string | null;
  question: { text: string; options?: string[] | null; kind?: string | null; comment?: string | null } | null;
  result: { summary: string; decided?: string; verified?: string } | null;
  link: string | null;
  note: string | null;
  issues: number[];
  /** Whether its pull request is still open. */
  waits: boolean;
  branch: string | null;
  autopilot: boolean;
  /** It ended with a report the user has not marked done. */
  unread?: boolean;
  /** When it last changed, in seconds. */
  changed: number;
  folder?: string;
  text?: string;
  /** The terminal of its agent on this computer. */
  tab?: string | null;
  /** The main companion of this computer handed it out. */
  main?: boolean;
  /** A change waits for its agent. */
  due?: boolean;
  /** The computer it runs on, if that is another one. */
  computer?: string;
  system?: System | null;
}

export type Standing = "question" | "look" | "fix" | "blocked" | "merge" | "running" | "merging" | "checking";

export interface WorkPull {
  url: string;
  number: number;
  title: string;
  repository: string;
  draft: boolean;
  /** Its newest commit. */
  head: string;
  branch: string;
  added: number;
  removed: number;
  autoMerge: boolean;
  conflict: boolean;
  checks: "running" | "failed" | "";
  updated: number | null;
  needs: Need | null;
  /** Where its agent is. */
  at: { tab?: string; computer?: string; system?: System | null } | null;
  status: Standing;
}

export interface MergedPull {
  url: string;
  number: number;
  title: string;
  repository: string;
  merged: number;
  added: number;
  removed: number;
}

export interface WorkIssue {
  repo: string;
  number: number;
  url: string;
  title: string;
  updated: number | null;
  labels: string[];
  blockedBy: string[];
  /** Whether the user may label it. */
  writes: boolean;
  pr: { number: number; url: string } | null;
}

export interface Work {
  tasks: WorkTask[];
  pulls: WorkPull[];
  merged: MergedPull[];
  issues: WorkIssue[];
  login: string | null;
  at: number | null;
  error: string | null;
}

/** What a pull request looks like at the commit the user sees. */
export interface PullDetails {
  url: string;
  head: string;
  draft: boolean;
  state: string;
  base: string;
  files: number;
  text: string;
  checks: { name: string; state: "passed" | "running" | "failed"; seconds: number | null }[];
  pictures: string[];
  closes: { number: number; url: string }[];
}

export type Status = Standing | "report" | "merged" | "done" | "stopped";

/** One piece of work: a task, its pull request, or both. */
export interface Item {
  key: string;
  title: string;
  repository: string;
  task?: WorkTask;
  pull?: WorkPull;
  merged?: MergedPull;
  status: Status;
  /** What it asks, says or fails at, in one or two sentences. */
  says: string;
  /** When it last changed, in seconds. */
  at: number;
}

export interface Place {
  path: string;
  repo?: string | null;
}

const WAITING: Status[] = ["question", "look", "fix", "blocked", "merge", "report"];
const OVER: Status[] = ["merged", "done", "stopped"];

export const waitsForUser = (i: Item) => WAITING.includes(i.status);
export const isOver = (i: Item) => OVER.includes(i.status);

export const LABELS: Record<Status, string> = {
  question: "Needs answer",
  look: "Ready for look",
  report: "Ready for look",
  fix: "Needs a fix",
  blocked: "Review stopped",
  merge: "Ready to merge",
  running: "Running",
  merging: "Auto-merge",
  checking: "Checking",
  merged: "Merged",
  done: "Done",
  stopped: "Stopped",
};

export const isAutopilot = (i: Item) => !!i.task?.autopilot || !!i.pull?.autoMerge;
export const labelOf = (i: Item) => (i.status === "running" && isAutopilot(i) ? "Autopilot" : LABELS[i.status]);

/** The name of a project, without its owner or the folders above it. */
export const shortName = (repository: string) => (repository ? folderName(repository) : "No project");

const numberIn = (url?: string | null) => Number(url?.match(/\/pull\/(\d+)/)?.[1]) || null;
export const pullNumber = (i: Item) => i.pull?.number ?? i.merged?.number ?? numberIn(i.task?.link);
export const pullUrl = (i: Item) => i.pull?.url ?? i.merged?.url ?? i.task?.link ?? null;

function statusOf(task: WorkTask, pull?: WorkPull, merged?: MergedPull): Status {
  if (task.state === "needs you") return "question";
  if (task.state === "working" || task.due) return "running";
  if (pull) return pull.status;
  if (merged) return "merged";
  if (task.state === "stopped") return "stopped";
  return task.unread ? "report" : task.waits ? "checking" : "done";
}

function saysOf(task: WorkTask | undefined, pull: WorkPull | undefined, status: Status): string {
  if (status === "question") return task?.question?.text || pull?.needs?.text || "";
  if (status === "fix" || status === "blocked") return pull?.needs?.text ?? "";
  if (status === "running" && task?.due) return "Your change waits for its agent.";
  return task?.result?.summary || task?.note || "";
}

/** Everything that is or was worked on, what changed last first. A task and its pull request are one. */
export function itemsOf(work: Work): Item[] {
  const pulls = new Map(work.pulls.map((p) => [p.url, p]));
  const merged = new Map(work.merged.map((p) => [p.url, p]));
  const shown = new Set<string>();
  const items: Item[] = [];
  for (const task of work.tasks) {
    const first = !!task.link && !shown.has(task.link);
    const pull = first ? pulls.get(task.link!) : undefined;
    const over = first ? merged.get(task.link!) : undefined;
    if (pull || over) shown.add(task.link!);
    const status = statusOf(task, pull, over);
    items.push({ key: task.key, title: task.title, repository: task.repository, task, pull, merged: over, status, says: saysOf(task, pull, status), at: Math.max(task.changed, over?.merged ?? 0) });
  }
  for (const pull of work.pulls) {
    if (!shown.has(pull.url)) items.push({ key: pull.url, title: pull.title, repository: pull.repository, pull, status: pull.status, says: saysOf(undefined, pull, pull.status), at: pull.updated ?? 0 });
  }
  for (const pull of work.merged) {
    if (!shown.has(pull.url)) items.push({ key: pull.url, title: pull.title, repository: pull.repository, merged: pull, status: "merged", says: "", at: pull.merged });
  }
  return items.sort((a, b) => b.at - a.at);
}

/** What the main companion handed out and is not over, what waits for the user first. */
export const mainWork = (items: Item[]) => items.filter((i) => i.task?.main && !isOver(i)).sort((a, b) => Number(waitsForUser(b)) - Number(waitsForUser(a)));

/** The task of the main companion that a call in its conversation handed out. */
export const handedOut = (items: Item[], title: string) => items.find((i) => i.task?.main && i.title === title);

const count = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** What the main companion says about itself in a few words. */
export function mainStatus(mine: Item[], tab?: { status: string | null; busy: boolean }): { text: string; attention: boolean } {
  const asks = mine.filter((i) => i.status === "question").length;
  const reports = mine.filter(waitsForUser).length;
  if (tab?.status === "asking") return { text: "Waits for your answer", attention: true };
  if (asks) return { text: `${count(asks, "question")} for you`, attention: true };
  if (reports) return { text: `${count(reports, "report")} ready`, attention: true };
  return { text: mine.length ? `${count(mine.length, "task")} running` : tab?.busy ? "Working" : "Ready to talk", attention: false };
}

const sameRepo = (a?: string | null, b?: string | null) => !!a && !!b && a.toLowerCase() === b.toLowerCase();

/** Whether a piece of work belongs to a project: by its repository, or by its folder outside GitHub. */
export const belongs = (i: Item, place: Place) => sameRepo(i.repository, place.repo) || (!!i.task?.folder && sameFolder(i.task.folder, place.path)) || sameFolder(i.repository, place.path);

export const issueBelongs = (i: WorkIssue, place: Place) => sameRepo(i.repo, place.repo);

export type PullFilter = "open" | "needs" | "autopilot" | "merged";

export function pullsFor(items: Item[], filter: PullFilter): Item[] {
  const pulls = items.filter((i) => i.pull || i.merged);
  if (filter === "merged") return pulls.filter((i) => i.status === "merged");
  const open = pulls.filter((i) => i.pull);
  if (filter === "needs") return open.filter(waitsForUser);
  return filter === "autopilot" ? open.filter(isAutopilot) : open;
}

/** The labels shellrunner acts on. */
export const START = "start";
export const AUTOPILOT = "autopilot";

export const isArmed = (i: WorkIssue) => i.labels.includes(START);

/** What an issue is about: its labels without those that steer how it is worked on. */
export const areasOf = (i: WorkIssue) => i.labels.filter((l) => l !== START && l !== AUTOPILOT && !/^(model|effort):/.test(l));

/** The task or pull request that works on an issue right now. */
export const workOn = (i: WorkIssue, items: Item[]) => items.find((w) => !isOver(w) && (sameRepo(w.repository, i.repo) && !!w.task?.issues.includes(i.number) || (!!i.pr && pullUrl(w) === i.pr.url)));

export type IssueFilter = "all" | "armed" | "running" | "backlog";

export function issuesFor(issues: WorkIssue[], items: Item[], filter: IssueFilter): WorkIssue[] {
  if (filter === "armed") return issues.filter((i) => isArmed(i));
  if (filter === "running") return issues.filter((i) => workOn(i, items));
  return filter === "backlog" ? issues.filter((i) => !isArmed(i)) : issues;
}

/** The chat that answers for a piece of work: the one used last in its project, and the main companion for what belongs to none. */
export const ownerOf = (companions: Companion[], repository: string, folder?: string) =>
  !repository ? companions.find((c) => c.main) : companions.filter((c) => !c.main && !!c.project && (sameRepo(c.repo, repository) || (!!folder && sameFolder(c.project, folder)) || sameFolder(c.project, repository))).sort((a, b) => b.used - a.used)[0];

const AWAY = 30 * 60;

export interface Visit {
  /** When the window was last in use, in seconds. */
  active: number;
  /** When the visit before this one ended. */
  left: number;
}

/** A visit ends once the window was not in use for half an hour. */
export const visited = (visit: Visit | null, now: number): Visit => ({ active: now, left: !visit ? now : now - visit.active > AWAY ? visit.active : visit.left });

const HAPPENED: Partial<Record<Status, string>> = { question: "Asks", look: "Ready for look", report: "Report", fix: "Needs a fix", blocked: "Review stopped", merge: "Ready to merge", merged: "Merged", done: "Done", stopped: "Stopped", merging: "Merges by itself" };

/** What came to an end or needs the user since they left. */
export const happenedSince = (items: Item[], left: number) => items.filter((i) => i.at > left && HAPPENED[i.status]).map((item) => ({ item, what: HAPPENED[item.status]! }));

/** How a message says what it is about, and how that is read back. */
export const withTopic = (topic: string, text: string) => `[About ${topic}]\n\n${text}`;

export function topicOf(text: string): { topic: string; rest: string } | null {
  const found = text.match(/^\[About ([^\]\n]+)\]\r?\n\s*/);
  return found ? { topic: found[1].replace(/ https:\/\/\S+$/, ""), rest: text.slice(found[0].length) } : null;
}

const plain = (s: string) => s.replace(/[[\]\s]+/g, " ").trim();

/** One line that names a piece of work for the agent that reads it. */
export function topic(i: Item): string {
  const number = pullNumber(i);
  const url = pullUrl(i);
  return [plain(`${i.repository && shortName(i.repository)}${number ? ` #${number}` : i.task && !i.task.computer ? ` task ${i.task.key}` : ""} ${i.title}`), url].filter(Boolean).join(" ");
}

export const issueTopic = (i: WorkIssue) => `${plain(`${shortName(i.repo)} #${i.number} ${i.title}`)} ${i.url}`;

/** How long something took, like "1m 20s". */
export function took(seconds: number | null): string {
  if (seconds === null) return "";
  const s = Math.round(seconds);
  return s < 60 ? `${s}s` : s < 3600 ? `${Math.floor(s / 60)}m ${s % 60}s` : `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m`;
}
