import assert from "node:assert/strict";
import { test } from "node:test";
import { bySession, closingWith, desktopSession, families, indent, numberWidth, otherRepos, othersOf, pullRequestLine, pullRequestName, underDesktop } from "../src/domain/families.ts";
import { agentsIn } from "../src/domain/layout.ts";

const ws = (id, parent, extra = {}) => ({ id, name: "same", parent, ...extra });
const shape = (list) => list.map((f) => (f.opened.length ? [f.ws.id, shape(f.opened)] : f.ws.id));

test("opened agents stand under their session, also over several levels and with equal names", () => {
  assert.deepEqual(shape(families([ws("own"), ws("lead", null), ws("one", "lead"), ws("deep", "one"), ws("two", "lead"), ws("last")])), ["own", ["lead", [["one", ["deep"]], "two"]], "last"]);
});

test("an agent whose session is closed or not listed stands on its own", () => {
  assert.deepEqual(shape(families([ws("own"), ws("one", "gone"), ws("deep", "one")])), ["own", ["one", ["deep"]]]);
});

const busy = { busy: true };
const two = [ws("lead", null, busy), ws("one", "lead"), ws("deep", "one", busy), ws("two", "lead"), ws("own"), ws("its", "own", busy)];

test("a workspace closes with its subagents over all levels, and with no others", () => {
  assert.deepEqual(closingWith(two, "lead"), { subagents: 3, working: 1, itself: true });
  assert.deepEqual(closingWith(two, "one"), { subagents: 1, working: 1, itself: false });
  assert.deepEqual(closingWith(two, "own"), { subagents: 1, working: 1, itself: false });
  assert.deepEqual(closingWith(two, "two"), { subagents: 0, working: 0, itself: false });
  assert.deepEqual(closingWith(two, "gone"), { subagents: 0, working: 0, itself: false });
});

test("closing the others takes no session along that the one left or a pinned one stands under", () => {
  const others = (list, id) => othersOf(list, id).map((w) => w.id);
  assert.deepEqual(others(two, "deep"), ["two", "own"]);
  assert.deepEqual(others(two, "own"), ["lead", "its"]);
  assert.deepEqual(others([ws("lead"), ws("one", "lead", { pinned: true }), ws("own")], "own"), []);
});

test("only repositories the session is not in are named", () => {
  const lead = ws("lead", null, { repos: ["max/app"] });
  assert.equal(otherRepos(ws("one", "lead", { repos: ["max/app"] }), lead), "");
  assert.equal(otherRepos(ws("one", "lead", { repos: ["max/app", "max/site"] }), lead), "site");
  assert.equal(otherRepos(ws("one", "lead"), ws("lead")), "");
});

test("there is room for the longest number of a pull request, and for three digits before the first", () => {
  const pr = (number) => ({ pullRequest: { number, url: "", draft: true } });
  assert.equal(numberWidth([]), 3);
  assert.equal(numberWidth([ws("lead"), ws("one", "lead", pr(8))]), 3);
  assert.equal(numberWidth([ws("one", "lead", pr(8)), ws("two", "lead", pr(1204)), ws("three", "lead", { pullRequest: null })]), 4);
});

test("every level stands further in than the one above, and names keep room on a narrow sidebar", () => {
  for (const narrow of [false, true]) {
    const levels = Array.from({ length: 8 }, (_, i) => indent(i + 1, narrow));
    assert.equal(levels[0], 0);
    levels.slice(1).forEach((at, i) => assert.ok(at > levels[i]));
  }
  assert.ok(indent(5, true) < indent(5, false));
  assert.ok(indent(6, true) <= 40);
});

test("a pull request stands beside its own repository, or beside the first line", () => {
  const pr = { number: 7, url: "https://github.com/Max/Site/pull/7", draft: true };
  assert.equal(pullRequestLine(["max/app", "max/site"], pr), 1);
  assert.equal(pullRequestLine(["max/app", "max/site-old"], pr), 0);
  assert.equal(pullRequestLine([], pr), 0);
});

test("what the Claude desktop app started stands apart, with what those agents opened", () => {
  const { own, desktop } = bySession([ws("own"), ws("one", "own"), ws("task", null, { desktop: true }), ws("deep", "task"), ws("other", null, { desktop: true })]);
  assert.deepEqual(shape(own), [["own", ["one"]]]);
  assert.deepEqual(shape(desktop), [["task", ["deep"]], "other"]);
  assert.deepEqual(bySession([ws("own")]).desktop, []);
});

test("only what the Claude desktop app started, directly or further down, is under its session", () => {
  const list = [ws("own"), ws("one", "own"), ws("task", null, { desktop: true }), ws("deep", "task")];
  assert.deepEqual(list.map((w) => underDesktop(list, w.id)), [false, false, true, true]);
});

test("a pull request is named with what the user can do with it", () => {
  assert.equal(pullRequestName({ number: 126, url: "", draft: false }), "Pull request #126, ready for review");
  assert.equal(pullRequestName({ number: 126, url: "", draft: true }), "Pull request #126, draft");
  assert.equal(pullRequestName({ number: 126, url: "", draft: false, over: "merged", stays: "it is working" }), "Pull request #126, merged. Agent stays: it is working");
  assert.equal(pullRequestName({ number: 126, url: "", draft: false, over: "closed" }), "Pull request #126, closed without a merge");
});

test("each computer has one desktop session, without a repository of its own", () => {
  assert.notEqual(desktopSession().id, desktopSession("mac").id);
  assert.equal(otherRepos(ws("task", null, { repos: ["max/app"] }), desktopSession()), "app");
});

test("a workspace names the agents in it, each once", () => {
  const pane = (...tabs) => ({ type: "pane", id: "n", tabs, active: tabs[0] });
  const root = { type: "split", a: pane("a", "b", "gone"), b: pane("c", "d", "e") };
  const tabs = { a: { agent: "claude" }, b: { agent: "antigravity" }, c: { agent: null }, d: { agent: "codex" }, e: { agent: "antigravity" } };
  assert.deepEqual(agentsIn(root, tabs), ["claude", "antigravity", "codex"]);
  assert.deepEqual(agentsIn(pane("c", "gone"), tabs), []);
});
