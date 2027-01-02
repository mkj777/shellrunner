import { happenedSince, itemsOf, pullUrl, visited, type IssueFilter, type Item, type PullDetails, type PullFilter, type Visit, type Work, type WorkIssue } from "../domain/work";
import { call } from "../infra/host";
import { changed, changedSoon } from "./store";

const KEY = "shellrunner.work.v1";

interface Saved {
  visit: Visit | null;
  /** The commit of each pull request the user last looked at. */
  seen: Record<string, string>;
}

function load(): Saved {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "null");
    return { visit: saved?.visit ?? null, seen: saved?.seen ?? {} };
  } catch {
    return { visit: null, seen: {} };
  }
}

export const work = {
  ...load(),
  state: null as Work | null,
  /** Tasks and pull requests as they are shown, made once for each list of the host. */
  items: [] as Item[],
  scope: "project" as "project" | "all",
  pulls: "open" as PullFilter,
  issues: "all" as IssueFilter,
  /** The piece of work in the inspector. */
  open: "",
  /** Whether its form for a change is shown. */
  asks: false,
  /** Whether the list of what happened since the last visit is shown. */
  since: false,
  /** The repository an issue is being written for. */
  writes: "",
  details: {} as Record<string, { now?: PullDetails; error?: string; at: number }>,
  /** What is being done right now, by piece of work. */
  busy: {} as Record<string, boolean>,
  /** What went wrong at a piece of work. */
  wrong: {} as Record<string, string>,
  toast: "",
};

const MOST_SEEN = 200;

const keep = () => {
  work.seen = Object.fromEntries(Object.entries(work.seen).slice(-MOST_SEEN));
  localStorage.setItem(KEY, JSON.stringify({ visit: work.visit, seen: work.seen }));
};

export function onWork(state: Work) {
  work.state = state;
  work.items = itemsOf(state);
  changedSoon();
}

let watching = false;

/** Keeps the list of the work current while it is shown. Without it the host asks nobody. */
export async function watchWork(on: boolean) {
  watching = on;
  if (!on) return void call("work.leave").catch(() => {});
  try {
    const state = await call<Work>("work.get");
    if (watching) onWork(state);
  } catch {
    /* An earlier host has no such list. */
  }
}

/** Notes that the window is in use, so that the next visit can tell what happened in between. */
export function noteVisit() {
  work.visit = visited(work.visit, Date.now() / 1000);
  keep();
}

export const happened = () => happenedSince(work.items, work.visit?.left ?? Date.now() / 1000);

export const itemAt = (key: string) => work.items.find((i) => i.key === key || pullUrl(i) === key);

let toasts: ReturnType<typeof setTimeout> | undefined;
export function toast(text: string) {
  clearTimeout(toasts);
  work.toast = text;
  toasts = setTimeout(() => {
    work.toast = "";
    changed();
  }, Math.min(9000, 2200 + text.length * 45));
  changed();
}

export function setWork(what: Partial<Pick<typeof work, "scope" | "pulls" | "issues" | "since" | "writes" | "asks">>) {
  Object.assign(work, what);
  changed();
}

const FRESH = 60_000;

/** Asks GitHub what a pull request looks like, unless that was just done for the same commit. */
export async function lookAt(i: Item, again = false) {
  const pull = i.pull;
  if (!pull) return;
  const known = work.details[pull.url];
  const same = known?.now?.head === pull.head;
  if (known && !again && Date.now() - known.at < FRESH && (same || known.error || !known.now)) return;
  work.details[pull.url] = { now: known?.now, at: Date.now() };
  try {
    const now = await call<PullDetails>("work.look", { repository: pull.repository, number: pull.number });
    work.details[pull.url] = { now, at: Date.now() };
  } catch (e) {
    work.details[pull.url] = { now: known?.now, error: String(e), at: Date.now() };
  }
  changed();
}

/** Notes the commit that is on the screen as the one the user has seen. */
export function saw(url: string, head: string) {
  if (!head || work.seen[url] === head) return;
  delete work.seen[url];
  work.seen[url] = head;
  keep();
}

export function inspect(key: string, asks = false) {
  work.open = key;
  work.asks = asks;
  work.since = false;
  if (key) delete work.wrong[key];
  changed();
}

/** Does something about a piece of work. What goes wrong stays at it, and nothing is done twice at once. */
async function act<T>(key: string, method: string, params: Record<string, unknown>, done: (said: T) => string) {
  if (work.busy[key]) return false;
  work.busy[key] = true;
  delete work.wrong[key];
  changed();
  try {
    toast(done(await call<T>(method, params)));
    if (work.open === key) inspect("");
    return true;
  } catch (e) {
    work.wrong[key] = String(e).replace(/^Error: /, "");
    return false;
  } finally {
    delete work.busy[key];
    changed();
  }
}

/** The user finds it good as they saw it: their last look counts, else what the list shows. */
export async function approve(i: Item) {
  const { pull, task } = i;
  if (!pull) return task && act<string>(i.key, "work.done", { task: task.key }, () => "Marked the report as done");
  const head = work.seen[pull.url] ?? pull.head;
  const good = await act<{ merges: boolean }>(i.key, "work.approve", { url: pull.url, head }, ({ merges }) =>
    merges ? `PR #${pull.number} is ready and merges by itself once its checks and review are done` : `PR #${pull.number} is ready for review. This repository has no label auto-merge, so you merge it yourself.`,
  );
  if (!good) lookAt(i, true);
}

const target = (i: Item) => (i.task ? { task: i.task.key, url: pullUrl(i) ?? undefined } : { url: pullUrl(i) });

export const answer = (i: Item, text: string) => act<string>(i.key, "work.answer", { ...target(i), text }, () => `Sent “${text.length > 40 ? `${text.slice(0, 40)}…` : text}” to its agent`);

export const askChange = (i: Item, text: string) => act<string>(i.key, "work.change", { ...target(i), text }, (said) => said);

const issueKey = (i: WorkIssue) => `${i.repo}#${i.number}`;
export const issueState = (i: WorkIssue) => ({ busy: !!work.busy[issueKey(i)], wrong: work.wrong[issueKey(i)] });

/** Sets or takes off a label; the list shows it at once. */
export async function toggleLabel(i: WorkIssue, label: string) {
  const on = !i.labels.includes(label);
  const ok = await act(issueKey(i), "work.label", { repository: i.repo, number: i.number, label, on }, () => (on ? `#${i.number} has the label ${label}` : `#${i.number} lost the label ${label}`));
  if (ok) i.labels = on ? [...i.labels, label] : i.labels.filter((l) => l !== label);
  changed();
}

export async function writeIssue(repository: string, issue: { title: string; body: string; start: boolean; autopilot: boolean }) {
  const ok = await act<{ number: number }>(repository, "work.issue", { repository, ...issue }, ({ number }) => `Created issue #${number}`);
  if (ok) setWork({ writes: "" });
}
