import assert from "node:assert/strict";
import { test } from "node:test";
import { asksAgain, restartSteps, quitQuestion, restartEverythingText } from "../src/domain/lifecycle.ts";

const info = (terminals, working, agents = []) => ({ terminals, working, agents });

test("quit asks only when a terminal process runs or an agent works", () => {
  assert.equal(quitQuestion(info(0, 0)), null);
  assert.equal(quitQuestion(info(0, 0, ["idle one", "sleeping one"])), null);
  assert.equal(quitQuestion(info(3, 0)), "3 terminals end.");
  assert.equal(quitQuestion(info(0, 1)), "1 agent is interrupted.");
  assert.equal(quitQuestion(info(1, 2)), "1 terminal ends. 2 agents are interrupted.");
});

test("terminals that do not answer may still run, so quitting asks", () => {
  assert.equal(quitQuestion({ ...info(0, 0), stuck: true }), "Your terminals end.");
  assert.equal(restartEverythingText({ ...info(0, 0), stuck: true }), "Your terminals end.");
});

test("restart everything says what ends and how many agents go on", () => {
  assert.equal(restartEverythingText(null), "Your terminals end.");
  assert.equal(restartEverythingText(info(0, 0)), "No terminal ends.");
  assert.equal(restartEverythingText(info(2, 0, ["a", "b"])), "2 terminals end. 2 agents continue their sessions.");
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
