import assert from "node:assert/strict";
import { test } from "node:test";
import { boxes, hitAt } from "../src/domain/limits.ts";

test("every box of a limit stands for ten percent", () => {
  assert.deepEqual([0, 0.4, 3, 14, 15, 50, 88, 100, 120].map(boxes), [0, 1, 1, 1, 2, 5, 9, 10, 10]);
});

test("the moment a limit is used up names the day only when it is not today", () => {
  const today = new Date();
  today.setHours(23, 59, 0, 0);
  assert.deepEqual(hitAt(today / 1000), { day: "", time: "23:59" });
  assert.deepEqual(hitAt(new Date(2030, 0, 3, 7, 46) / 1000), { day: "Thu", time: "07:46" });
});
