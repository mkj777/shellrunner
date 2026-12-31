import assert from "node:assert/strict";
import { test } from "node:test";
import { hungriest, levelsOf, settle, size, usedOf } from "../src/domain/load.ts";

const GB = 1024 ** 3;
const load = (cpu, used, free) => ({ cpu, gpu: cpu, memory: { used: used * GB, total: 100 * GB }, disk: { name: "C:", free: free * GB, total: 1000 * GB } });

test("values stand out only once they get tight", () => {
  assert.deepEqual(levelsOf(load(84, 79, 31)), { cpu: "ok", gpu: "ok", memory: "ok", disk: "ok" });
  assert.deepEqual(levelsOf(load(85, 80, 30)), { cpu: "warn", gpu: "warn", memory: "warn", disk: "warn" });
  assert.deepEqual(levelsOf(load(95, 90, 10)), { cpu: "danger", gpu: "danger", memory: "danger", disk: "danger" });
});

test("a value that is missing never stands out", () => {
  assert.deepEqual(levelsOf({ cpu: null, memory: null, disk: null }), { cpu: "ok", gpu: "ok", memory: "ok", disk: "ok" });
});

test("a short peak or dip changes no color, ten seconds in a row do", () => {
  const every = (apart, ...levels) => levels.map((level, i) => ({ at: i * apart, level }));
  const looks = (...levels) => every(2000, ...levels);
  assert.equal(settle("ok", looks("danger", "danger", "danger", "danger", "danger")), "ok");
  assert.equal(settle("ok", looks("danger", "danger", "ok", "danger", "danger", "danger")), "ok");
  assert.equal(settle("ok", looks("danger", "danger", "warn", "danger", "danger", "danger")), "warn");
  assert.equal(settle("ok", looks("ok", "danger", "danger", "danger", "danger", "danger", "danger")), "danger");
  assert.equal(settle("danger", looks("danger", "ok", "ok", "ok", "ok", "ok")), "danger");
  assert.equal(settle("danger", looks("ok", "ok", "ok", "ok", "ok", "ok")), "ok");
  assert.equal(settle("ok", every(1000, "danger", "danger", "danger", "danger", "danger", "danger")), "ok");
});

test("the workspaces with the largest share of CPU or memory come first, idle ones not at all", () => {
  const all = [
    { id: "idle", cpu: 0.1, memory: 0.2 * GB },
    { id: "build", cpu: 40, memory: 2 * GB },
    { id: "memory", cpu: 1, memory: 50 * GB },
    { id: "unread", cpu: null, memory: null },
    { id: "small", cpu: 3, memory: GB },
    { id: "smaller", cpu: 2, memory: GB },
  ];
  assert.deepEqual(hungriest(all, 100 * GB).map((w) => w.id), ["memory", "build", "small"]);
});

test("sizes are short", () => {
  assert.deepEqual([0.04, 7.94, 9.97, 63.7, 8, 1862].map((n) => size(n * GB)), ["0 GB", "7.9 GB", "10 GB", "64 GB", "8 GB", "1.8 TB"]);
  assert.equal(usedOf(19.4 * GB, 32 * GB), "19 of 32 GB");
  assert.equal(usedOf(900 * GB, 1536 * GB), "900 GB of 1.5 TB");
});
