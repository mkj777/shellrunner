import assert from "node:assert/strict";
import { test } from "node:test";
import { families, otherRepos } from "../src/domain/families.ts";

const ws = (id, parent, extra = {}) => ({ id, name: "same", parent, ...extra });
const shape = (list) => list.map((f) => (f.opened.length ? [f.ws.id, shape(f.opened)] : f.ws.id));

test("opened agents stand under their session, also over several levels and with equal names", () => {
  assert.deepEqual(shape(families([ws("own"), ws("lead", null), ws("one", "lead"), ws("deep", "one"), ws("two", "lead"), ws("last")])), ["own", ["lead", [["one", ["deep"]], "two"]], "last"]);
});

test("an agent whose session is closed or not listed stands on its own", () => {
  assert.deepEqual(shape(families([ws("own"), ws("one", "gone"), ws("deep", "one")])), ["own", ["one", ["deep"]]]);
});

test("only repositories the session is not in are named", () => {
  const lead = ws("lead", null, { repos: ["max/app"] });
  assert.equal(otherRepos(ws("one", "lead", { repos: ["max/app"] }), lead), "");
  assert.equal(otherRepos(ws("one", "lead", { repos: ["max/app", "max/site"] }), lead), "site");
  assert.equal(otherRepos(ws("one", "lead"), ws("lead")), "");
});
