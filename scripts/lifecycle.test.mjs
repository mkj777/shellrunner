import assert from "node:assert/strict";
import { test } from "node:test";
import { keeperCompatible, quitQuestion, restartEverythingText } from "../src/domain/lifecycle.ts";

const info = (terminals, working, agents = []) => ({ terminals, working, agents });

test("quit asks only when a terminal process runs or an agent works", () => {
  assert.equal(quitQuestion(info(0, 0)), null);
  assert.equal(quitQuestion(info(0, 0, ["idle one", "sleeping one"])), null);
  assert.match(quitQuestion(info(3, 0)), /^3 terminals end\./);
  assert.match(quitQuestion(info(0, 1)), /^1 agent is working\./);
  assert.match(quitQuestion(info(1, 2)), /^1 terminal ends, 2 agents are working\./);
});

test("restart everything names what ends and which agents resume", () => {
  assert.equal(restartEverythingText(info(0, 0)), "No terminal ends.");
  assert.equal(restartEverythingText(info(2, 0, ["a", "b"])), "2 terminals end. Agents that were open are resumed: a, b.");
});

test("the keeper is compatible only with an announced, equal protocol", () => {
  assert.equal(keeperCompatible(1, 1), true);
  assert.equal(keeperCompatible(1, 2), false);
  assert.equal(keeperCompatible(1, undefined), false);
  assert.equal(keeperCompatible(undefined, 1), false);
});
