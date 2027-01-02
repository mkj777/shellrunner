import assert from "node:assert/strict";
import { test } from "node:test";
import { docked, projectsOf, stepLine, traceLine, turnsOf } from "../src/domain/chat.ts";
import { blocks, inline } from "../src/domain/markdown.ts";

const tool = (does, target, more = {}) => ({ role: "tool", text: `Tool ${target}`, detail: null, does, target, ...more });
const said = (role, text, at) => ({ role, text, detail: null, at });

test("tool calls fold between the texts of an agent and a new day is marked", () => {
  const diff = { file: "a.ts", added: 1, removed: 0, lines: ["+x"] };
  const turns = turnsOf([
    said("user", "go", "2027-01-01T10:00:00"),
    tool("read", "a.ts"),
    tool("edit", "a.ts", { diff }),
    tool("run", "pnpm test"),
    said("agent", "Done."),
    said("user", "more", "2027-01-02T10:00:00"),
  ]);
  assert.deepEqual(turns.map((t) => t.kind), ["day", "user", "agent", "day", "user"]);
  assert.deepEqual(turns[2].parts.map((p) => (p.kind === "trace" ? p.steps.length : p.kind)), [3, "diff", "text"]);
});

test("one line says what the folded calls did and counts a file once", () => {
  assert.equal(traceLine([tool("read", "a"), tool("read", "a"), tool("read", "b"), tool("run", "x")]), "Read 2 files, ran 1 command");
  assert.equal(stepLine(tool("read", "C:\\code\\app\\src\\a.ts"), "C:/code/app"), "read src/a.ts");
  assert.equal(stepLine(tool("read", "C:\\code\\apple\\a.ts"), "C:/code/app"), "read C:\\code\\apple\\a.ts");
});

test("the dock holds three projects and the one opened longest ago leaves", () => {
  assert.deepEqual(docked(["a", "b", "c"], "d"), ["b", "c", "d"]);
  assert.deepEqual(docked(["a", "b"], "A"), ["a", "b"]);
});

test("a project brings its chats and the tasks of its repository together", () => {
  const ws = (id, tab, more = {}) => ({ id, root: { type: "pane", id: `p${id}`, tabs: [tab], active: tab }, ...more });
  const state = {
    workspaces: [ws("1", "t1"), ws("2", "t2", { task: true, taskRepo: "me/app", needs: { kind: "look", text: "" } }), ws("3", "t3", { task: true, taskRepo: "me/other" })],
    tabs: { t1: { repo: "me/app" }, t2: { repo: "me/app" }, t3: { repo: "me/other" } },
  };
  const who = (id, project, tab, more = {}) => ({ id, project, tab, main: false, used: 1, ...more });
  const [app, ...rest] = projectsOf(state, [who("a", "C:\\code\\app", null, { used: 9 }), who("b", "c:/code/app", "t1"), who("c", null, "t3"), who("m", "C:\\x", "t9", { main: true })]);
  assert.equal(rest.length, 0);
  assert.deepEqual([app.name, app.chats.map((c) => c.id), app.tasks.map((t) => t.id), app.waits, app.asks], ["app", ["b", "a"], ["2"], true, false]);
});

test("what an agent wrote becomes blocks, also while it is still being written", () => {
  const all = blocks("# Plan\nFirst **bold** and `code`.\n\n- one\n  - two\n- three\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```ts\nlet x = 1;");
  assert.deepEqual(all.map((b) => b.kind), ["heading", "paragraph", "list", "table", "code"]);
  assert.deepEqual(all[2].items.map((i) => i.depth), [0, 1, 0]);
  assert.equal(all[4].text, "let x = 1;");
});

test("only addresses of the web become links and stars in code stay stars", () => {
  assert.deepEqual(inline("see [docs](https://example.com/a) or [x](javascript:alert(1))").map((i) => i.kind), ["text", "link", "text", "code", "text"]);
  assert.deepEqual(inline("2 * 3 * 4 and a_b_c"), [{ kind: "text", text: "2 * 3 * 4 and a_b_c" }]);
  assert.deepEqual(inline("at https://example.com/x."), [{ kind: "text", text: "at " }, { kind: "link", text: "https://example.com/x", url: "https://example.com/x" }, { kind: "text", text: "." }]);
});
