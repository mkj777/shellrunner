import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const read = (folder, end) =>
  readdirSync(join(root, folder))
    .filter((name) => name.endsWith(end))
    .map((name) => [name, readFileSync(join(root, folder, name), "utf8")]);
const found = (text, pattern) =>
  text.split("\n").flatMap((line, i) => (pattern.test(line) ? [`${i + 1}: ${line.trim()}`] : []));

test("an integration test waits for a state instead of sleeping", () => {
  const sleeps = /(?<![-\w])sleep(_until)?\(|\bwithin\(\s*Duration::from_(millis\(|secs\([1-5]?\d\))/;
  const bad = read("src-tauri/tests/integration", ".rs").flatMap(([name, text]) =>
    found(text, sleeps).map((line) => `${name}:${line}`),
  );
  assert.deepEqual(bad, [], "wait with a helper of src-tauri/tests/common: until, eventually, saved, box_free, or let_pass before a check that nothing happens");
});

// What the end-to-end tests sleep on today is input they time on purpose, or a picture that settles.
const E2E = { "app.spec.ts": 3, "app.ts": 1, "pixels.spec.ts": 3, "redraw.spec.ts": 16, "released.spec.ts": 1 };

test("the end-to-end tests get no new fixed pauses", () => {
  const sleeps = /\b(waitForTimeout|setTimeout|sleep)\((?!120_000\))/;
  for (const [name, text] of read("e2e", ".ts")) {
    const lines = found(text, sleeps).filter((line) => !/test\.setTimeout|const sleep =/.test(line));
    assert.ok(
      lines.length <= (E2E[name] ?? 0),
      `${name} has ${lines.length} fixed pauses, ${E2E[name] ?? 0} are known: wait for a state with expect or expect.poll\n${lines.join("\n")}`,
    );
  }
});
