import assert from "node:assert/strict";
import { test } from "node:test";
import { stepNumber, WHO, WORKFLOW } from "../src/domain/workflow.ts";

test("every way back of the workflow leads to an earlier step", () => {
  assert.equal(new Set(WORKFLOW.map((s) => s.id)).size, WORKFLOW.length);
  WORKFLOW.forEach((step, i) => {
    assert.ok(WHO[step.who]);
    if (step.back) assert.ok(stepNumber(step.back.to) > 0 && stepNumber(step.back.to) <= i, step.id);
  });
});
