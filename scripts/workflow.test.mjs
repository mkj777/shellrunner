import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";
import { stepNumber, WHO, WORKFLOW } from "../src/domain/workflow.ts";
import { JOBS, split } from "./plan.mjs";

test("every way back of the workflow leads to an earlier step", () => {
  assert.equal(new Set(WORKFLOW.map((s) => s.id)).size, WORKFLOW.length);
  WORKFLOW.forEach((step, i) => {
    assert.ok(WHO[step.who]);
    if (step.back) assert.ok(stepNumber(step.back.to) > 0 && stepNumber(step.back.to) <= i, step.id);
  });
});

const workflow = (name) => split(readFileSync(new URL(`../.github/workflows/${name}.yml`, import.meta.url), "utf8")).jobs;
const ci = workflow("ci");

test("every job of the CI and of a release ends by itself when it hangs", () => {
  for (const jobs of [ci, workflow("release"), workflow("release-cache")]) {
    for (const [name, job] of jobs) assert.match(job, /^    timeout-minutes: \d+$/m, name);
  }
});

test("every job of the CI runs when it is planned, and the gate follows it", () => {
  assert.deepEqual([...ci.keys()].filter((name) => !["plan", "check", "gate"].includes(name)), JOBS);
  for (const name of JOBS) {
    assert.ok(ci.get(name).includes(`\n    if: contains(needs.plan.outputs.jobs, '"${name}"')\n`), name);
  }
  assert.ok(ci.get("gate").includes(`\n    needs: [plan, ${JOBS.join(", ")}]\n`));
  assert.ok(ci.get("check").includes("\n    name: check (windows-latest)\n"));
  assert.ok(ci.get("gate").includes("\n    name: check (macos-latest)\n"));
});

test("only runs on main save a cache", () => {
  const setup = readFileSync(new URL("../.github/actions/setup/action.yml", import.meta.url), "utf8");
  assert.match(setup, /save-if: \$\{\{ inputs\.save == 'true' && github\.ref == 'refs\/heads\/main' \}\}/);
  for (const [name, job] of ci) {
    for (const [, step] of job.matchAll(/uses: actions\/cache\/save@.*\n\s+(.+)/g)) assert.match(step, /^if: github\.ref == 'refs\/heads\/main' && /, name);
    assert.doesNotMatch(job, /uses: (actions\/cache|Swatinem\/rust-cache)@/, name);
  }
});

test("every file of end-to-end tests runs in exactly one shard", () => {
  const shards = [...ci.get("e2e").matchAll(/^ +files: (.+)$/gm)].flatMap((m) => m[1].split(" "));
  const files = readdirSync(new URL("../e2e", import.meta.url)).filter((name) => name.endsWith(".spec.ts"));
  assert.deepEqual(shards.sort(), files.map((name) => name.replace(".spec.ts", "")).sort());
});
