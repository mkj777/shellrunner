import assert from "node:assert/strict";
import { test } from "node:test";
import { ago, boxes, hitAt, since } from "../src/domain/limits.ts";

test("every box of a limit stands for ten percent", () => {
  assert.deepEqual([0, 0.4, 3, 14, 15, 50, 88, 100, 120].map(boxes), [0, 1, 1, 1, 2, 5, 9, 10, 10]);
});

test("the moment a limit is used up names the day only when it is not today", () => {
  const today = new Date();
  today.setHours(23, 59, 0, 0);
  assert.deepEqual(hitAt(today / 1000), { day: "", time: "23:59" });
  assert.deepEqual(hitAt(new Date(2030, 0, 3, 7, 46) / 1000), { day: "Thu", time: "07:46" });
});

test("the age of the values is as short as it gets", () => {
  const before = (minutes) => Date.now() - minutes * 60_000 - 1000;
  assert.deepEqual([0, 1, 25, 59, 60, 200, 2879, 2880].map((m) => since(before(m))), ["", "1 min", "25 min", "59 min", "1 h", "3 h", "47 h", "2 d"]);
  assert.deepEqual([ago(before(0)), ago(before(25)), ago(null)], ["just now", "25 min ago", ""]);
});
