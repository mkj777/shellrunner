import assert from "node:assert/strict";
import { test } from "node:test";
import { loadPlace, savePlace } from "../src/infra/preferences.ts";

test("a sidebar hidden before the update is forgotten, everything else is kept", () => {
  const stored = new Map();
  globalThis.localStorage = { getItem: (k) => stored.get(k) ?? null, setItem: (k, v) => stored.set(k, v) };
  const kept = { sidebarWidth: 320, active: "w1", focused: { w1: "n1" }, collapsed: ["self"] };
  localStorage.setItem("shellrunner.ui.v1", JSON.stringify({ sidebarHidden: true, ...kept }));
  assert.deepEqual(loadPlace(), kept);
  savePlace(loadPlace());
  assert.deepEqual(JSON.parse(stored.get("shellrunner.ui.v1")), kept);
});
