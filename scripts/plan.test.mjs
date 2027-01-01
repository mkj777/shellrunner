import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { ALL, concerns, inApp, JOBS, lastGreen, plan, split, unmet, workflowConcerns } from "./plan.mjs";

const runs = (...files) => {
  const { check, jobs } = plan({ files });
  return [check, ...jobs];
};
const host = ["--fast", "rust-macos", "rust-windows-build", "rust-windows", "e2e", "ios-kit"];

test("a change runs only what it concerns", () => {
  assert.deepEqual(runs("docs/architecture.md", "README.md", ".claude/skills/verify/SKILL.md"), ["--decisions"]);
  assert.deepEqual(runs("src/main.tsx"), ["--no-rust", "rust-windows-build", "e2e", "shots"]);
  assert.deepEqual(runs("e2e/app.spec.ts"), ["--no-rust", "rust-windows-build", "e2e"]);
  assert.deepEqual(runs("src-tauri/src/host/mod.rs"), host);
  assert.deepEqual(runs("src-tauri/Cargo.lock"), host);
  assert.deepEqual(runs("src-tauri/tests/integration/issue114_merge.rs"), ["--fast", "rust-macos", "rust-windows-build", "rust-windows"]);
  assert.deepEqual(runs("scripts/testflight.mjs", ".github/workflows/release.yml"), ["--no-rust"]);
  assert.deepEqual(runs("scripts/check.sh"), ["--fast"]);
  assert.deepEqual(runs("scripts/shots/data.mjs"), ["--no-rust", "shots"]);
  assert.deepEqual(runs("models/by-task/review.md"), ["--no-rust", "shots"]);
  assert.deepEqual(runs("docs/models.md"), ["--no-rust"]);
  assert.deepEqual(runs("models/catalog.json"), [...host.slice(0, -1), "shots", "ios-kit"]);
  assert.deepEqual(runs("ios/App/App.swift"), ["--decisions", "ios-app"]);
  assert.deepEqual(runs("ios/Kit/Sources/ShellrunnerKit/Models.swift"), ["--decisions", "ios-kit", "ios-app"]);
  assert.deepEqual(runs("ios/Kit/Tests/ShellrunnerKitTests/PhoneTests.swift"), ["--decisions", "ios-kit"]);
});

test("several changes run what each of them needs, with the first reason", () => {
  const { jobs, why } = plan({ files: ["docs/a.md", "ios/App/App.swift", "src/a.ts", "src/b.ts"] });
  assert.deepEqual(jobs, ["rust-windows-build", "e2e", "shots", "ios-app"]);
  assert.deepEqual(why, { check: "src/a.ts", "rust-windows-build": "src/a.ts", e2e: "src/a.ts", shots: "src/a.ts", "ios-app": "ios/App/App.swift" });
});

test("everything runs for an unknown path, the plan, the setup and on request", () => {
  const everything = ["--fast", ...JOBS];
  for (const path of ["new-folder/file.ts", "rust-toolchain.toml", ".gitattributes", ".npmrc", "scripts/plan.mjs", ".github/actions/setup/action.yml"]) {
    assert.deepEqual(runs(path), everything, path);
  }
  const { jobs, check } = plan({ everything: "started by hand" });
  assert.deepEqual([check, ...jobs], everything);
});

test("every file of the repository is known to the plan", () => {
  const files = execFileSync("git", ["ls-files", "-z"], { encoding: "utf8", cwd: new URL("..", import.meta.url) }).split("\0").filter(Boolean);
  const unknown = files.filter((file) => concerns(file) === ALL);
  assert.deepEqual(unknown.sort(), [".gitattributes", ".github/actions/setup/action.yml", "scripts/plan.mjs"].filter((file) => files.includes(file)));
});

const ci = readFileSync(new URL("../.github/workflows/ci.yml", import.meta.url), "utf8").replaceAll("\r\n", "\n");

test("a change of ci.yml runs the jobs it changes, and everything when it changes more", () => {
  const change = (job) => {
    const text = split(ci).jobs.get(job);
    return [...new Set(workflowConcerns(ci, ci.replace(text, `${text}\n      - run: echo new`)))];
  };
  assert.deepEqual(workflowConcerns(ci, ci), ["check"]);
  assert.deepEqual(change("shots"), ["check", "shots"]);
  assert.deepEqual(change("check"), ["check", "clippy"]);
  assert.deepEqual(change("rust-windows-build"), ["check", "rust-windows", "e2e"]);
  assert.equal(change("plan").length, ALL.length);
  assert.equal(change("gate").length, ALL.length);
  assert.equal(workflowConcerns(ci, ci.replace("contents: read", "contents: write")), ALL);
  assert.equal(workflowConcerns(ci.replace("  shots:\n", "  pictures:\n"), ci), ALL);
  const both = ci.replace(split(ci).jobs.get("ios-app"), "  ios-app:\n    runs-on: new");
  assert.deepEqual(plan({ files: [".github/workflows/ci.yml", "src-tauri/tests/a.rs"], workflow: [ci, both] }).jobs, ["rust-macos", "rust-windows-build", "rust-windows", "ios-app"]);
});

test("the program is known by what is compiled into it", () => {
  for (const path of ["src-tauri/src/lib.rs", "src-tauri/Cargo.lock", "src-tauri/assets/opencode-tui.ts", "models/catalog.json"]) assert.ok(inApp(path), path);
  for (const path of ["src-tauri/tests/common/mod.rs", "src-tauri/.config/nextest.toml", "src/main.tsx", "models/by-task/review.md", "docs/prd.md"]) assert.ok(!inApp(path), path);
});

test("main is compared with its last green run, past red, cancelled and running ones", () => {
  const run = (head_sha, conclusion, more) => ({ head_sha, conclusion, head_branch: "main", event: "push", ...more });
  const history = [
    run("newer", "success"),
    run("f", null),
    run("e", "cancelled"),
    run("d", "failure"),
    run("c", "success", { event: "pull_request" }),
    run("b", "success", { head_branch: "other", event: "workflow_dispatch" }),
    run("a", "success"),
    run("0", "success"),
  ];
  const before = (sha) => sha !== "newer";
  assert.equal(lastGreen(history, before), "a");
  assert.equal(lastGreen(history.slice(0, 6), before), undefined);
  assert.equal(lastGreen([run("b", "success", { event: "workflow_dispatch" }), ...history], before), "b");
});

test("the gate is green only when everything planned was green", () => {
  const green = { plan: "success", e2e: "success", shots: "skipped" };
  assert.deepEqual(unmet(["plan", "e2e"], green), []);
  assert.deepEqual(unmet(["plan", "e2e", "shots"], green), ["shots: skipped"]);
  assert.deepEqual(unmet(["plan"], { ...green, shots: "failure" }), ["shots: failure"]);
  assert.deepEqual(unmet(["plan", "e2e"], { ...green, e2e: "cancelled" }), ["e2e: cancelled"]);
  assert.deepEqual(unmet(["plan"], { plan: "failure", e2e: "skipped" }), ["plan: failure"]);
});
