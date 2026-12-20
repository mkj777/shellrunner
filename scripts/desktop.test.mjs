import assert from "node:assert/strict";
import { test } from "node:test";
import { desktopLine } from "../src/domain/desktop.ts";

test("only a desktop app that has not joined and is not about to join needs a session to stand in", () => {
  const stands = (state) => desktopLine(state).stands;
  assert.deepEqual(["absent", "off", "disconnected", "failing"].map(stands), [true, true, true, true]);
  assert.deepEqual([null, "waiting", "connected"].map(stands), [false, false, false]);
});

test("the desktop app is connected only once it said so", () => {
  assert.equal(desktopLine("connected").connected, true);
  assert.equal(desktopLine("waiting").connected, false);
  assert.match(desktopLine("waiting").text, /loaded it/);
});
