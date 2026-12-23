import assert from "node:assert/strict";
import { test } from "node:test";
import { bestPick, effortFor, pickPlace, shortDate } from "../src/domain/models.ts";

const pick = (model, accounts, free, blocked = null) => ({ model, accounts, free, blocked });

test("the row names what can start now, then what runs here, then the first", () => {
  const blocked = pick("a", [], [], "Needs ChatGPT Plus");
  const full = pick("b", ["Work"], []);
  const free = pick("c", ["Personal", "Work"], ["Personal"]);
  assert.equal(bestPick([blocked, full, free]), free);
  assert.equal(bestPick([blocked, full]), full);
  assert.equal(bestPick([blocked]), blocked);
  assert.equal(bestPick([]), undefined);
  assert.deepEqual([blocked, full, free].map(pickPlace), ["Needs ChatGPT Plus", "Work – no room now", "Personal"]);
});

test("another model keeps the effort if it has it", () => {
  assert.equal(effortFor(["low", "medium", "high"], "high"), "high");
  assert.equal(effortFor(["low", "medium"], "max"), "medium");
  assert.equal(effortFor(["high"], "low"), "high");
  assert.equal(effortFor([], "low"), "");
});

test("dates are short", () => assert.equal(shortDate("2026-12-03"), "3 Dec 2026"));
