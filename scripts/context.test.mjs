import assert from "node:assert/strict";
import { test } from "node:test";
import { contextLook, shortTokens, spentName } from "../src/domain/context.ts";
import { contextOf } from "../src/domain/layout.ts";

const pane = (...tabs) => ({ type: "pane", id: "n", tabs, active: tabs[0] });
const tokens = (n) => ({ tokens: n, at: 0, cold: false });

test("a workspace shows its largest context, and none without one", () => {
  const tabs = { a: { context: tokens(9_000) }, b: { context: tokens(150_000) }, c: { context: null }, d: {} };
  const root = { type: "split", a: pane("a", "c"), b: pane("b", "gone") };
  assert.equal(contextOf({ root }, tabs).tokens, 150_000);
  assert.equal(contextOf({ root: pane("c", "d", "gone") }, tabs), null);
});

test("a context is large from 120k and too large from 200k, and its number never says more than it is", () => {
  const look = (n) => [contextLook(tokens(n)), shortTokens(n)];
  assert.deepEqual([119_999, 120_000, 199_999, 200_000, 1_250_000].map(look), [["calm", "119k"], ["large", "120k"], ["large", "199k"], ["too-large", "200k"], ["too-large", "1.2M"]]);
});

test("the used limits name only what is known", () => {
  const said = (fiveHour, sevenDay) => spentName({ account: "a", fiveHour, sevenDay });
  assert.equal(said(12.4, 0.3), "Used about 12% of 5h, <1% of 7d");
  assert.equal(said(null, 3), "Used about 3% of 7d");
  assert.equal(said(0, null), "");
});
