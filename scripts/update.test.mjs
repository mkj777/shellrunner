import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { costOf, endOf, offerOf, shorten } from "../src/domain/update.ts";
import { asText, KEEPER, note, release, releases } from "./releases.mjs";

const made = (version, app, terminals = [], keeper = terminals.length > 0) => ({ version, app, terminals, keeper });
const HISTORY = [made("1.3.0", ["C"]), made("1.2.0", ["B"], ["Faster shells"]), made("1.1.0", ["A"]), made("1.0.0", ["First"])];
const announced = { keeper_protocol: 1, releases: HISTORY };
const keeper = (version, protocol = 1) => ({ version, protocol });

test("only the app is new: terminals stay and nothing restarts everything", () => {
  assert.deepEqual(offerOf("1.3.0", announced, "1.2.0", keeper("1.2.0")), { version: "1.3.0", terminals: "stay", news: { app: ["C"], terminals: [] } });
});

test("the terminals have something new too", () => {
  assert.deepEqual(offerOf("1.2.0", { keeper_protocol: 1, releases: HISTORY.slice(1) }, "1.1.0", keeper("1.1.0")), { version: "1.2.0", terminals: "partly", news: { app: ["B"], terminals: ["Faster shells"] } });
});

test("skipped versions count, for the app and for a keeper that is older than the window", () => {
  assert.deepEqual(offerOf("1.3.0", announced, "1.0.0", keeper("1.0.0")).news, { app: ["C", "B", "A"], terminals: ["Faster shells"] });
  const older = offerOf("1.3.0", announced, "1.2.0", keeper("1.1.0"));
  assert.deepEqual([older.terminals, older.news], ["partly", { app: ["C"], terminals: ["Faster shells"] }]);
});

test("a change of the keeper without a note of its own counts too", () => {
  const releases = [made("1.1.0", ["A"], [], true), made("1.0.0", [])];
  assert.equal(offerOf("1.1.0", { keeper_protocol: 1, releases }, "1.0.0", keeper("1.0.0")).terminals, "partly");
});

test("a keeper that does not fit ends the terminals", () => {
  assert.equal(offerOf("1.3.0", { ...announced, keeper_protocol: 2 }, "1.2.0", keeper("1.2.0")).terminals, "end");
  assert.equal(offerOf("1.3.0", { releases: HISTORY }, "1.2.0", keeper("1.2.0")).terminals, "end");
});

test("a release without the history promises only what the protocol says", () => {
  assert.deepEqual(offerOf("1.3.0", { keeper_protocol: 1 }, "1.2.0", keeper("1.2.0")), { version: "1.3.0", terminals: "partly", news: { app: [], terminals: [] } });
  assert.equal(offerOf("1.3.0", {}, "1.2.0", keeper("1.2.0")).terminals, "end");
  assert.equal(offerOf("1.3.0", { keeper_protocol: 1, releases: [{ version: "1.3.0" }] }, "1.2.0", keeper("1.2.0")).terminals, "partly");
});

test("a keeper older than the history may differ", () => {
  assert.equal(offerOf("1.3.0", { keeper_protocol: 1, releases: HISTORY.slice(0, 1) }, "1.2.0", keeper("1.2.0")).terminals, "partly");
});

test("a keeper that says nothing promises nothing", () => {
  assert.equal(offerOf("1.3.0", announced, "1.2.0", null).terminals, "unknown");
  assert.equal(offerOf("1.3.0", announced, "1.2.0", {}).terminals, "unknown");
});

test("versions are compared as numbers", () => {
  const releases = [made("1.10.0", ["Ten"]), made("1.9.0", ["Nine"])];
  assert.deepEqual(offerOf("1.10.0", { keeper_protocol: 1, releases }, "1.9.0", keeper("1.9.0")).news.app, ["Ten"]);
});

test("the dialog says what ends in numbers", () => {
  const info = (terminals, working, agents) => ({ terminals, working, agents: Array(agents).fill("x") });
  assert.equal(endOf("end", info(3, 1, 2)), "3 will end, 2 agents continue");
  assert.equal(endOf("end", info(0, 0, 0)), "none open");
  assert.equal(endOf("end", null), "will end");
  assert.equal(endOf("unknown", { ...info(0, 0, 0), stuck: true }), "may end");
  assert.equal(costOf(info(1, 2, 2)), "It ends 1 terminal and interrupts 2 agents.");
  assert.equal(costOf(info(0, 0, 1)), "");
  assert.equal(costOf(null), "It ends your terminals.");
  assert.deepEqual(shorten(["a", "b", "c"], 2), { shown: ["a", "b"], more: 1 });
});

test("a note is the title of a pull request without its type, and only if a user notices the change", () => {
  assert.equal(note("feat(sidebar): tidy rows."), "Tidy rows");
  assert.equal(note("fix!: closing works"), "Closing works");
  for (const title of ["chore: bump", "docs: more", "refactor: less", "Merge main"]) assert.equal(note(title), null);
});

test("a release sorts its pull requests by what they touch", () => {
  const pulls = [
    { title: "fix: shells start faster", files: ["src-tauri/src/pty.rs"] },
    { title: "fix: one stalled terminal", files: ["src-tauri/src/keeper/server.rs", "src/App.tsx"] },
    { title: "feat: new sidebar", files: ["src/App.tsx"] },
    { title: "feat: release from a tag", files: [".github/workflows/release.yml"] },
    { title: "chore: tidy", files: ["src/App.tsx"] },
  ];
  const made = release("1.0.0", pulls, true);
  assert.deepEqual(made, { version: "1.0.0", app: ["New sidebar", "One stalled terminal"], terminals: ["Shells start faster", "One stalled terminal"], keeper: true });
  assert.equal(asText(made), "- New sidebar\n- One stalled terminal\n- Shells start faster");
});

test("the history sees a change of the keeper also when read from a folder below the root", (t) => {
  const root = mkdtempSync(join(tmpdir(), "shellrunner-releases-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const git = (...args) => execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false", ...args], { cwd: root });
  const commit = (version, file, text) => {
    mkdirSync(dirname(join(root, file)), { recursive: true });
    writeFileSync(join(root, file), text);
    git("add", "-A");
    git("commit", "-qm", version);
    git("tag", version);
  };
  git("init", "-q");
  commit("v1.0.0", "src-tauri/Cargo.lock", 'name = "portable-pty"\nversion = "1.0.0"\n');
  commit("v1.1.0", KEEPER[0], "new");
  commit("v1.2.0", "scripts/other.mjs", "new");
  assert.deepEqual(releases("v1.2.0", join(root, "scripts")).map((r) => [r.version, r.keeper]), [["1.2.0", false], ["1.1.0", true]]);
});

/** Parts of the program that the keeper uses for names, times and notes, not for what it does with a terminal. */
const ASIDE = ["antigravity", "bus", "log", "paths", "keeper", "pty"];

test("the list of the keeper's files names everything it runs on", () => {
  const read = (file) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");
  for (const file of KEEPER) assert.ok(existsSync(new URL(`../${file}`, import.meta.url)), file);
  const used = ["src-tauri/src/keeper/server.rs", "src-tauri/src/pty.rs"].flatMap((file) => [...read(file).matchAll(/crate::(\w+)/g)].map((m) => m[1]));
  const missing = used.filter((name) => !ASIDE.includes(name) && !KEEPER.includes(`src-tauri/src/${name}.rs`));
  assert.deepEqual(missing, []);
});
