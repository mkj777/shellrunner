import assert from "node:assert/strict";
import { test } from "node:test";
import { inSidebarOrder, needName, needsAttention, repositoryGroups } from "../src/domain/waiting.ts";

const ws = (id, fields = {}) => ({ id, name: id, waiting: 0, ...fields });
const task = (id, repo, fields = {}) => ws(id, { opened: true, task: true, repos: repo ? [repo] : [], ...fields });
const shape = (group) => group.rows.map((row) => row.ws?.id ?? row.pr.title);
const pr = (title, project, url, needs = { kind: "look", text: "Ready" }) => ({ title, project, url, needs });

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

test("branchless descendants stay with their starter without another level", () => {
  const state = { workspaces: [
    task("parent", "studio/harbor"),
    ws("read logs", { opened: true, parent: "parent", repos: ["studio/atlas"] }),
    ws("confirm", { opened: true, parent: "read logs", waiting: 1 }),
  ] };
  const [group] = repositoryGroups(state);
  assert.equal(group.name, "harbor");
  assert.deepEqual(group.rows.map((r) => [r.ws.id, r.child, needsAttention(r)]), [
    ["parent", false, false], ["read logs", true, false], ["confirm", true, true],
  ]);
});

test("orphan PRs appear under their repository once and contribute to its attention count", () => {
  const state = {
    workspaces: [task("running on Mac", "studio/harbor", { peer: "mac", pullRequestUrls: ["existing"] })],
    mine: { list: [pr("Needs merge", "studio/harbor", "merge"), pr("Has an agent", "studio/harbor", "existing"), pr("Working", "studio/atlas", "working", null)] },
  };
  const [group] = repositoryGroups(state);
  assert.deepEqual(shape(group), ["Needs merge"]);
  assert.equal(group.rows.filter(needsAttention).length, 1);
  assert.deepEqual(repositoryGroups(state, "mac").map(shape), [["running on Mac"]]);
});

test("keyboard order follows each computer and repository without numbering GitHub rows", () => {
  const state = {
    workspaces: [task("harbor", "studio/harbor"), task("remote", "studio/atlas", { peer: "mac" }), task("atlas", "studio/atlas"), ws("own")],
    mine: { list: [pr("Needs merge", "studio/harbor", "merge")] },
    peers: [{ id: "mac" }],
  };
  assert.deepEqual(inSidebarOrder(state).map((w) => w.id), ["own", "atlas", "harbor", "remote"]);
  assert.equal(needName({ kind: "question", text: "Ready?" }), "Has a question for you: Ready?");
});
