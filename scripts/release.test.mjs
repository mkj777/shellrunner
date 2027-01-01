import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { split } from "./plan.mjs";
import { desktop } from "./testflight.mjs";

const release = split(readFileSync(new URL("../.github/workflows/release.yml", import.meta.url), "utf8")).jobs;

const field = (job, name) => new RegExp(`^    ${name}: (.+(?:\\n      .+)*)$`, "m").exec(release.get(job))?.[1].replace(/^>-\s*/, "").replace(/\s+/g, " ");
const needsOf = (job) => field(job, "needs")?.replace(/[[\]\s]/g, "").split(",") ?? [];

/** Whether GitHub would start the job after `done`; without a status function in `if` every need has to be green. */
function starts(job, done, vars) {
  const needs = Object.fromEntries(needsOf(job).map((name) => [name, done[name]]));
  const green = Object.values(needs).every(({ result }) => result === "success");
  const condition = field(job, "if");
  if (!condition) return green;
  const code = condition.replace(/needs\.([\w-]+)\.(result|outputs\.(\w+))/g, (_, name, what, output) => `(needs["${name}"].${output ? `outputs?.${output}` : "result"} ?? "")`);
  const value = Function("needs", "vars", "cancelled", `return (${code});`)(needs, vars, () => false);
  return value && (/!cancelled\(\)/.test(condition) || green);
}

/** Plays a release through: `outcome` names what fails, the answer is how each job ends and what went out, in order. */
function play({ fails = [], upload = "true", IOS_TESTFLIGHT = "on" } = {}) {
  const done = {};
  const out = [];
  const jobs = ["draft", "build", "ready", "testflight-plan", "testflight", "publish"];
  assert.deepEqual([...release.keys()].sort(), [...jobs].sort());
  for (const job of jobs) {
    for (const need of needsOf(job)) assert.ok(done[need], `${job} needs ${need}, which comes later`);
    if (!starts(job, done, { IOS_TESTFLIGHT })) {
      done[job] = { result: "skipped" };
      continue;
    }
    let result = fails.includes(job) ? "failure" : "success";
    if (job === "testflight" && result === "success") {
      const listed = ["build", "ready"].map((name) => ({ name: name === "build" ? "build (windows)" : name, status: "completed", conclusion: done[name].result }));
      if (desktop(listed).go) out.push("iPhone");
      else result = "failure";
    }
    if (job === "publish" && result === "success") out.push("desktop");
    done[job] = { result, outputs: job === "testflight-plan" && result === "success" ? { upload } : {} };
  }
  return { out, ...Object.fromEntries(Object.entries(done).map(([job, { result }]) => [job, result])) };
}

test("all green: the iPhone app goes up once the desktop app is ready, then the desktop app is published", () => {
  assert.deepEqual(play().out, ["iPhone", "desktop"]);
});

test("a failed desktop build leaves both unreleased", () => {
  const { out, ready, testflight, publish } = play({ fails: ["build"] });
  assert.deepEqual([out, ready, testflight, publish], [[], "skipped", "failure", "skipped"]);
});

test("a red CI leaves both unreleased", () => {
  assert.deepEqual(play({ fails: ["ready"] }).out, []);
});

test("a failed iPhone part leaves the desktop app a draft", () => {
  const { out, ready, publish } = play({ fails: ["testflight"] });
  assert.deepEqual([out, ready, publish], [[], "success", "skipped"]);
});

test("without a change of the iPhone app only the desktop app goes out", () => {
  const { out, testflight } = play({ upload: "false" });
  assert.deepEqual([out, testflight], [["desktop"], "skipped"]);
});

test("TestFlight switched off means a desktop release, also when it is switched off after a failure", () => {
  assert.deepEqual(play({ IOS_TESTFLIGHT: "off" }).out, ["desktop"]);
  assert.deepEqual(play({ IOS_TESTFLIGHT: "" }).out, ["desktop"]);
  const again = { draft: "success", ready: "success", "testflight-plan": "success" };
  const done = Object.fromEntries(Object.entries(again).map(([job, result]) => [job, { result, outputs: { upload: "true" } }]));
  assert.ok(!starts("testflight", done, { IOS_TESTFLIGHT: "off" }));
  assert.ok(starts("publish", { ...done, testflight: { result: "skipped" } }, { IOS_TESTFLIGHT: "off" }));
  assert.ok(!starts("publish", { ...done, testflight: { result: "skipped" } }, { IOS_TESTFLIGHT: "on" }));
});

test("an undecided plan uploads, and a forced upload is not skipped", () => {
  assert.deepEqual(play({ fails: ["testflight-plan"] }).out, ["iPhone", "desktop"]);
  assert.deepEqual(play({ IOS_TESTFLIGHT: "force" }).out, ["iPhone", "desktop"]);
});

test("the upload waits for the desktop app and stops when it cannot get ready", () => {
  const job = (name, status, conclusion = null) => ({ name, status, conclusion });
  const windows = job("build (windows)", "completed", "success");
  const wait = { go: false, stop: undefined };
  assert.deepEqual(desktop([]), wait);
  assert.deepEqual(desktop([windows, job("build (macos)", "in_progress")]), wait);
  assert.deepEqual(desktop([windows, job("build (macos)", "completed", "success"), job("ready", "in_progress")]), wait);
  assert.ok(desktop([windows, job("ready", "completed", "success")]).go);
  for (const conclusion of ["failure", "cancelled", "timed_out"]) {
    assert.equal(desktop([windows, job("build (macos)", "completed", conclusion)]).stop, `build (macos): ${conclusion}`);
  }
  assert.equal(desktop([windows, job("ready", "completed", "failure")]).stop, "ready: failure");
  assert.equal(desktop([job("testflight-plan", "completed", "failure"), job("draft", "completed", "success")]).stop, undefined);
});
