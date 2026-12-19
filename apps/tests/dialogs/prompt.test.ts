import { test } from "node:test";
import assert from "node:assert/strict";
import { promptSubmitValue } from "../../src/components/dialogs/prompt.ts";

test("promptSubmitValue 去空白并拒绝空值", () => {
  assert.equal(promptSubmitValue("  notes  "), "notes");
  assert.equal(promptSubmitValue(""), null);
  assert.equal(promptSubmitValue("   "), null);
});
