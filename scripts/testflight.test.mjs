import assert from "node:assert/strict";
import { test } from "node:test";
import { decide, lastUpload, shipped } from "./testflight.mjs";

const now = Date.parse("2026-12-19T12:00:00Z");
const last = { sha: "abc", tag: "v1.0.0", at: "2026-12-10T12:00:00Z" };
const changed = (...files) => () => files;

test("only what lands in the app counts", () => {
  for (const path of ["ios/App/App.swift", "ios/App/Assets.xcassets/Contents.json", "ios/Shared/PushKey.swift", "ios/NotificationService/NotificationService.swift", "ios/Kit/Sources/ShellrunnerKit/Models.swift", "ios/Kit/Package.swift", "ios/project.yml", "ios/ExportOptions.plist", "ios/New/File.swift"]) {
    assert.ok(shipped(path), path);
  }
  for (const path of ["ios/UITests/FlowTests.swift", "ios/Kit/Tests/ShellrunnerKitTests/UnitTests.swift", "ios/test.sh", "ios/invite.py", "ios/notes.md", "src/App.tsx", "docs/prd.md"]) {
    assert.ok(!shipped(path), path);
  }
});

test("skips an unchanged app and uploads a changed one", () => {
  assert.equal(decide({ last, changedSince: changed("ios/test.sh", "ios/UITests/FlowTests.swift"), now }).upload, false);
  assert.equal(decide({ last, changedSince: changed(), now }).upload, false);
  assert.equal(decide({ last, changedSince: changed("ios/App/App.swift"), now }).upload, true);
});

test("uploads when forced, without an earlier upload or after 60 days", () => {
  assert.equal(decide({ force: true, last, changedSince: changed(), now }).upload, true);
  assert.equal(decide({ changedSince: changed(), now }).upload, true);
  assert.equal(decide({ last: { ...last, at: "2026-10-20T12:00:00Z" }, changedSince: changed(), now }).upload, false);
  assert.equal(decide({ last: { ...last, at: "2026-10-19T12:00:00Z" }, changedSince: changed(), now }).upload, true);
  assert.equal(decide({ last: { ...last, at: null }, changedSince: changed(), now }).upload, true);
});

test("a skipped or failed upload does not count", () => {
  const runs = [3, 2, 1].map((id) => ({ id, head_sha: `sha${id}`, head_branch: `v${id}` }));
  const jobs = {
    3: [{ name: "testflight", conclusion: "skipped" }, { name: "testflight-plan", conclusion: "success" }],
    2: [{ name: "testflight", conclusion: "failure" }],
    1: [{ name: "testflight", conclusion: "success", completed_at: last.at }],
  };
  assert.deepEqual(lastUpload(runs, (id) => jobs[id]), { sha: "sha1", tag: "v1", at: last.at });
  assert.equal(lastUpload(runs.slice(0, 2), (id) => jobs[id]), undefined);
});
