import assert from "node:assert/strict";
import { test } from "node:test";
import { limitPercent } from "../src/domain/limits.ts";

test("the last percentage survives until its own reset, independently of login status", () => {
  const reset = "2026-12-31T12:00:00Z";
  const at = Date.parse(reset);
  assert.equal(limitPercent(64.6, reset, at - 1), 65);
  assert.equal(limitPercent(64.6, reset, at), 0);
  assert.equal(limitPercent(19, null, at), 19);
  assert.equal(limitPercent(null, reset, at), null);
  assert.equal(limitPercent(NaN, null, at), null);
});
