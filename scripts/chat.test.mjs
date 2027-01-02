import assert from "node:assert/strict";
import { test } from "node:test";
import { docked, modelOf, onTheirWay, projectsOf, stepLine, traceLine, turnsOf, unwritten } from "../src/domain/chat.ts";
import { blocks, inline } from "../src/domain/markdown.ts";
import { lastSaid, phase } from "../src/domain/voice.ts";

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

test("a task that was handed out stands where it was handed out", () => {
  const [turn] = turnsOf([said("agent", "On it."), tool("other", "", { hands: "Menu" }), said("agent", "Handed out.")]);
  assert.deepEqual(turn.parts.map((p) => p.title ?? p.kind), ["text", "Menu", "text"]);
});

test("what shellrunner told the agent is not shown as a message of the user", () => {
  const [moved, asked] = turnsOf([said("user", "[shellrunner] This session continues on Work: the limit was reached. Pick up the task."), said("user", "And [shellrunner] as a word?")]);
  assert.deepEqual([moved.kind, moved.text, moved.rest], ["told", "This session continues on Work: the limit was reached.", "Pick up the task."]);
  assert.equal(asked.kind, "user");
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

test("a project brings its chats together, those with a session first", () => {
  const who = (id, project, tab, more = {}) => ({ id, project, tab, main: false, used: 1, ...more });
  const chats = [who("a", "C:\\code\\app", null, { used: 9, repo: "me/app" }), who("b", "c:/code/app", "t1"), who("c", null, "t3"), who("m", "C:\\x", "t9", { main: true })];
  const [app, ...rest] = projectsOf({ t1: { waiting: true } }, chats);
  assert.equal(rest.length, 0);
  assert.deepEqual([app.name, app.repo, app.chats.map((c) => c.id), app.waits], ["app", "me/app", ["b", "a"], true]);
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

test("text that is being written is shown until the conversation has it", () => {
  const said = (text) => ({ role: "agent", text, detail: null });
  assert.equal(unwritten([said("First.")], ["First.", "Second, half"]), "Second, half");
  assert.equal(unwritten([said("First.\n\nSecond, half done.")], ["Second, half done."]), "Second, half done.");
  assert.equal(unwritten([said("Second, half  done.")], ["Second, half"]), "");
  assert.equal(unwritten([], []), "");
});

test("a model is found by what the session calls it", () => {
  const models = [
    { id: "opus-5-6", provider: "claude", name: "Opus 5.6", cli: "opus" },
    { id: "sonnet-5-6", provider: "claude", name: "Sonnet 5.6", cli: "sonnet" },
    { id: "neon", provider: "antigravity", name: "Gemini Neon", cli: "gemini-4-neon" },
  ];
  assert.equal(modelOf(models, "claude", "claude-opus-5-6")?.id, "opus-5-6");
  assert.equal(modelOf(models, "claude", "claude-sonnet-5-6[1m]")?.id, "sonnet-5-6");
  assert.equal(modelOf(models, "claude", "opus")?.id, "opus-5-6");
  assert.equal(modelOf(models, "antigravity", "Gemini Neon")?.id, "neon");
  assert.equal(modelOf(models, "codex", "opus"), undefined);
});

test("a message stands as sent until the conversation has it", () => {
  const at = Date.parse("2027-01-02T10:00:00Z");
  const user = (text, when) => ({ role: "user", text, detail: null, at: when });
  const sent = [{ text: "go\non", at }];
  assert.deepEqual(onTheirWay([user("go on", "2027-01-02T09:00:00Z")], [], sent), ["go\non"]);
  assert.deepEqual(onTheirWay([user("go on", "2027-01-02T10:00:01Z")], [], sent), []);
  assert.deepEqual(onTheirWay([], ["go\non", "then this"], sent), ["go\non", "then this"]);
});

test("a voice conversation shows what was said last since it began", () => {
  const items = [said("user", "Before it", "2027-01-01T10:00:00Z"), said("agent", "**Done** with `a.ts`.\nMore.\n\n- one", "2027-01-01T10:05:00Z"), tool("read", "a.ts")];
  const at = (time) => Date.parse(time) / 1000;
  assert.equal(lastSaid(items, at("2027-01-01T10:04:00Z")), "Done with a.ts. More.");
  assert.equal(lastSaid(items, at("2027-01-01T10:06:00Z")), "");
  assert.equal(lastSaid([said("agent", "x".repeat(300))], 0).length, 160);
  assert.equal(phase("speaking", "Kora"), "Kora is speaking…");
});
