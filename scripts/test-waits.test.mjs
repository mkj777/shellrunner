import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const read = (folder, end) =>
  readdirSync(join(root, folder))
    .filter((name) => name.endsWith(end))
    .map((name) => [name, readFileSync(join(root, folder, name), "utf8").replaceAll("\r\n", "\n")]);

const SHORT = String.raw`(std::time::)?Duration::from_(millis\(|secs\([1-5]?\d\))`;
const PATTERNS = {
  "a sleep": /(?<![-\w])sleep(_until)?\(/,
  "a counted number of tries": /^( *)for _ in 0\.\.[^\n]*\{\n(?:(?!\1\})[^\n]*\n)*?[^\n]*\bpause\(\)/m,
  "a file for the stand-in of gh written in place": /fs::write\([^;]*"gh-(pr|graphql)/,
};
// A limit below a minute in real time. The known ones stay below a time of the app that they tell
// apart, or end a request whose answer the test does not need.
const LIMIT = new RegExp(String.raw`\b(within|timeout)\(\s*${SHORT}|Instant::now\(\) \+ ${SHORT}|elapsed\(\)\s*<=?\s*${SHORT}`, "g");
const KNOWN = { "issue215_screens.rs": 1, "issue176_silent_keeper.rs": 2, "us012_015_agents.rs": 1 };

const HELP = "wait with a helper of src-tauri/tests/common: until, eventually, saved, box_free, hold_turns, put, or let_pass before a check that nothing happens";

function faults(name, text) {
  const bad = Object.entries(PATTERNS).flatMap(([what, pattern]) => {
    const at = text.search(pattern);
    return at < 0 ? [] : [`${name}:${text.slice(0, at).split("\n").length}: ${what}`];
  });
  const limits = [...text.matchAll(LIMIT)].map((m) => text.slice(0, m.index).split("\n").length);
  if (limits.length > (KNOWN[name] ?? 0)) bad.push(`${name}:${limits.join(",")}: a short limit in real time`);
  return bad;
}

test("an integration test waits for a state instead of a time", () => {
  const bad = read("src-tauri/tests/integration", ".rs").flatMap(([name, text]) => faults(name, text));
  assert.deepEqual(bad, [], HELP);
});

test("what makes a test flaky is found, and what waits well is not", () => {
  for (const bad of [
    "tokio::time::sleep(Duration::from_secs(1)).await;",
    "std::thread::sleep(std::time::Duration::from_millis(100));",
    "    for _ in 0..50 {\n        if done() {\n            break;\n        }\n        pause().await;\n    }",
    'std::fs::write(h.bin().join("gh-pr.json"), "[]").unwrap();',
    "assert!(within(Duration::from_secs(5), done).await);",
    "let end = std::time::Instant::now() + std::time::Duration::from_secs(20);",
    "assert!(since.elapsed() < Duration::from_secs(5));",
    "tokio::time::timeout(Duration::from_secs(10), rx.recv()).await",
  ])
    assert.equal(faults("x.rs", bad).length, 1, bad);
  for (const good of [
    'type_line(&mut c, &tab, "Start-Sleep 1; echo done").await;',
    "    for _ in 0..3 {\n        ask().await;\n    }\n    pause().await;",
    "let_pass(Duration::from_secs(3)).await;\nassert!(!done());",
    "assert!(eventually(|| done()).await);",
    "let end = Instant::now() + PATIENCE;",
    "assert!(within(Duration::from_secs(90), done).await);",
    'put(&h.bin().join("gh-pr.json"), "[]");',
  ])
    assert.deepEqual(faults("x.rs", good), [], good);
});

// What the end-to-end tests sleep on today is input they time on purpose, or a picture that settles.
const E2E = { "app.spec.ts": 1, "app.ts": 1, "devices.spec.ts": 1, "pixels.spec.ts": 3, "redraw.spec.ts": 16 };

test("the end-to-end tests get no new fixed pauses", () => {
  const sleeps = /\b(waitForTimeout|setTimeout|sleep)\(/;
  for (const [name, text] of read("e2e", ".ts")) {
    const lines = text.split("\n").filter((line) => sleeps.test(line) && !/test\.setTimeout|const sleep =/.test(line));
    assert.ok(
      lines.length <= (E2E[name] ?? 0),
      `${name} has ${lines.length} fixed pauses, ${E2E[name] ?? 0} are known: wait for a state with expect or expect.poll\n${lines.join("\n")}`,
    );
  }
});
