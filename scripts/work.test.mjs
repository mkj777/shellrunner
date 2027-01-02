import assert from "node:assert/strict";
import { test } from "node:test";
import { belongs, happenedSince, issuesFor, itemsOf, labelOf, mainStatus, mainWork, ownerOf, pullsFor, topic, topicOf, took, visited, waitsForUser, withTopic } from "../src/domain/work.ts";

const url = (n, repo = "me/app") => `https://github.com/${repo}/pull/${n}`;
const task = (key, state, more = {}) => ({ key, title: `Task ${key}`, repository: "me/app", state, issues: [], waits: false, autopilot: false, changed: 10, ...more });
const pull = (n, status, more = {}) => ({ url: url(n), number: n, title: `Pull ${n}`, repository: "me/app", status, draft: true, autoMerge: false, head: "a", needs: null, at: null, updated: 5, ...more });
const list = (more = {}) => itemsOf({ tasks: [], pulls: [], merged: [], issues: [], login: null, at: null, error: null, ...more });
const merged = (n, at) => ({ url: url(n), number: n, title: `Pull ${n}`, repository: "me/app", merged: at, added: 1, removed: 0 });

test("a task and its pull request are one piece of work, which the pull request places", () => {
  const items = list({ tasks: [task("T1", "done", { link: url(1), waits: true, result: { summary: "Done." } })], pulls: [pull(1, "look"), pull(2, "merging")] });
  assert.deepEqual(items.map((i) => [i.key, i.status]), [["T1", "look"], [url(2), "merging"]]);
  assert.equal(items[0].says, "Done.");
  assert.deepEqual(items.map(waitsForUser), [true, false]);
});

test("a follow-up of a pull request does not show it twice", () => {
  const items = list({ tasks: [task("T2", "working", { link: url(1) }), task("T1", "done", { link: url(1), waits: true })], pulls: [pull(1, "look")] });
  assert.deepEqual(items.map((i) => [i.key, i.status, !!i.pull]), [["T2", "running", true], ["T1", "checking", false]]);
});

test("what a task needs says more than its pull request", () => {
  const ask = task("T1", "needs you", { question: { text: "Blue?" }, link: url(1) });
  const cases = [
    [ask, "question"],
    [task("T1", "done", { link: url(1), waits: true, due: true }), "running"],
    [task("T1", "done", { link: url(3) }), "merged"],
    [task("T1", "done", { unread: true }), "report"],
    [task("T1", "done"), "done"],
    [task("T1", "stopped"), "stopped"],
  ];
  for (const [t, status] of cases) assert.equal(list({ tasks: [t], pulls: [pull(1, "look")], merged: [merged(3, 20)] }).find((i) => i.key === "T1").status, status);
  assert.equal(list({ tasks: [ask] })[0].says, "Blue?");
});

test("work belongs to a project by its repository or its folder", () => {
  const [a] = list({ tasks: [task("T1", "working")] });
  const [b] = list({ tasks: [task("T2", "working", { repository: "C:\\code\\notes", folder: "C:\\code\\notes" })] });
  assert.ok(belongs(a, { path: "C:/code/app", repo: "Me/App" }));
  assert.ok(!belongs(a, { path: "C:/code/app", repo: null }));
  assert.ok(belongs(b, { path: "c:/code/notes", repo: null }));
  const who = (id, used, more) => ({ id, used, main: false, project: null, ...more });
  const all = [who("a", 1, { project: "C:/code/app", repo: "me/app" }), who("b", 2, { project: "C:/code/app", repo: "me/app" }), who("m", 9, { main: true, project: "C:/code/app", repo: "me/app" })];
  assert.equal(ownerOf(all, "me/app").id, "b");
  assert.equal(ownerOf(all, "me/other"), undefined);
  assert.equal(ownerOf(all, "").id, "m", "what belongs to no project is the main companion's");
});

test("the main companion says first what waits for the user", () => {
  const loose = (key, state, more) => task(key, state, { repository: "", main: true, ...more });
  const says = (tasks, tab) => mainStatus(mainWork(list({ tasks })), tab).text;
  const [runs, report, asks] = [loose("T1", "working"), loose("T2", "done", { unread: true }), loose("T3", "needs you")];
  assert.equal(says([task("T9", "working"), loose("T8", "done")]), "Ready to talk");
  assert.equal(says([runs]), "1 task running");
  assert.equal(says([runs, report, loose("T4", "done", { unread: true })]), "2 reports ready");
  assert.equal(says([runs, report, asks]), "1 question for you");
  assert.equal(says([asks], { status: "asking", busy: false }), "Waits for your answer");
  assert.equal(says([], { status: "working", busy: true }), "Working");
  assert.equal(mainWork(list({ tasks: [runs, asks] }))[0].key, "T3");
});

test("the filters keep what merges by itself apart from what needs the user", () => {
  const items = list({ pulls: [pull(1, "look"), pull(2, "merging", { autoMerge: true }), pull(4, "running")], merged: [merged(3, 1)] });
  const numbers = (f) => pullsFor(items, f).map((i) => i.pull?.number ?? i.merged.number);
  assert.deepEqual([numbers("open"), numbers("needs"), numbers("autopilot"), numbers("merged")], [[1, 2, 4], [1], [2], [3]]);
  assert.equal(labelOf(list({ tasks: [task("T1", "working", { autopilot: true })] })[0]), "Autopilot");
});

test("an issue runs while a task or an open pull request is about it", () => {
  const issue = (number, more = {}) => ({ repo: "me/app", number, labels: [], blockedBy: [], pr: null, ...more });
  const items = list({ tasks: [task("T1", "working", { issues: [1] }), task("T2", "done", { issues: [2] })], pulls: [pull(7, "look")] });
  const issues = [issue(1), issue(2, { labels: ["start"] }), issue(3, { pr: { number: 7, url: url(7) } })];
  const numbers = (f) => issuesFor(issues, items, f).map((i) => i.number);
  assert.deepEqual([numbers("running"), numbers("armed"), numbers("backlog")], [[1, 3], [2], [1, 3]]);
});

test("a visit ends after half an hour away, and only what came after counts", () => {
  const first = visited(null, 1000);
  assert.deepEqual(visited(first, 1600), { active: 1600, left: 1000 });
  const back = visited({ active: 1600, left: 1000 }, 1600 + 1801);
  assert.equal(back.left, 1600);
  const items = list({ tasks: [task("T1", "done", { changed: 1700, unread: true }), task("T2", "done", { changed: 1500 }), task("T3", "working", { changed: 1900 })], merged: [merged(3, 1800)] });
  assert.deepEqual(happenedSince(items, back.left).map((h) => h.what), ["Merged", "Report"]);
});

test("a message says what it is about and shows it apart from the text", () => {
  const [item] = list({ pulls: [pull(1, "look", { title: "Fix [menu]" })] });
  const text = withTopic(topic(item), "Why this way?");
  assert.equal(text, `[About app #1 Fix menu ${url(1)}]\n\nWhy this way?`);
  assert.deepEqual(topicOf(text), { topic: "app #1 Fix menu", rest: "Why this way?" });
  assert.equal(topicOf("[About time] we did this"), null);
});

test("how long a check took is short to read", () => {
  assert.deepEqual([took(null), took(4.4), took(80), took(3720)], ["", "4s", "1m 20s", "1h 2m"]);
});
