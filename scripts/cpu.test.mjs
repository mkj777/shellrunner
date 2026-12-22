import assert from "node:assert/strict";
import { test } from "node:test";
import { threadChoices } from "../src/domain/cpu.ts";

test("the thread choices are eighths, never all threads, and keep what is set", () => {
  assert.deepEqual(threadChoices(16, 12), [2, 4, 6, 8, 10, 12, 14]);
  assert.deepEqual(threadChoices(16, 5), [2, 4, 5, 6, 8, 10, 12, 14]);
  assert.deepEqual(threadChoices(4, null), [1, 2, 3]);
  assert.deepEqual(threadChoices(1, 1), [1]);
});
