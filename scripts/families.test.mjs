import assert from "node:assert/strict";
import { test } from "node:test";
import { checksName, closingWith, families, indent, numberWidth, openedName, othersOf, pullRequestLook, pullRequestName, turnName } from "../src/domain/families.ts";
import { agentsIn, shownAgents } from "../src/domain/layout.ts";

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

test("there is room for the longest number of a pull request, and for four digits before the first", () => {
  const pr = (number) => ({ pullRequest: { number, url: "", draft: true } });
  assert.equal(numberWidth([]), 4);
  assert.equal(numberWidth([ws("lead"), ws("one", "lead", pr(8))]), 4);
  assert.equal(numberWidth([ws("one", "lead", pr(8)), ws("two", "lead", pr(12041)), ws("three", "lead", { pullRequest: null })]), 5);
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

test("a pull request is named with what the user can do with it", () => {
  assert.equal(pullRequestName({ number: 126, url: "", draft: false }), "Pull request #126, ready for review");
  assert.equal(pullRequestName({ number: 126, url: "", draft: true }), "Pull request #126, draft");
  assert.equal(pullRequestName({ number: 126, url: "", draft: false, over: "merged", stays: "it is working" }), "Pull request #126, merged. Agent stays: it is working");
  assert.equal(pullRequestName({ number: 126, url: "", draft: false, over: "closed" }), "Pull request #126, closed without a merge");
});

test("the checks of a pull request are named, and nothing without any or once it is over", () => {
  const pr = (extra) => ({ number: 7, url: "", draft: false, ...extra });
  assert.equal(checksName(pr({})), "");
  assert.equal(checksName(pr({ checks: { state: "running" } })), "Checks or review running");
  assert.equal(checksName(pr({ checks: { state: "passed" } })), "All checks passed");
  assert.equal(checksName(pr({ draft: true, checks: { state: "passed" } })), "Checks passed. A draft has no review yet.");
  assert.equal(checksName(pr({ checks: { state: "failed", failed: ["lint", "e2e"] } })), "Failed: lint, e2e");
  assert.equal(checksName(pr({ draft: true, checks: { state: "failed", failed: ["lint"] } })), "Failed: lint");
  assert.equal(checksName(pr({ cancelled: ["ios"] })), "Cancelled: ios");
  assert.equal(checksName(pr({ over: "merged", checks: { state: "passed" } })), "");
});

test("a pull request with a conflict says which one is merged before it and why", () => {
  const pr = (files, extra) => ({ number: 7, url: "", draft: false, waitsFor: { number: 5, url: "", files }, ...extra });
  assert.equal(turnName(pr(["src/menu.ts"])), "Merge conflict, solved after #5 is merged. Both change src/menu.ts");
  assert.match(turnName(pr(["a.ts", "b.ts", "c.ts"])), /Both change a\.ts and 2 more$/);
  assert.equal(turnName(pr(["a.ts"], { over: "merged" })), "");
  assert.equal(turnName({ number: 7, url: "", draft: false }), "");
});

test("the sign of a pull request is colored by its checks, and a draft with a failed one stays gray", () => {
  const look = (extra) => pullRequestLook({ number: 7, url: "", draft: false, ...extra });
  const [running, passed, failed] = ["running", "passed", "failed"].map((state) => ({ checks: { state } }));
  assert.deepEqual([{}, passed, running, failed].map(look), ["ready", "ready", "running", "failed"]);
  assert.deepEqual([{}, passed, running, failed].map((c) => look({ draft: true, ...c })), ["draft", "draft", "running", "draft"]);
  assert.deepEqual([look({ cancelled: ["ios"] }), look({ cancelled: ["ios"], draft: true })], ["cancelled", "draft"]);
  assert.deepEqual([look({ over: "merged", ...failed }), look({ over: "closed" })], ["merged", "closed"]);
});

const pane = (...tabs) => ({ type: "pane", id: "n", tabs, active: tabs[0] });
const accounts = [{ id: ".claude", name: "Personal", kind: "claude" }, { id: ".claude2", name: "Work", kind: "claude" }, { id: ".codex", name: "Codex", kind: "codex" }];
const group = (agent, account, open, working, waiting = 0) => ({ agent, account, open, working, waiting });

test("a workspace has a group for every agent and account, and says which work", () => {
  const root = { type: "split", a: pane("a", "b", "gone"), b: pane("c", "d", "e", "f") };
  const claude = (account, busy) => ({ agent: "claude", account, busy });
  const tabs = { a: claude(".claude", true), b: claude(".claude2", false), c: claude(".claude", false), d: claude(".claude2", false), e: { agent: "codex", account: ".codex", busy: true }, f: { agent: null, account: ".claude", busy: false } };
  assert.deepEqual(agentsIn(root, tabs, accounts), [group("claude", "Personal", 2, 1), group("claude", "Work", 2, 0), group("codex", "Codex", 1, 1)]);
  assert.deepEqual(agentsIn(pane("f", "gone"), tabs, accounts), []);
});

test("the account a terminal was opened with says nothing about an agent of another provider", () => {
  const tabs = { a: { agent: "codex", account: ".claude", busy: false }, b: { agent: "codex", account: ".claude2", busy: true } };
  assert.deepEqual(agentsIn(pane("a", "b"), tabs, accounts), [group("codex", "", 2, 1)]);
});

test("a terminal that works without an agent is named too", () => {
  assert.deepEqual(agentsIn(pane("a"), { a: { agent: null, account: ".claude", busy: true } }, accounts), [group(null, "", 1, 1)]);
});

test("the agent that waits for the user is known, also by the question of its task", () => {
  const tabs = { a: { agent: "claude", account: ".claude", waiting: true }, b: { agent: "claude", account: ".claude2", asks: true }, c: { agent: "codex", account: ".codex" }, d: { agent: null, account: ".claude", waiting: true } };
  assert.deepEqual(agentsIn(pane("a", "b", "c", "d"), tabs, accounts).map((g) => g.waiting), [1, 1, 0, 1]);
});

test("where not all agents fit, those that wait stay before the working ones", () => {
  const [a, b, c] = [group("claude", "Personal", 1, 0), group("claude", "Work", 1, 0), group("codex", "", 1, 1)];
  assert.deepEqual(shownAgents([a, b, c], 3), { shown: [a, b, c], more: [] });
  assert.deepEqual(shownAgents([a, b, c], 2), { shown: [c, a], more: [b] });
  const asking = group("claude", "Work", 1, 0, 1);
  assert.deepEqual(shownAgents([a, c, asking], 1), { shown: [asking], more: [c, a] });
});

test("the row of a task or subagent is called after its repository", () => {
  assert.equal(openedName({ name: "Fix the footer", repos: ["example/website"] }), "website");
  assert.equal(openedName({ name: "Read the logs", repos: [] }), "Read the logs");
  assert.equal(openedName({ name: "Old computer" }), "Old computer");
});
