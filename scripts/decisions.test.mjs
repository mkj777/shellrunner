import assert from "node:assert/strict";
import { test } from "node:test";
import { decisionsWarning, lostLines } from "./decisions.mjs";

const a = "- 2026-12-01 A decision about holding prompts.";
const b = "- 2026-12-02 A decision about reviews.";
const c = "- 2026-12-03 A decision about merging.";
const base = [a, b, c].join("\n");

test("a kept line and an added line pass", () => {
  assert.deepEqual(lostLines(base, [a, b, c, "- 2026-12-04 New."].join("\n")), []);
  assert.deepEqual(lostLines(base, [a, "- 2026-12-04 New.", b, c].join("\r\n")), []);
});

test("a reworded line is missing", () => {
  assert.deepEqual(lostLines(base, [a, b.replace("reviews", "checks"), c].join("\n")), [b]);
});

test("a deleted line is missing, also after a hand-resolved conflict", () => {
  assert.deepEqual(lostLines(base, [a, c].join("\n")), [b]);
  assert.deepEqual(lostLines(base, [a].join("\n")), [b, c]);
});

test("a superseded line is kept when only the prefix was added", () => {
  const retired = b.replace("- ", "- [superseded 2026-12-19] ");
  assert.deepEqual(lostLines(base, [a, retired, c, "- 2026-12-19 Replaces the one on reviews."].join("\n")), []);
});

test("a superseded line is not kept when the text changed or the prefix is not after the dash", () => {
  const reworded = "- [superseded 2026-12-19] 2026-12-02 A decision about checks.";
  assert.deepEqual(lostLines(base, [a, reworded, c].join("\n")), [b]);
  assert.deepEqual(lostLines(base, [a, `[superseded 2026-12-19] ${b}`, c].join("\n")), [b]);
});

test("a line already superseded in the base stays as it is", () => {
  const retired = b.replace("- ", "- [superseded 2026-12-10] ");
  const before = [a, retired, c].join("\n");
  assert.deepEqual(lostLines(before, before), []);
  assert.deepEqual(lostLines(before, [a, b, c].join("\n")), [retired]);
});

test("a line that stood twice must still stand twice", () => {
  assert.deepEqual(lostLines([a, a].join("\n"), a), [a]);
  assert.deepEqual(lostLines([a, a].join("\n"), [a, a].join("\n")), []);
});

test("warns when code changed and decisions did not", () => {
  assert.equal(decisionsWarning(["src/App.tsx"]), true);
  assert.equal(decisionsWarning(["src-tauri/src/lib.rs", "docs/prd-4.md"]), true);
  assert.equal(decisionsWarning(["src/App.tsx", "docs/decisions.md"]), false);
  assert.equal(decisionsWarning(["docs/prd-4.md", ".github/workflows/ci.yml"]), false);
});
