import assert from "node:assert/strict";
import { test } from "node:test";
import { cut, groups, isOpen, MOST_ROWS, runsOn, toneOf } from "../src/domain/tasks.ts";

const task = (id, state, changed = 0, extra = {}) => ({ id, title: id, state, changed, model: "sonnet", effort: "medium", ...extra });

test("open tasks are ordered needs you, working, checking and the finished ones stand apart", () => {
  const { open, done } = groups([task("a", "checking", 5), task("b", "done", 9), task("c", "working", 1), task("d", "needs you", 0), task("e", "working", 3), task("f", "stopped", 4)]);
  assert.deepEqual(
    open.map((t) => t.id),
    ["d", "e", "c", "a"],
  );
  assert.deepEqual(
    done.map((t) => t.id),
    ["b", "f"],
  );
});

test("each state has one tone of the status dot", () => {
  assert.deepEqual(["needs you", "working", "checking", "done"].map((s) => toneOf(task("x", s))), ["unread", "busy", "off", "ok"]);
  assert.equal(isOpen(task("x", "done")), false);
  assert.equal(isOpen(task("x", "needs you")), true);
});

test("at most eight rows show, the rest is one line until it is unfolded", () => {
  const rows = Array.from({ length: 11 }, (_, i) => i);
  assert.deepEqual(cut(rows, false), { shown: rows.slice(0, MOST_ROWS), more: 3 });
  assert.deepEqual(cut(rows, true), { shown: rows, more: 0 });
  assert.deepEqual(cut(rows.slice(0, 8), false), { shown: rows.slice(0, 8), more: 0 });
});

test("the model and effort are told in words", () => {
  assert.equal(runsOn(task("x", "working")), "Sonnet, medium effort");
  assert.equal(runsOn(task("x", "working", 0, { model: "haiku", effort: null })), "Haiku, default effort");
});
