import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";
import { stepNumber, WHO, WORKFLOW } from "../src/domain/workflow.ts";

test("every way back of the workflow leads to an earlier step", () => {
  assert.equal(new Set(WORKFLOW.map((s) => s.id)).size, WORKFLOW.length);
  WORKFLOW.forEach((step, i) => {
    assert.ok(WHO[step.who]);
    if (step.back) assert.ok(stepNumber(step.back.to) > 0 && stepNumber(step.back.to) <= i, step.id);
  });
});

const ci = readFileSync(new URL("../.github/workflows/ci.yml", import.meta.url), "utf8").replaceAll("\r\n", "\n");
const jobs = ci.slice(ci.indexOf("\njobs:\n") + 7).split(/\n(?=  [\w-]+:\n)/);

test("every job of the CI ends by itself when it hangs", () => {
  assert.ok(jobs.length > 5);
  for (const job of jobs) assert.match(job, /^    timeout-minutes: \d+$/m, job.trim().split("\n")[0]);
});

test("every file of end-to-end tests runs in exactly one shard", () => {
  const e2e = jobs.find((job) => job.trimStart().startsWith("e2e:"));
  const shards = [...e2e.matchAll(/^ +files: (.+)$/gm)].flatMap((m) => m[1].split(" "));
  const files = readdirSync(new URL("../e2e", import.meta.url)).filter((name) => name.endsWith(".spec.ts"));
  assert.deepEqual(shards.sort(), files.map((name) => name.replace(".spec.ts", "")).sort());
});
