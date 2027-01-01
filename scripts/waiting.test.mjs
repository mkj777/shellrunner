import assert from "node:assert/strict";
import { test } from "node:test";
import { inSidebarOrder, needName, needsAttention, repositoryGroups } from "../src/domain/waiting.ts";

const ws = (id, fields = {}) => ({ id, name: id, waiting: 0, ...fields });
const task = (id, repo, fields = {}) => ws(id, { opened: true, task: true, repos: repo ? [repo] : [], ...fields });
const shape = (group) => group.rows.map((row) => row.ws.id);

test("repos sort by name and keep task titles and pinned sibling order while statuses change", () => {
  const local = ws("Planner");
  const workspaces = [
    task("New webhook route", "Studio/Harbor", { parent: local.id }),
    local,
    task("Update the fixtures", "studio/harbor", { pinned: true }),
    task("Fix the export button", "studio/atlas"),
    task("Check release notes"),
  ];
  const state = { workspaces };
  const expected = [["Planner"], ["Fix the export button"], ["Update the fixtures", "New webhook route"], ["Check release notes"]];
  assert.deepEqual(repositoryGroups(state).map(shape), expected);
  workspaces[0].needs = { kind: "question" };
  workspaces[2].flow = "auto";
  workspaces[3].busy = true;
  assert.deepEqual(repositoryGroups(state).map(shape), expected);
  assert.equal(repositoryGroups(state)[2].rows.filter(needsAttention).length, 1);
});

test("what agents opened stands in its repository, without one in its starter's; the rest in the workspaces", () => {
  const state = { workspaces: [
    ws("own", { repos: ["studio/harbor"] }),
    ws("logs", { opened: true, parent: "own", repos: ["studio/atlas"] }),
    ws("confirm", { opened: true, parent: "logs" }),
  ] };
  assert.deepEqual(repositoryGroups(state).map((g) => [g.name, shape(g)]), [["Workspaces", ["own"]], ["atlas", ["logs", "confirm"]]]);
});

test("a repository combines computers and marks devices only when the group has work on both", () => {
  const local = task("local", "studio/harbor");
  const remote = task("remote", "studio/harbor", { peer: "mac", needs: { kind: "look" } });
  const remoteOnly = task("other", "studio/atlas", { peer: "mac" });
  const groups = repositoryGroups({ workspaces: [local, remoteOnly, remote] });
  assert.deepEqual(groups.map(shape), [["other"], ["local", "remote"]]);
  assert.deepEqual(groups.map((group) => group.mixedDevices), [false, true]);
  assert.equal(groups[1].rows.filter(needsAttention).length, 1);
});

test("keyboard order follows the single list of repositories and their rows", () => {
  const state = {
    workspaces: [task("harbor", "studio/harbor"), task("remote", "studio/atlas", { peer: "mac" }), task("atlas", "studio/atlas"), ws("own")],
  };
  assert.deepEqual(inSidebarOrder(state).map((w) => w.id), ["own", "remote", "atlas", "harbor"]);
  assert.equal(needName({ kind: "question", text: "Ready?" }), "Has a question for you: Ready?");
});

test("a repository keeps its spelling and is grouped without regard to it", () => {
  const groups = repositoryGroups({ workspaces: [task("one", "Studio/Harbor"), task("two", "studio/harbor")] });
  assert.deepEqual(groups.map((g) => [g.key, g.name, g.rows.length]), [["studio/harbor", "Harbor", 2]]);
});
