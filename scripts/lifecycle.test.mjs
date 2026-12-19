import assert from "node:assert/strict";
import { test } from "node:test";
import { asksAgain, keeperCompatible, restartSteps, quitQuestion, restartEverythingText } from "../src/domain/lifecycle.ts";

const info = (terminals, working, agents = []) => ({ terminals, working, agents });

test("quit asks only when a terminal process runs or an agent works", () => {
  assert.equal(quitQuestion(info(0, 0)), null);
  assert.equal(quitQuestion(info(0, 0, ["idle one", "sleeping one"])), null);
  assert.match(quitQuestion(info(3, 0)), /^3 terminals end\./);
  assert.match(quitQuestion(info(0, 1)), /^1 agent is working\./);
  assert.match(quitQuestion(info(1, 2)), /^1 terminal ends, 2 agents are working\./);
});

test("restart everything names what ends and which agents resume", () => {
  assert.match(restartEverythingText(null), /does not answer/);
  assert.equal(restartEverythingText(info(0, 0)), "No terminal ends.");
  assert.equal(restartEverythingText(info(2, 0, ["a", "b"])), "2 terminals end. Agents that were open are resumed: a, b.");
});

test("the keeper is compatible only with an announced, equal protocol", () => {
  assert.equal(keeperCompatible(1, 1), true);
  assert.equal(keeperCompatible(1, 2), false);
  assert.equal(keeperCompatible(1, undefined), false);
  assert.equal(keeperCompatible(undefined, 1), false);
});

test("a failed install on macOS leaves the background processes running", () => {
  assert.deepEqual(restartSteps(true, true), ["install", "end", "relaunch"]);
  assert.deepEqual(restartSteps(true, false), ["end", "install", "relaunch"]);
  assert.deepEqual(restartSteps(false, true), ["install", "relaunch"]);
});

test("the question returns only for the version that was put off", () => {
  assert.equal(asksAgain("0.7.0", "0.7.0"), true);
  assert.equal(asksAgain("0.7.0", "0.7.1"), false);
  assert.equal(asksAgain(null, "0.7.0"), false);
});
