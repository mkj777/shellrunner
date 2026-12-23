import assert from "node:assert/strict";
import { test } from "node:test";
import { missingPowerShell, settingsWarnings } from "../src/domain/settings.ts";

const host = (change = {}) => ({ remote: { enabled: false, address: null, error: null }, members: [], sync: { auto: false, last: null, error: null, conflicts: [], skipped: [] }, ...change });
const setup = (change = {}) => ({ consented: true, missing: [], requirements: [], ...change });
const fine = { setup: setup(), desktop: { state: "connected" }, background: { host: {}, keeper: { pid: 1 } }, tailscale: { state: "ready" } };
const marked = (state, status) => Object.entries(settingsWarnings(state, { ...fine, ...status })).filter(([, on]) => on).map(([name]) => name);

test("nothing is marked while all is well or not answered yet", () => {
  assert.deepEqual(marked(host()), []);
  assert.deepEqual(marked(host(), { setup: null, desktop: null, background: null, tailscale: null }), []);
});

test("a stopped keeper or one of another version marks Advanced", () => {
  assert.deepEqual(marked(host(), { background: { host: {}, keeper: { error: "gone" } } }), ["advanced"]);
  assert.deepEqual(marked(host(), { background: { host: {}, keeper: null } }), ["advanced"]);
  assert.deepEqual(marked(host(), { background: { host: {}, keeper: { error: "The terminal keeper is of another version: quit" } } }), ["advanced"]);
  assert.deepEqual(marked(host(), { background: { error: "The terminal keeper is of another version: quit", host: {}, keeper: { pid: 1 } } }), []);
});

test("a missing PowerShell 7 marks General", () => {
  const requirements = [{ name: "PowerShell 7", found: false, install: "winget install it" }];
  assert.equal(missingPowerShell(setup({ requirements })), "winget install it");
  assert.deepEqual(marked(host(), { setup: setup({ requirements }) }), ["general"]);
  assert.deepEqual(marked(host(), { setup: setup({ requirements: [{ ...requirements[0], found: true }] }) }), []);
});

test("a missing setup, missing hooks and a failing desktop app mark the tab of accounts and agents", () => {
  assert.deepEqual(marked(host(), { setup: setup({ consented: false }) }), ["accounts"]);
  assert.deepEqual(marked(host(), { setup: setup({ missing: ["Work"] }) }), ["accounts"]);
  assert.deepEqual(marked(host(), { desktop: { state: "failing" } }), ["accounts"]);
  assert.deepEqual(marked(host(), { desktop: { state: "disconnected" } }), []);
});

test("errors of remote control, sync and members mark Devices", () => {
  const { sync } = host();
  assert.deepEqual(marked(host({ remote: { enabled: true, address: null, error: "in use" } })), ["devices"]);
  assert.deepEqual(marked(host({ sync: { ...sync, auto: true, error: "failed" } })), ["devices"]);
  assert.deepEqual(marked(host({ sync: { ...sync, error: "failed" } })), []);
  assert.deepEqual(marked(host({ sync: { ...sync, conflicts: [{ key: "a" }] } })), ["devices"]);
  assert.deepEqual(marked(host({ sync: { ...sync, skipped: [{ key: "a" }] } })), ["devices"]);
  assert.deepEqual(marked(host({ members: [{ error: "needs an update" }] })), ["devices"]);
  assert.deepEqual(marked(host({ members: [{ error: "not reachable" }] })), []);
});

test("Tailscale is only missed where something relies on it", () => {
  const tailscale = { state: "off" };
  assert.deepEqual(marked(host(), { tailscale }), []);
  assert.deepEqual(marked(host({ members: [{ error: null }] }), { tailscale }), ["devices"]);
  assert.deepEqual(marked(host({ remote: { enabled: true, address: null, error: null } }), { tailscale }), ["devices"]);
});
