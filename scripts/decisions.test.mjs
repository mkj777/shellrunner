import assert from "node:assert/strict";
import { test } from "node:test";
import { archiveChanges, folderProblems } from "./decisions.mjs";

const a = "- 2026-12-01 A decision about holding prompts.";
const b = "- 2026-12-02 A decision about reviews.";
const c = "- 2026-12-03 A decision about merging.";
const file = (...entries) => ["# Decisions", "", ...entries, ""].join("\n");
const base = file(a, b, c);
const kept = { lost: [], added: [] };

test("archive: the same entries pass, also with other line ends and a new introduction", () => {
  assert.deepEqual(archiveChanges(base, base.replaceAll("\n", "\r\n")), kept);
  assert.deepEqual(archiveChanges(base, base.replace("# Decisions\n", "# Decisions\n\nThis is the archive.\n")), kept);
});

test("archive: a new line is rejected, wherever it stands", () => {
  const added = "- 2026-12-04 New.";
  assert.deepEqual(archiveChanges(base, file(a, b, c, added)), { lost: [], added: [added] });
  assert.deepEqual(archiveChanges(base, file(added, a, b, c)), { lost: [], added: [added] });
  assert.deepEqual(archiveChanges(base, file(a, b, c, "More text.")), { lost: [], added: ["More text."] });
  assert.deepEqual(archiveChanges(base, file(a, b, c, c)), { lost: [], added: [c] });
});

test("archive: a deleted line is rejected", () => {
  assert.deepEqual(archiveChanges(base, file(a, c)), { lost: [b], added: [] });
  assert.deepEqual(archiveChanges(base, ""), { lost: [a, b, c], added: [] });
  assert.deepEqual(archiveChanges(file(a, a), file(a)), { lost: [a], added: [] });
});

test("archive: a reworded line is rejected, also when it is marked", () => {
  const reworded = b.replace("reviews", "checks");
  const marked = reworded.replace("- ", "- [superseded 2026-12-19] ");
  assert.deepEqual(archiveChanges(base, file(a, reworded, c)), { lost: [b], added: [reworded] });
  assert.deepEqual(archiveChanges(base, file(a, marked, c)), { lost: [b], added: [marked] });
});

test("archive: a line may gain the mark, but not lose or change it", () => {
  const marked = b.replace("- ", "- [superseded 2026-12-19] ");
  const later = b.replace("- ", "- [superseded 2026-12-20] ");
  assert.deepEqual(archiveChanges(base, file(a, marked, c)), kept);
  assert.deepEqual(archiveChanges(file(a, marked, c), base), { lost: [marked], added: [b] });
  assert.deepEqual(archiveChanges(file(a, marked, c), file(a, later, c)), { lost: [marked], added: [later] });
  assert.deepEqual(archiveChanges(file(b, marked), file(marked, marked)), kept);
});

const one = "# 2026-12-21 One file per decision\n\nBecause of conflicts.\n";
const two = "# 2026-12-22 Another decision\n\nFor a reason.\n";
const before = { "112-one-file.md": one };

test("folder: a new file passes", () => {
  assert.deepEqual(folderProblems({}, before), []);
  assert.deepEqual(folderProblems(before, { ...before, "113-another.md": two }), []);
});

test("folder: a deleted or renamed file is rejected", () => {
  assert.deepEqual(folderProblems(before, {}), ["112-one-file.md is missing"]);
  assert.deepEqual(folderProblems(before, { "112-renamed.md": one }), ["112-one-file.md is missing"]);
});

test("folder: a reworded or extended file is rejected, also when it is marked", () => {
  const rejected = ["112-one-file.md was reworded"];
  const marked = one.replace("# ", "# [superseded 2026-12-30] ");
  assert.deepEqual(folderProblems(before, { "112-one-file.md": one.replace("conflicts", "size") }), rejected);
  assert.deepEqual(folderProblems(before, { "112-one-file.md": `${one}\nMore.\n` }), rejected);
  assert.deepEqual(folderProblems(before, { "112-one-file.md": marked.replace("conflicts", "size") }), rejected);
  assert.deepEqual(folderProblems(before, { "112-one-file.md": "" }), rejected);
});

test("folder: a file may gain the mark, but not lose or change it", () => {
  const marked = { "112-one-file.md": one.replace("# ", "# [superseded 2026-12-30] ") };
  const later = { "112-one-file.md": one.replace("# ", "# [superseded 2026-12-31] ") };
  assert.deepEqual(folderProblems(before, marked), []);
  assert.deepEqual(folderProblems(marked, marked), []);
  assert.deepEqual(folderProblems(marked, before), ["112-one-file.md was reworded"]);
  assert.deepEqual(folderProblems(marked, later), ["112-one-file.md was reworded"]);
});

test("folder: a new file needs the name and the heading the mark goes into", () => {
  assert.equal(folderProblems({}, { "one-file.md": one }).length, 1);
  assert.equal(folderProblems({}, { "sub/112-one-file.md": one }).length, 1);
  assert.equal(folderProblems({}, { "112-one-file.md": "One file per decision\n" }).length, 1);
  assert.equal(folderProblems({}, { "112-one-file.md": "" }).length, 1);
});
