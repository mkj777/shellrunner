import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { bundle, files, problems } from "./models.mjs";

test("the files of the model overview fit together", () => {
  assert.deepEqual(problems(bundle()), []);
});

test("the bundle and the page are what the small files say: run node scripts/models.mjs", () => {
  for (const [path, text] of Object.entries(files(bundle()))) assert.equal(readFileSync(path, "utf8").replaceAll("\r\n", "\n"), text, path);
});

test("a missing model, source or effort is noticed", () => {
  const all = bundle();
  const [task] = all.tasks;
  task.picks = [{ model: "gone", effort: "high" }, { model: all.models[0].id, effort: "ultra" }];
  task.sources = ["nowhere"];
  assert.equal(problems(all).length, 3);
});
