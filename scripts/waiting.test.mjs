import assert from "node:assert/strict";
import { test } from "node:test";
import { inSidebarOrder, needName, sections, shownOf, waitingFor } from "../src/domain/waiting.ts";

const ws = (id, extra = {}) => ({ id, name: id, parent: null, ...extra });
const task = (id, flow, extra = {}) => ws(id, { opened: true, flow, ...extra });
const need = (kind, since = 1) => ({ kind, text: "", since });
const pr = (number, extra = {}) => ({ number, url: `u${number}`, title: `Work ${number}`, project: "o/app", draft: true, needs: need("look"), ...extra });
const shape = (list) => list.map((f) => (f.opened.length ? [f.ws.id, shape(f.opened)] : f.ws.id));
const named = (list) => sections(list).map((s) => [s.name, shape(s.list)]);
const waiting = (workspaces, list = [], calls = []) => waitingFor({ workspaces, calls, mine: { list, at: 1, error: null } });

test("tasks stand by where they go, also those a session started, and helpers stay under their session", () => {
  const list = [task("later", "review", { parent: "own" }), ws("own", { opened: false, startedBy: "Lead" }), task("alone", "auto", { parent: "own" }), ws("helper", { opened: true, parent: "own" }), ws("old", { desktop: true })];
  assert.deepEqual(named(list), [["Workspaces", [["own", ["helper"]]]], ["Later for you", ["later"]], ["Tasks", ["old"]], ["Autopilot", ["alone"]]]);
  assert.deepEqual(named([ws("own")]), [["Workspaces", ["own"]]]);
});

test("one that needs the user comes up with what it opened, also from autopilot, and stands nowhere else", () => {
  const list = [task("stuck", "auto", { needs: need("fix") }), ws("below", { opened: true, parent: "stuck" }), task("alone", "auto")];
  assert.deepEqual(named(list), [["Autopilot", ["alone"]]]);
  assert.deepEqual(waiting(list).map((w) => [w.name, shape([w.family])]), [["stuck", [["stuck", ["below"]]]]]);
});

test("a workspace of the user keeps its place while its draft waits", () => {
  const own = ws("own", { needs: need("look"), pullRequest: pr(7) });
  assert.deepEqual(named([own]), [["Workspaces", ["own"]]]);
  const [entry] = waiting([own], [pr(7)]);
  assert.equal(entry.family, undefined);
  assert.equal(entry.ws.id, "own");
});

test("every pull request waits once, whichever computer has its agent, and one that is worked on does not", () => {
  const working = task("working", "review", { pullRequest: pr(8) });
  const there = task("there", "review", { peer: "mac", needs: need("look"), pullRequest: pr(9) });
  const list = [pr(8), pr(9), pr(10), pr(11, { needs: null })];
  assert.deepEqual(waiting([working, there], list).map((w) => w.name), ["there", "Work 10"]);
});

test("what stops an agent comes before what is finished, and the latest first", () => {
  const list = [task("old", "review", { needs: need("look", 1) }), task("new", "review", { needs: need("merge", 9) }), task("asks", "auto", { needs: need("question", 2) }), task("fix", "auto", { needs: need("fix", 5) })];
  assert.deepEqual(waiting(list).map((w) => w.name), ["fix", "asks", "new", "old"]);
});

test("a held call of a detached terminal waits too, one with a workspace only there", () => {
  const calls = [{ id: "c1", tab: "t1", workspace: "", tool: "Bash", at: 3 }, { id: "c2", tab: "t2", workspace: "own", tool: "Edit", at: 4 }];
  assert.deepEqual(waiting([ws("own", { needs: need("call") })], [], calls).map((w) => w.key), ["c1", "own"]);
});

test("many fold away, but never a single one", () => {
  const list = Array.from({ length: 12 }, (_, i) => ({ key: `${i}` }));
  assert.equal(shownOf(list, false).length, 8);
  assert.equal(shownOf(list.slice(0, 9), false).length, 9);
  assert.equal(shownOf(list, true).length, 12);
});

test("a need says why, if there is a reason", () => {
  assert.equal(needName({ kind: "question", text: "Red or blue?" }), "Has a question for you: Red or blue?");
  assert.equal(needName(need("look")), "Its draft is ready for your look");
});

test("a host of an earlier version has nothing that waits", () => {
  assert.deepEqual(waitingFor({ workspaces: [ws("own")] }), []);
});

test("no pull request of a terminal here counts as one without an agent", () => {
  const two = ws("two", { pullRequest: pr(7), pullRequestUrls: ["u7", "u8"] });
  assert.deepEqual(waiting([two], [pr(7), pr(8)]), []);
});

test("pinned ones stand first in their section, and the shortcuts number the rows as they stand", () => {
  const list = [ws("own"), task("a", "review", { parent: "own" }), task("b", "review", { pinned: true }), ws("there", { peer: "mac" }), task("asks", "auto", { needs: need("question") })];
  assert.deepEqual(named(list.slice(0, 3)), [["Workspaces", ["own"]], ["Later for you", ["b", "a"]]]);
  assert.deepEqual(inSidebarOrder({ workspaces: list, peers: [{ id: "mac" }] }).map((w) => w.id), ["asks", "own", "b", "a", "there"]);
});
